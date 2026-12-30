//! Screens, menus, the HUD and what draws them.

pub(crate) mod alertui;
pub(crate) mod sightmarks;
pub(crate) mod narrate;
pub(crate) mod augdisplay;
pub(crate) mod actionwheel;
pub(crate) mod augwheel;
pub(crate) mod classic_hud;
pub(crate) mod computers;
pub(crate) mod conui;
pub(crate) mod credits;
pub(crate) mod desktop;
pub(crate) mod diegetic;
pub(crate) mod fps;
pub(crate) mod frobui;
pub(crate) mod glyphs;
pub(crate) mod healui;
pub(crate) mod holo;
pub(crate) mod hud;
pub(crate) mod hudfade;
pub(crate) mod info;
pub(crate) mod inventory_screen;
pub(crate) mod menus;
pub(crate) mod menuui;
pub(crate) mod modscreen;
pub(crate) mod outfit_view;
pub(crate) mod marks;
pub(crate) mod items_view;
pub(crate) mod hud3d;
pub(crate) mod figure_view;
pub(crate) mod paddiagram;
pub(crate) mod persona;
pub(crate) mod prompts;
pub(crate) mod snap;
// (Bevy 0.20 deprecates ui::Interaction; its replacement needs the picking plugins, which are off.)
#[allow(deprecated)]
pub(crate) mod spawnmenu;
pub(crate) mod terminals;
pub(crate) mod uicanvas;
pub(crate) mod uinode;
pub(crate) mod updates;
pub(crate) mod welcome;
