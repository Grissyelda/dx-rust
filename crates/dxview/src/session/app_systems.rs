//! Putting the app together: which systems run, when, in what order.

use crate::*;

/// Android: started by Firebase Test Lab as a game loop (the GPU self-test).
pub(crate) fn android_test_loop() -> bool {
    #[cfg(target_os = "android")]
    return android::test_loop();
    #[cfg(not(target_os = "android"))]
    false
}

/// Bevy's plugins (the window from the settings), engine settings, our schedule / profiling plugins, and the
/// player, game folder and first level as resources.
pub(crate) fn add_core_plugins(app: &mut App, level: Level, root: &String) {
    app
        .add_plugins(lean::plugins().set(bevy::log::LogPlugin {
            custom_layer: prof::span_layer,
            ..default()
        }).set(threads::task_pools())
        .set(bevy::render::RenderPlugin { render_creation: gpuinit::wgpu_settings().into(), ..default() })
        // uc: DeusExWeapon.GetWallMaterial
        // Not used: gamepads are read by our own gilrs / HID code (gamepad.rs), characters are animated by our own
        // systems (actors.rs, gpuanim.rs, skeletal.rs). Bevy's would poll and tick for nothing every frame.
        .set(WindowPlugin {
            primary_window: Some(Window {
                title: if tnmmode::active() { "DX RUST - The Nameless Mod".into() } else { "DX RUST".into() },
                // Settings > Display: the saved resolution and display mode (Windowed by default).
                // (DXVIEW_WIN="160x90": a window of that size, to measure the CPU side with a software renderer.)
                resolution: std::env::var("DXVIEW_WIN")
                    .ok()
                    .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
                    .or_else(|| menus::RESOLUTIONS.get(setting!("Resolution").max(-1.0) as isize as usize).copied())
                    .unwrap_or((1600, 900))
                    .into(),
                // Android: the whole screen, as Bevy's mobile example has it (exclusive full screen means nothing
                // there).
                mode: if platform::android() {
                    bevy::window::WindowMode::BorderlessFullscreen(MonitorSelection::Primary)
                } else {
                    menus::start_window_mode(recomp::display_mode(setting!("DisplayMode")))
                },
                position: menus::start_window_position(),
                present_mode: menus::present_mode(setting!("VSync")),
                ..default()
            }),
            // Android: the system ends the app, never a closed window (GitHub issue #62 guess: an exit there left
            // the game running without its activity).
            exit_condition: if platform::android() { bevy::window::ExitCondition::DontExit } else { bevy::window::ExitCondition::OnAllClosed },
            close_when_requested: !platform::android(),
            ..default()
        }))
        // Bevy's own setting drops to 60 frames a second the moment the window loses focus; framecap.rs decides that
        // here (phones: Bevy's, which also waits out a stopped activity).
        .insert_resource(if platform::phone() {
            bevy::winit::WinitSettings::game()
        } else {
            bevy::winit::WinitSettings::continuous()
        })
        .insert_resource(ClearColor(Color::srgb(0.05, 0.07, 0.12)))
        // A command aimed at an entity that went away the same frame (a pawn destroyed by the mission script,
        // an effect that despawned itself) is logged, never a crash.
        .insert_resource(bevy::ecs::error::FallbackErrorHandler(bevy::ecs::error::warn))
        .add_plugins(threads::RenderSchedulesPlugin)
        .add_plugins(threads::ExecutorPlugin)
        .add_plugins(prof::render_plugins())
        .add_plugins(prof::ProfPhasePlugin)
        .insert_resource(make_player(&level, player_params(&PathBuf::from(&root))))
        .insert_resource(pickups::GameRoot(PathBuf::from(&root)))
        .insert_resource({
            dx_level::actors::set_zone_ambient(level.collision.zone_tree(), level.zone_ambient.clone());
            dx_level::bounce::set_play(level.bounce_probes.clone());
            achievements::set_map(&level.name);
            LevelRes(level)
        });
    // Modern Water draws as a transmissive surface (its Screen-Space reflections read the scene behind it); since
    // Bevy 0.20 a camera only draws those with this component.
    app.register_required_components::<Camera3d, bevy::pbr::ScreenSpaceTransmission>();
    // The simple GPU path (gpuinit::safe_gpu, Mali phones): every camera draws without GPU-driven indirect draws,
    // added the moment the camera is (Bevy wants it there from the start).
    if gpuinit::safe_gpu() {
        app.add_observer(|add: On<Add<Camera>>, mut commands: Commands| {
            commands.entity(add.entity).insert(bevy::render::view::NoIndirectDrawing);
        });
    }
}

/// Test configurations, level setup, the loader, the cursor watchdog and the loading screen.
pub(crate) fn add_startup_systems(app: &mut App) {
    app
        .add_systems(PreStartup, |mut c: Commands| {
            if let Some(cfg) = shot_cfg() {
                c.insert_resource(cfg);
            }
            if let Some(wt) = walk_test_cfg() {
                c.insert_resource(wt);
            }
            if let Some(d) = door_test_cfg() {
                c.insert_resource(d);
            }
            if let Some(f) = weapons::fire_test_cfg() {
                c.insert_resource(f);
            }
            c.insert_resource(weapons::ScriptedInput::default());
        })
        .add_systems(loader::LevelSetup, setup)
        .add_systems(Startup, (detect_bc1, loader::first_level_setup).chain())
        .add_systems(First, loader::loader_system.before(save::save_first_system))
        .add_systems(First, cursor_watchdog_system)
        .add_systems(First, (hud::hd_system, access::access_system))
        .add_systems(PostUpdate, cursor_record_system)
        .add_systems(Update, (loader::settle_system, loader::loading_screen_system).chain())
        .add_systems(Update, warm::warm_system.after(ragdoll::start_system).after(menus::menu_system))
        .add_systems(Update, movers::mover_riders_system.after(movers::tick_movers).before(actors::deco_physics))
        .add_systems(Update, fps::fps_system);
}

/// Player movement, movers, actor animation, the test harnesses and the player's weapons.
pub(crate) fn add_player_systems(app: &mut App) {
    app
        .add_systems(
            Update,
            (
                cursor_grab,
                movers::tick_movers,
                fly.after(movers::tick_movers),
                actors::deco_physics.after(fly),
                actors::animate,
                shadows::shadow_system.after(ai::npc_system),
                uv_scroll,
                overlay_update,
                shot_system.after(fly).after(overlay_update),
                (timed_shot_system, weapons::prewarm_view_models_system.after(weapons::select_system)),
                walk_test_finish,
                hud_text,
                door_test.after(fly),
                pickups::frob_system.after(fly),
                (pickups::belt_ui, ammo::limit_system.after(pickups::frob_system).after(weapons::weapon_system)),
                weapons::select_system,
                weapons::visattach_refit_system.after(weapons::weapon_system),
                weapons::weapon_system.after(fly),
                weapons::fov_system,
                weapons::fire_test.before(weapons::select_system),
            ),
        );
}

/// NPC AI, damage, projectiles, effects, explosions, grenades and the spawn menu.
pub(crate) fn add_combat_systems(app: &mut App) {
    app
        .add_systems(
            Update,
            (
                ai::attach_npcs,
                ai::afflictions_system.after(ai::attach_npcs).before(ai::npc_system),
                ai::npc_system.after(fly).after(ai::attach_npcs),
                netplay::net_in_system.after(fly).before(ai::npc_system).before(triggers::trigger_system).before(devices::device_system),
                netplay::net_out_system.after(ai::npc_system),
                netplay::dev_system,
                netplay::char_save_system,
                netplay::exit_system,
                (
                    netplay::chat_system,
                    netplay::player_list_key_system,
                    netplay::world_sync_system.after(actors::deco_physics),
                    netplay::item_sync_system.after(destruct::weapon_drop_system),
                    netplay::device_sync_system.after(devices::device_system),
                    pickups::net_give_system.after(pickups::frob_system),
                    pickups::flush_system.after(pickups::frob_system),
                    deathmatch::pickups_system.after(pickups::frob_system),
                    deathmatch::match_system.after(netplay::net_in_system).before(ai::npc_system),
                    nettags::nametag_system,
                ),
                ai::player_health_ui,
                ai::npc_weapon_models
                    .after(ai::npc_system)
                    .after(actors::animate),
                ai::carcass_swap_system.after(ai::npc_system),
                destruct::deco_damage_system
                    .after(weapons::weapon_system)
                    .after(ai::npc_system),
                destruct::loose_physics,
                hud::aim_system.before(weapons::weapon_system),
                (hud::crosshair_system, hud::hit_mark_system).after(fly),
                hud::scope_overlay_system.after(weapons::weapon_system),
                weapons::fire_texture_system,
                anim_tex::anim_tex_system,
                carry::carry_system
                    .after(fly)
                    .before(pickups::frob_system)
                    .before(weapons::weapon_system),
            ),
        )
        .add_systems(
            Update,
            (
                stealth::player_light_system.after(fly),
                stealth::footstep_system.after(fly).before(ai::npc_system),
                frobui::frob_target_system.after(carry::carry_system),
                frobui::frob_draw_system.after(frobui::frob_target_system),
                projectiles::launch_system
                    .after(ai::npc_system)
                    .after(weapons::weapon_system),
                projectiles::projectile_system
                    .after(projectiles::launch_system)
                    .before(destruct::deco_damage_system),
                weapons::muzzle_flash_system
                    .after(weapons::weapon_system)
                    .after(ai::npc_weapon_models),
                destruct::shell_system
                    .after(ai::npc_weapon_models)
                    .after(weapons::weapon_system),
                coronas::corona_system.after(fly),
                electricity::emitter_system
                    .before(destruct::deco_damage_system)
                    .before(ai::npc_system),
                effects::blood_system
                    .after(weapons::weapon_system)
                    .after(ai::npc_system),
                effects::cleaner_system.after(effects::blood_system),
                impacts::impacts_system
                    .after(weapons::weapon_system)
                    .after(ai::npc_system)
                    .before(projectiles::launch_system),
                actors::env_map_system.after(fly),
                mirror::mirror_body_system.after(fly).after(outfit_view::outfit_view_system),
                skeletal::mirror_skel_system.after(mirror::mirror_body_system),
                water::water_system,
                death::death_system.after(fly).after(ai::player_health_ui),
                carry::corpse_drop_system
                    .after(weapons::weapon_system)
                    .before(actors::deco_physics),
                movers::lockpick_system.after(frobui::frob_target_system),
            ),
        )
        .add_systems(
            Update,
            (
                grenades::attach_grenades,
                grenades::grenade_system
                    .after(weapons::weapon_system)
                    .after(explosion::explosion_system),
                explosion::explosion_system
                    .after(ai::npc_system)
                    .after(weapons::weapon_system),
                explosion::fireball_system.after(explosion::explosion_system),
                explosion::mesh_fx_system.after(explosion::explosion_system),
                effects::burn_fx_system.after(ai::npc_system),
                destruct::flare_system.after(weapons::weapon_system),
                effects::gib_system.after(ai::npc_system),
                destruct::weapon_drop_system.after(ai::npc_system),
                (gear::gear_system, charged::charged_system).chain().after(fly),
                (second::second_system, hands::hands_system).before(weapons::weapon_system),
                spawnmenu::spawn_menu_system
                    .before(cursor_grab)
                    .before(destruct::weapon_drop_system),
                spawnmenu::spawn_menu_scroll_system.after(spawnmenu::spawn_menu_system),
            ),
        );
}

/// Sound start-up, keybinds, gamepad / DualSense, the inventory screen, abilities, the input remap and the
/// profiling reports.
pub(crate) fn add_input_systems(app: &mut App) {
    app
        .add_systems(Startup, sound::setup_sound)
        .init_resource::<keybinds::Bindings>()
        .add_systems(Startup, (gamepad::setup, || dualsense::setup(), || haptics::setup()))
        .add_systems(Update, (touch::draw_system, platform::lifecycle_system, platform::window_log_system))
        .add_systems(Update, (augwheel::augwheel_system, actionwheel::action_wheel_system, dualsense::dualsense_system, gamepad::rumble_system, prompts::prompts_system, scoreboard::scoreboard_system, cards::killcard_system, cover::cover_system, downed::downed_system, mphud::mphud_system, winicon::window_icon_system, menus::fullscreen_when_ready_system))
        .init_resource::<inventory_screen::InvScreen>()
        .init_resource::<destruct::ItemThrows>()
        .add_systems(
            Update,
            inventory_screen::inventory_screen_system
                .after(keybinds::bind_menu_system)
                .after(classic_hud::classic_hud_system),
        )
        .add_systems(Update, hud3d::hud3d_system.after(classic_hud::classic_hud_system))
        .add_systems(Update, figure_view::figure_view_system.after(inventory_screen::inventory_screen_system))
        .add_systems(Update, outfit_view::outfit_view_system.after(inventory_screen::inventory_screen_system))
        .add_systems(Update, inventory_screen::notes_light_z_system.after(inventory_screen::inventory_screen_system))
        .add_systems(Update, newgame_view::newgame_view_system.after(menus::menu_system))
        .add_systems(
            Update,
            abilities::abilities_system.before(dynlight::aug_light_system),
        )
        .add_systems(
            Update,
            (abilities::aug_defense_system, guided::guided_system.before(weapons::weapon_system)).before(projectiles::projectile_system),
        )
        .add_systems(
            PreUpdate,
            (touch::touch_system, gamepad::poll_system, keybinds::remap_system, trace::trace_input_system)
                .chain()
                .after(bevy::input::InputSystems),
        )
        .init_resource::<trace::TraceState>()
        .add_systems(Last, trace::trace_sample_system)
        .add_systems(Update, keybinds::bind_menu_system.before(cursor_grab))
        .add_plugins(PlatformPlugin)
        .add_systems(Last, drop_texture_pixels.run_if(texture_pixels_due))
        .add_systems(Last, (prof::prof_report_system, prof::scene_frames_system, prof::scene_stats_system, prof::prof_ab_system, prof::prof_features_system, prof::mesh_owner_system, prof::camera_report_system, prof::bounds_report_system, prof::census_system, prof::transform_census_system, prof::cpu_asset_report_system, prof::schedule_report_system, prof::change_census_system));
}

/// Conversation / trigger / logic resources and the mission-script side systems.
pub(crate) fn add_mission_systems(app: &mut App) {
    app
        .init_resource::<consys::ConSetup>()
        .init_resource::<triggers::Triggers>()
        .init_resource::<logic::LogicActors>()
        .add_systems(Update, logic::logic_system.after(devices::device_system))
        .init_resource::<tnmtriggers::TnmMovers>()
        .add_systems(Update, tnmtriggers::tnm_system.after(devices::device_system).run_if(tnmmode::active))
        .add_systems(Update, tnmpower::powerup_system.after(actors::deco_physics).after(interp::rotating_system).run_if(tnmmode::active))
        .add_systems(Update, radish::radish_system.after(tnmpower::powerup_system))
        .add_systems(Update, trestkon::kit_system.after(radish::radish_system).run_if(tnmmode::active))
        .add_systems(First, scriptworld::props_system.run_if(scriptworld::props_waiting))
        .add_systems(First, tnmmode::speed_system)
        .add_systems(Update, tnmban::ban_system.after(ai::npc_system).run_if(tnmmode::active))
        .add_systems(Update, tnmworld::decal_spawner_system.before(impacts::impacts_system).run_if(tnmmode::active))
        .add_systems(Update, security::lying_system.run_if(overhaul::active))
        .add_systems(Update, tnmworld::trip_system.after(security::security_system).before(ai::npc_system).run_if(tnmmode::active))
        .add_systems(Update, tnmach::inventory_system.run_if(tnmmode::active))
        .add_systems(Update, staring::staring_system.before(movers::tick_movers).run_if(tnmmode::active))
        .add_systems(Update, warpzone::warp_system.after(fly))
        .add_systems(Update, fade::fade_system.after(ai::npc_system).run_if(tnmmode::active))
        .add_systems(Update, tnmbonus::bonus_system.after(ai::npc_system).run_if(tnmmode::active))
        .add_systems(Update, scripted_tv::tv_system.run_if(tnmmode::active))
        .add_systems(Update, texctl::texctl_system.run_if(tnmmode::active))
        .add_systems(Update, reskin::reskin_system.run_if(|| tnmmode::active() || scripts::on()))
        .add_systems(Update, tnmcheats::cheat_system.run_if(tnmmode::active))
        .add_systems(Update, tnminvasion::invasion_system.run_if(tnmmode::active))
        .add_systems(Update, legendary::legendary_system.run_if(tnmmode::active))
        .add_systems(Update, (tnmpawn::aug_system, tnmpawn::respawn_system).run_if(tnmmode::active).after(ai::npc_system))
        .add_systems(Update, breath::breath_system.before(particles::particle_system).run_if(tnmmode::active))
        .add_systems(Update, radish::silhouette_system.after(skeletal::mirror_skel_system))
        .add_systems(Update, tnmaugs::tnm_aug_system.before(weapons::weapon_system).before(ai::npc_system))
        .add_systems(Last, report::report_system.run_if(scripts::on))
        .add_systems(Update, scripts::script_system.after(mission::mission_system).after(devices::device_system).run_if(scripts::on))
        .add_systems(Update, scriptworld::scriptworld_system.after(mission::mission_system))
        .add_systems(Update, missions::mission_fx_system.after(mission::mission_system))
        .add_systems(Update, credits::credits_system)
        .add_systems(Update, projgen::projgen_system)
        .add_systems(Update, zones::npc_pain_system)
        .add_systems(Update, zones::barrel_fire_system)
        .add_systems(Update, questrun::quest_system)
        .add_systems(Update, hanging::hanging_system.after(fly).before(actors::deco_physics))
        .add_systems(Update, fogball::fogball_system);
}

/// Water, glow, light shafts, vision, particles, weather, shadows, atmosphere, upscaling and the PostUpdate camera
/// chain (third person, terminals, mirrors, scope, sky follow, batches).
pub(crate) fn add_render_systems(app: &mut App) {
    app
        // Shadow map sizes: the real-time shadows' cube maps (4 lights x 6 faces) and the spot / moon maps.
        .insert_resource(bevy::light::PointLightShadowMap { size: 512 })
        .insert_resource(bevy::light::DirectionalLightShadowMap { size: 1024 })
        .add_systems(Update, (water::ocean_system, water::sea_system.before(water::water_system), surf::surf_system.after(fly), water::lens_system.after(fly).before(atmosphere::fog_system).after(swim::swim_system)))
        .add_systems(PostUpdate, glow::window_cameras_agree_system.before(bevy::camera::CameraUpdateSystems))
        .add_systems(Update, glow::glow_system)
        .add_systems(Update, nullmask::nullmask_system)
        .add_systems(Update, (shafts::shafts_system.after(dynlight::aug_light_system), postfx::postfx_system))
        .add_systems(Update, vision::vision_system.after(augdisplay::vision_system))
        .add_systems(Update, (augdisplay::augdisplay_system, augdisplay::vision_system, augdisplay::aug_text_system))
        .init_resource::<particles::Particles>()
        .add_systems(Update, particles::particle_system.after(devices::device_system).after(fixtures::fixture_system))
        .add_systems(Update, particles::barrel_fire_system.before(particles::particle_system))
        .add_systems(Update, weather::weather_system.after(fly))
        .add_systems(Update, (shadowlight::shadow_light_system.after(fly), shadowlight::tag_casters_system, shadowlight::assign_system.after(shadowlight::shadow_light_system).after(shadowlight::tag_casters_system), shadowlight::no_transparent_shadows_system))
        .add_plugins(fx::FxPlugin)
        .add_systems(Update, thirdperson::toggle_system)
        .add_systems(Update, audiofx::soundscape_system)
        .add_systems(Update, (atmosphere::fog_system, atmosphere::halo_system.after(fly), skyline::skyline_system, city::city_system.after(skyline::skyline_system), clouds::clouds_system, clouds::lightning_sky_system.after(clouds::clouds_system), wisp::wisp_system.after(fly)))
        .add_systems(Update, alertui::alert_ui_system.after(ai::npc_system))
        .add_systems(Update, sightmarks::sight_marks_system.after(ai::npc_system))
        .add_systems(Last, narrate::narrate_system)
        .add_systems(Update, living::living_hud_system.after(ai::npc_system))
        // Modern Phase 3 (mech.rs): uniforms, framing, the Overwatch seat, lockdowns, killphrases.
        .add_systems(First, mech::mech_system.after(loader::loader_system))
        .add_systems(
            Update,
            (uniforms::uniform_system, framing::framing_system, overwatch::overwatch_system, lockdown::lockdown_system, killphrase::killphrase_system)
                .after(ai::npc_system)
                .after(security::security_system)
                .run_if(living::modern_match),
        )
        .add_systems(Update, hudfade::hud_fade_system)
        .add_plugins(upscale::UpscalePlugin)
        .add_plugins(softmirror::SoftMirrorPlugin)
        .add_plugins(wetness::WetnessPlugin)
        .add_plugins(ssr::SsrPlugin)
        .add_plugins(lmlights::LmLightsPlugin)
        .add_plugins(grass::GrassPlugin)
        .add_plugins(trees::TreesPlugin)
        .add_plugins(statue::StatuePlugin)
        .add_plugins(harbour::HarbourPlugin)
        .add_plugins(crate::holo::HoloPlugin)
        .add_plugins(crate::items_view::ItemsPlugin)
        .add_plugins(crate::cables::CablesPlugin)
        .add_plugins(crate::interior::InteriorPlugin)
        .add_plugins(glass::GlassPlugin)
        .add_systems(PostUpdate, (upscale::dyn_res_system, upscale::upscale_system).chain().before(bevy::camera::CameraUpdateSystems))
        .add_systems(Update, achievements::achievements_system.after(ai::npc_system))
        .add_systems(Update, paddiagram::first_time_system)
        .add_systems(Update, hudfade::first_time_system)
        .add_systems(First, (guided::restore_system, diegetic::restore_system, thirdperson::restore_system).chain())
        .add_systems(PostUpdate, thirdperson::late_layers_system.before(bevy::camera::CameraUpdateSystems))
        .add_systems(PostUpdate, (thirdperson::place_system, diegetic::place_system, guided::place_system).chain().before(bevy::transform::TransformSystems::Propagate).before(bevy::camera::CameraUpdateSystems))
        // Reflections from the camera as it is drawn: after the third-person / terminal camera moves (in Update
        // the reflection was made from the eyes while the view was from the orbit: it dragged across the water).
        .add_systems(PostUpdate, mirror::mirror_system.after(diegetic::place_system).before(bevy::transform::TransformSystems::Propagate).before(bevy::camera::CameraUpdateSystems))
        .add_systems(Update, skyfollow::init_system)
        .add_systems(PostUpdate, skyfollow::room_system.before(skyfollow::follow_system))
        .add_systems(Update, gpudrive::gpu_cull_system)
        .add_systems(PostUpdate, dismember::shrink_system.after(ragdoll::drive_system).before(bevy::transform::TransformSystems::Propagate))
        .add_systems(PostUpdate, scope::scope_system.after(mirror::mirror_system).before(gpudrive::refile_system).before(bevy::transform::TransformSystems::Propagate))
        .add_systems(PostUpdate, gpudrive::refile_system.after(skyfollow::follow_system).after(mirror::mirror_system).before(bevy::camera::visibility::VisibilitySystems::CheckVisibility))
        // Lean Rendering: still mesh-actor parts that share a material and a cell drawn as one mesh (batches.rs);
        // after the transforms (a part that moved leaves its batch the same frame) and before this frame's asset
        // events go out (a rebuilt batch reaches the render world with the part it lost).
        .add_systems(PostUpdate, batches::batch_system.after(bevy::transform::TransformSystems::Propagate).before(bevy::asset::AssetEventSystems).before(bevy::camera::visibility::VisibilitySystems::CheckVisibility))
        .add_systems(PostUpdate, skyfollow::follow_system.after(mirror::mirror_system).before(bevy::transform::TransformSystems::Propagate).before(bevy::camera::CameraUpdateSystems));
}

/// Diegetic screens, elements, Modern Aiming and the credits' easter eggs.
pub(crate) fn add_diegetic_systems(app: &mut App) {
    app
        .add_systems(Update, diegetic::diegetic_system.after(computers::computer_system).after(menus::menu_system))
        .add_systems(Update, diegetic::standby_system.after(diegetic::diegetic_system))
        .add_systems(Update, (elements::shock_system.before(ai::npc_system), elements::fire_system.after(ai::npc_system)))
        .add_systems(Update, aimmode::aim_mode_system.after(hud::aim_system).before(weapons::weapon_system).before(hud::crosshair_system))
        .add_systems(Update, (eggs::matrix_system, eggs::warren_system));
}

/// Conversation and cut-scene input, the cinematic camera, triggers, consys, mission scripts and world requests.
pub(crate) fn add_conversation_systems(app: &mut App) {
    app
        .add_systems(
            PreUpdate,
            (
                consys::capture_input_system.after(keybinds::remap_system),
                cinematic::cinematic_input_system
                    .after(keybinds::remap_system)
                    .before(consys::capture_input_system),
            ),
        )
        .add_systems(
            Update,
            cinematic::cinematic_system
                .after(fly)
                .before(consys::con_view_system)
                .before(classic_hud::classic_hud_system),
        )
        .add_systems(Update, cinematic::exit_signs_system.after(cinematic::cinematic_system).run_if(overhaul::active))
        .add_systems(
            Update,
            (
                triggers::trigger_system.before(consys::consys_system),
                consys::consys_system
                    .after(fly)
                    .after(pickups::frob_system)
                    .before(ai::npc_system)
                    .before(devices::device_system),
                mission::mission_system.before(consys::consys_system),
                ai::world_system
                    .before(ai::npc_system)
                    .after(ai::attach_npcs),
                consys::con_view_system
                    .after(fly)
                    .after(death::death_system)
                    .after(consys::consys_system)
                    .before(classic_hud::classic_hud_system),
            ),
        );
}

/// The HUD, remaster and ragdoll plugins, body effects, the custom materials and their shaders, skeletal posing
/// and gore.
pub(crate) fn add_material_plugins(app: &mut App) {
    app
        .add_plugins(bevy::ui_render::UiMaterialPlugin::<classic_hud::HudLayer>::default())
        .add_plugins(remaster::RemasterPlugin)
        .add_plugins(gpudrive::GpuDrivePlugin)
        .add_plugins(pipecache::PipeCachePlugin)
        .add_plugins(ragdoll::RagdollPlugin)
        .add_plugins(actors::SmoothTurnPlugin)
        .add_systems(
            Update,
            (
                bodyfx::fp_body_system.after(skeletal::mirror_skel_system),
                bodyfx::glow_system.after(bodyfx::fp_body_system),
                bodyfx::coat_system.after(bodyfx::fp_body_system),
                healui::heal_ui_system.before(weapons::weapon_system),
                optfixes::weapon_pointing_system.before(ai::npc_system),
                optfixes::unconscious_death_system.after(explosion::explosion_system),
                wounds::wounds_system.after(ai::npc_system),
            ),
        )
        // Vertex animation posed on the GPU (gpuanim.rs).
        .add_plugins(bevy::pbr::MaterialPlugin::<gpuanim::AnimMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<mirror::MirrorMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<water::WaterMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<clouds::CloudMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<city::CityMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<shadowlight::BspMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<skeletal::ActorMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<weather::RainMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<scope::GlassMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<scope::LensMaterial>::default())
        .add_systems(Startup, scope::setup_lens_shader)
        .init_resource::<water::WaterMats>()
        .init_resource::<gpuanim::GpuAnim>()
        .add_systems(Startup, (gpuanim::setup_anim_shader, mirror::setup_mirror_shader, water::setup_water_shader, clouds::setup_cloud_shader, city::setup_city_shader, shadowlight::setup_bsp_shader, skeletal::setup_shader, weather::setup_rain_shader))
        .add_systems(
            Update,
            (
                gpuanim::gpuanim_setup.before(actors::animate),
                skeletal::spawn_system.after(gpuanim::gpuanim_setup).before(actors::animate),
                skeletal::pose_system.after(actors::animate).before(ai::npc_weapon_models),
                gore::gore_system.after(ai::npc_system),
                wounds::bleed_system.after(wounds::wounds_system).before(gore::gore_system),
                dismember::dismember_system.after(wounds::wounds_system).before(wounds::bleed_system),
                dismember::pieces_system,
                viewblood::view_blood_system.after(gore::gore_system).after(weapons::weapon_system),
                attach::view_attach_system.after(weapons::weapon_system),
            ),
        );
}

/// The classic HUD, the gamma pass and dynamic lights.
pub(crate) fn add_hud_light_systems(app: &mut App) {
    app
        .add_systems(Startup, classic_hud::setup_hud_shader)
        .add_systems(loader::LevelSetup, classic_hud::setup_classic_hud)
        .add_systems(
            Update,
            classic_hud::classic_hud_system
                .after(weapons::weapon_system)
                .after(ai::player_health_ui)
                .after(fly)
                .after(swim::swim_system)
                .before(hud_text),
        )
        .add_plugins(
            bevy::core_pipeline::fullscreen_material::FullscreenMaterialPlugin::<
                dynlight::Brightness,
            >::default(),
        )
        .add_systems(Startup, dynlight::setup_gamma_shader)
        .add_systems(loader::LevelSetup, (dynlight::setup_dynlights, shadowlight::setup_shadow_lights))
        .add_systems(
            Update,
            (
                dynlight::aug_light_system.after(fly),
                dynlight::brightness_key_system,
                dynlight::glow_lights_system.before(dynlight::dynlight_system),
                conlight::con_light_system.before(dynlight::dynlight_system),
                tonemap::tonemap_system,
                ssr::ssr_system,
                dynlight::dynlight_system
                    .after(dynlight::aug_light_system)
                    .after(projectiles::projectile_system)
                    .after(explosion::explosion_system)
                    .after(destruct::flare_system)
                    .after(weapons::weapon_system)
                    .after(ai::npc_weapon_models),
                dynlight::relight_system
                    .after(dynlight::dynlight_system)
                    .after(actors::deco_physics),
                lmlights::lmlights_system.after(dynlight::dynlight_system),
            ),
        );
}

/// Swimming, alarms, critters, spawning, mover damage, fixtures, trash, security, save / load and the frame cap.
pub(crate) fn add_world_systems(app: &mut App) {
    app
        .insert_resource(swim::Swim::default())
        .insert_resource(alarms::Alarms::default())
        .add_systems(
            Update,
            (
                alarms::alarm_system.after(ai::npc_system),
                grenades::danger_system.before(ai::npc_system),
            ),
        )
        .add_systems(
            Update,
            (
                swim::swim_system.after(fly).before(ai::npc_system),
                swim::bubble_system,
            ),
        )
        .insert_resource(critters::Critters::default())
        .insert_resource(spawn::Spawned::default())
        .add_systems(
            Update,
            movers::mover_damage_system
                .after(explosion::explosion_system)
                .after(weapons::weapon_system)
                .after(ai::npc_system)
                .after(projectiles::projectile_system)
                .before(devices::device_system)
                .before(destruct::deco_damage_system),
        )
        .insert_resource(fixtures::Fixtures::default())
        .add_systems(
            Update,
            fixtures::fixture_system
                .after(pickups::frob_system)
                .before(actors::animate),
        )
        .insert_resource(spawn::Generators::default())
        .add_systems(
            Update,
            spawn::generator_system
                .before(spawn::spawn_system)
                .after(fly),
        )
        .insert_resource(trash::TrashState::default())
        .add_systems(
            Update,
            trash::trash_system.after(destruct::deco_damage_system),
        )
        .add_systems(
            Update,
            spawn::spawn_system
                .before(ai::npc_system)
                .before(actors::animate),
        )
        .insert_resource(security::Security::default())
        .add_systems(
            Update,
            // Not after device_system or explosion_system: both run after npc_system, and cameras and turrets
            // must run before the AI. A hack or an EMP blast reaches them a frame later.
            security::security_system
                .before(ai::npc_system)
                .before(actors::deco_physics)
                .before(destruct::deco_damage_system),
        )
        .add_systems(Update, classic_hud::ui_gamma_system)
        .add_systems(First, save::save_first_system)
        .add_systems(Last, save::save_last_system)
        // The frame rate cap waits last of all (framecap.rs).
        .add_systems(Last, (framecap::background_system, framecap::frame_cap_system).chain().after(save::save_last_system));
}

/// Menus, computers, splashes, fish, birds, info displays, sound, drugs and devices.
pub(crate) fn add_menu_systems(app: &mut App) {
    app.add_systems(Update, (crashshare::answer_system, devclass::thermal_system));
    app
        .init_resource::<menus::Menus>()
        .add_systems(
            Update,
            (
                menus::menu_system
                    .after(fly)
                    .after(computers::computer_system)
                    .after(inventory_screen::inventory_screen_system)
                    .after(keybinds::bind_menu_system),
                interp::rotating_system,
            ),
        )
        .init_resource::<computers::Computers>()
        .add_systems(
            Update,
            computers::computer_system
                .after(keybinds::bind_menu_system)
                .after(inventory_screen::inventory_screen_system)
                .after(security::security_system),
        )
        .insert_resource(splash::Splashes::default())
        .add_systems(
            Update,
            splash::splash_system
                .after(ai::npc_system)
                .after(grenades::grenade_system)
                .after(destruct::deco_damage_system),
        )
        .insert_resource(fish::FishState::default())
        .add_systems(
            Update,
            fish::fish_system
                .after(fly)
                .after(weapons::weapon_system)
                .after(explosion::explosion_system)
                .after(projectiles::projectile_system),
        )
        .add_systems(
            Update,
            critters::critter_system
                .after(fly)
                .after(weapons::weapon_system)
                .after(stealth::footstep_system)
                .before(ai::npc_system),
        )
        .add_systems(
            Update,
            (
                info::info_system.after(pickups::frob_system),
                sound::npc_footstep_system
                    .after(ai::npc_system)
                    .before(sound::sound_system),
                sound::sound_system
                    .after(fly)
                    .after(ai::npc_system)
                    .after(weapons::weapon_system)
                    .after(explosion::explosion_system)
                    .after(movers::tick_movers),
                drug::drug_system.before(fly),
                drug::scope_sway_system.before(fly).after(hud::aim_system),
                devices::device_system
                    .after(pickups::frob_system)
                    .after(frobui::frob_target_system),
            ),
        );
}
