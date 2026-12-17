//! How the renderer is created: which graphics API, and wgpu's indirect-draw validation.
//!
//! Every draw goes through indirect multi-draw calls (Bevy's GPU-driven batching). wgpu checks each indirect call's
//! arguments on the GPU (a compute pass per render pass, ~20 buffers of 10 MB kept for it, and the extra tracking
//! when the command buffers are finished and submitted on the render thread). Bevy turns that check off - except
//! when DirectX 12 is among the APIs that may be picked, because wgpu's DX12 backend needs it to pass the first
//! instance of each draw. The default API list includes DX12 on every platform's build, so the check stayed on
//! with Vulkan (Windows, Linux, Steam Deck, Android) and Metal (macOS) too.
//!
//! So the API is named outright where it's known to work: Vulkan on Linux and Android, Metal on macOS, and on Windows
//! Vulkan when a real (non-software) Vulkan GPU answers a quick probe - the same adapter the default list picked
//! on such machines (Vulkan is tried before DX12). Without one, Windows keeps the default list (DX12 then, with the
//! check). `WGPU_BACKEND` set by the player overrides all of this; `DXVIEW_INDIRECT_VALIDATION=1` keeps the check.

use bevy::render::settings::{Backends, InstanceFlags, WgpuSettings};

/// The binding-array features Bevy's bindless materials need.
const BINDLESS_FEATURES: bevy::render::settings::WgpuFeatures = bevy::render::settings::WgpuFeatures::TEXTURE_BINDING_ARRAY
    .union(bevy::render::settings::WgpuFeatures::BUFFER_BINDING_ARRAY)
    .union(bevy::render::settings::WgpuFeatures::STORAGE_RESOURCE_BINDING_ARRAY)
    .union(bevy::render::settings::WgpuFeatures::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING)
    .union(bevy::render::settings::WgpuFeatures::PARTIALLY_BOUND_BINDING_ARRAY);


/// What the GPU offers, read once at start-up from the adapter the game will most likely get (Vulkan on Windows,
/// Linux and Android, Metal on macOS; DirectX 12 on Windows machines without a Vulkan GPU). Every renderer choice is
/// made from this in `choices()`, not from the GPU's name - the name only picks out known driver faults (`Quirk`).
#[derive(Clone, Debug)]
pub struct GpuCaps {
    pub name: String,
    pub driver: String,
    pub backend: &'static str,
    pub kind: &'static str,
    pub family: GpuFamily,
    /// Binding arrays (Bevy's bindless materials) and how many elements one stage may index.
    pub bindless: bool,
    pub binding_array_elements: u32,
    /// Indirect draws that carry their own first instance (Bevy's GPU-driven batching needs it).
    pub indirect_first_instance: bool,
    pub multi_draw_indirect_count: bool,
    /// Compressed texture formats: BC (desktop), ETC2 and ASTC (phones).
    pub bc: bool,
    pub etc2: bool,
    pub astc: bool,
    pub timestamps: bool,
    /// The driver can save compiled pipelines between runs.
    pub pipeline_cache: bool,
    pub storage_buffers_per_stage: u32,
    pub storage_textures_per_stage: u32,
    pub max_texture_2d: u32,
    pub color_bytes_per_sample: u32,
    /// From the probe (false = nothing answered; the table then holds desktop defaults).
    pub probed: bool,
}

impl GpuCaps {
    fn unknown() -> Self {
        GpuCaps {
            name: "unknown".into(),
            driver: String::new(),
            backend: "default",
            kind: "unknown",
            family: GpuFamily::Desktop,
            bindless: true,
            binding_array_elements: 0,
            indirect_first_instance: true,
            multi_draw_indirect_count: false,
            bc: true,
            etc2: false,
            astc: false,
            timestamps: false,
            pipeline_cache: false,
            storage_buffers_per_stage: 8,
            storage_textures_per_stage: 4,
            max_texture_2d: 8192,
            color_bytes_per_sample: 32,
            probed: false,
        }
    }

    fn from_adapter(a: &wgpu::Adapter, backend: &'static str) -> Self {
        use wgpu::Features as F;
        let (info, l, f) = (a.get_info(), a.limits(), a.features());
        let kind = match info.device_type {
            wgpu::DeviceType::DiscreteGpu => "discrete",
            wgpu::DeviceType::IntegratedGpu => "integrated",
            wgpu::DeviceType::VirtualGpu => "virtual",
            wgpu::DeviceType::Cpu => "software",
            wgpu::DeviceType::Other => "other",
        };
        GpuCaps {
            family: family_of(&info.name),
            name: info.name.clone(),
            driver: info.driver_info.clone(),
            backend,
            kind,
            bindless: f.contains(BINDLESS_FEATURES),
            binding_array_elements: l.max_binding_array_elements_per_shader_stage,
            indirect_first_instance: f.contains(F::INDIRECT_FIRST_INSTANCE),
            multi_draw_indirect_count: f.contains(F::MULTI_DRAW_INDIRECT_COUNT),
            bc: f.contains(F::TEXTURE_COMPRESSION_BC),
            etc2: f.contains(F::TEXTURE_COMPRESSION_ETC2),
            astc: f.contains(F::TEXTURE_COMPRESSION_ASTC),
            timestamps: f.contains(F::TIMESTAMP_QUERY),
            pipeline_cache: f.contains(F::PIPELINE_CACHE),
            storage_buffers_per_stage: l.max_storage_buffers_per_shader_stage,
            storage_textures_per_stage: l.max_storage_textures_per_shader_stage,
            max_texture_2d: l.max_texture_dimension_2d,
            color_bytes_per_sample: l.max_color_attachment_bytes_per_sample,
            probed: true,
        }
    }

    fn line(&self) -> String {
        let yn = |b: bool| if b { "yes" } else { "no" };
        format!(
            "gpu: {} ({}, {} via {}{}) binding arrays {} ({}), first-instance indirect {}, indirect count {}, \
             BC {} ETC2 {} ASTC {}, timestamps {}, pipeline cache {}, storage buffers {} textures {}, 2D {}, \
             colour bytes {}",
            self.name, self.kind, self.driver, self.backend, if self.probed { "" } else { ", not probed" },
            yn(self.bindless), self.binding_array_elements, yn(self.indirect_first_instance),
            yn(self.multi_draw_indirect_count), yn(self.bc), yn(self.etc2), yn(self.astc), yn(self.timestamps),
            yn(self.pipeline_cache), self.storage_buffers_per_stage, self.storage_textures_per_stage,
            self.max_texture_2d, self.color_bytes_per_sample
        )
    }
}

static CAPS: std::sync::OnceLock<GpuCaps> = std::sync::OnceLock::new();

/// The adapter Bevy would pick (it asks for high performance): a discrete GPU first, then integrated, then any
/// other real one, a software rasteriser last.
fn best(adapters: &[wgpu::Adapter]) -> Option<&wgpu::Adapter> {
    let rank = |a: &&wgpu::Adapter| match a.get_info().device_type {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::Other => 2,
        wgpu::DeviceType::Cpu => 3,
    };
    adapters.iter().min_by_key(rank)
}

fn enumerate(b: wgpu::Backends) -> Vec<wgpu::Adapter> {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = b;
    desc.flags = wgpu::InstanceFlags::empty();
    let inst = wgpu::Instance::new(desc);
    bevy::tasks::block_on(inst.enumerate_adapters(b))
}

/// Look at the GPU once, before anything decides on the look, the mods or the drawing path, and print what it
/// offers and what was chosen (stdout, the run log and the start-up log: the lines bug reports need).
pub fn probe() {
    caps();
    choices();
}

pub fn caps() -> &'static GpuCaps {
    CAPS.get_or_init(|| {
        let t0 = std::time::Instant::now();
        let mut found: Option<GpuCaps> = None;
        for (b, name) in probe_order() {
            let adapters = enumerate(b);
            if let Some(a) = best(&adapters) {
                // A software rasteriser on Windows means "no Vulkan GPU": try the next API.
                if cfg!(windows) && a.get_info().device_type == wgpu::DeviceType::Cpu {
                    continue;
                }
                found = Some(GpuCaps::from_adapter(a, name));
                break;
            }
        }
        let c = found.unwrap_or_else(GpuCaps::unknown);
        let line = format!("{} [{} ms]", c.line(), t0.elapsed().as_millis());
        println!("{line}");
        crate::platform::note(&line);
        c
    })
}

fn probe_order() -> Vec<(wgpu::Backends, &'static str)> {
    if cfg!(target_os = "macos") {
        vec![(wgpu::Backends::METAL, "Metal")]
    } else if cfg!(windows) {
        vec![(wgpu::Backends::VULKAN, "Vulkan"), (wgpu::Backends::DX12, "DirectX 12")]
    } else if cfg!(any(target_os = "linux", target_os = "android")) {
        vec![(wgpu::Backends::VULKAN, "Vulkan")]
    } else {
        vec![]
    }
}

/// The GPU family, from the name (only used to look up driver faults and per-family defaults).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuFamily {
    Desktop,
    /// Qualcomm Snapdragon.
    Adreno,
    /// Arm.
    Mali,
    /// PowerVR, Samsung Xclipse and others on phones.
    OtherMobile,
}

fn family_of(name: &str) -> GpuFamily {
    // Test aid: take a phone family's faults and defaults on any GPU.
    match std::env::var("DXVIEW_GPU_FAMILY").ok().as_deref() {
        Some("mali") => return GpuFamily::Mali,
        Some("adreno") => return GpuFamily::Adreno,
        Some("mobile") => return GpuFamily::OtherMobile,
        Some("desktop") => return GpuFamily::Desktop,
        _ => {}
    }
    if crate::util::contains_ci(name, "adreno") {
        GpuFamily::Adreno
    } else if crate::util::contains_ci(name, "mali") || crate::util::contains_ci(name, "immortalis") {
        GpuFamily::Mali
    } else if crate::platform::android() {
        GpuFamily::OtherMobile
    } else {
        GpuFamily::Desktop
    }
}


/// Every renderer choice the GPU decides, in one place. Each is made from `GpuCaps` (and a short list of known
/// driver faults by family); each can be forced for a test or a player's workaround by `gpu.txt` in the data
/// folder (`key=1` / `key=0` lines) or `DXVIEW_GPU="key=0,key=1"`.
#[derive(Clone, Debug)]
pub struct GpuChoices {
    /// GPU-driven drawing: indirect multi-draws (off = Bevy's NoIndirectDrawing on every camera).
    pub gpu_driven: bool,
    /// Visibility worked out on the GPU (gpudrive).
    pub gpu_cull: bool,
    /// Characters posed by the vertex-animation shader (off = posed on the CPU).
    pub gpu_anim: bool,
    /// Bevy's bindless materials (binding arrays).
    pub bindless: bool,
    /// Screen read-back for save thumbnails.
    pub save_thumbnails: bool,
    /// The full dynamic light pool (off = the small one for tile renderers).
    pub full_light_pool: bool,
    /// 4x MSAA as the default Anti-Aliasing setting.
    pub msaa_default: bool,
    /// The world drawn at full size by default (off = Render Resolution 67%).
    pub full_scale_default: bool,
    /// Modern, its enhancements and mods may be offered.
    pub modern: bool,
    /// DXT1 textures sent to the GPU compressed (BC1).
    pub bc_textures: bool,
    /// The driver's pipeline cache kept on disk between runs (pipecache).
    pub pipeline_cache: bool,
    /// Opaque level textures encoded to ETC2 at load (GPUs without BC formats: phones).
    pub etc2_textures: bool,
}

const CHOICE_KEYS: [&str; 12] = [
    "gpu_driven", "gpu_cull", "gpu_anim", "bindless", "save_thumbnails", "full_light_pool", "msaa_default",
    "full_scale_default", "modern", "bc_textures", "pipeline_cache", "etc2_textures",
];

impl GpuChoices {
    fn slot(&mut self, key: &str) -> Option<&mut bool> {
        Some(match key {
            "gpu_driven" => &mut self.gpu_driven,
            "gpu_cull" => &mut self.gpu_cull,
            "gpu_anim" => &mut self.gpu_anim,
            "bindless" => &mut self.bindless,
            "save_thumbnails" => &mut self.save_thumbnails,
            "full_light_pool" => &mut self.full_light_pool,
            "msaa_default" => &mut self.msaa_default,
            "full_scale_default" => &mut self.full_scale_default,
            "modern" => &mut self.modern,
            "bc_textures" => &mut self.bc_textures,
            "pipeline_cache" => &mut self.pipeline_cache,
            "etc2_textures" => &mut self.etc2_textures,
            _ => return None,
        })
    }

    fn get(&self, key: &str) -> bool {
        self.clone().slot(key).map(|b| *b).unwrap_or(false)
    }
}

/// A fault seen on real devices that the features don't show. Each says what it turns off and why.
struct Quirk {
    family: GpuFamily,
    off: &'static [&'static str],
    why: &'static str,
}

const QUIRKS: &[Quirk] = &[
    Quirk {
        family: GpuFamily::Mali,
        off: &["gpu_driven", "gpu_cull", "gpu_anim", "save_thumbnails"],
        why: "Mali phones closed when the first map with characters loaded on the GPU-driven path",
    },
    Quirk {
        family: GpuFamily::Mali,
        off: &["full_light_pool", "msaa_default", "full_scale_default"],
        why: "Mali tilers are short of bandwidth: smaller light pool, no MSAA, 67% render resolution by default",
    },
    Quirk {
        family: GpuFamily::Mali,
        off: &["pipeline_cache", "etc2_textures"],
        why: "a Mali phone (Galaxy A25) drew no world after these two arrived: HUD over an uncleared screen",
    },
    Quirk {
        family: GpuFamily::Mali,
        off: &["modern"],
        why: "Modern's passes are too heavy for Mali phones",
    },
    Quirk {
        family: GpuFamily::OtherMobile,
        off: &["modern"],
        why: "Modern untested on this phone GPU",
    },
];

static CHOICES: std::sync::OnceLock<GpuChoices> = std::sync::OnceLock::new();

pub fn choices() -> &'static GpuChoices {
    CHOICES.get_or_init(|| {
        let c = caps();
        let mut ch = GpuChoices {
            gpu_driven: c.indirect_first_instance,
            gpu_cull: c.indirect_first_instance,
            gpu_anim: true,
            // Phones: Snapdragon ones that offer binding arrays dropped to the background at start on that path
            // (GitHub issue #62), so no phone takes it.
            bindless: c.bindless && !crate::platform::android(),
            save_thumbnails: true,
            full_light_pool: true,
            msaa_default: true,
            full_scale_default: true,
            modern: true,
            bc_textures: c.bc || !c.probed,
            pipeline_cache: c.pipeline_cache,
            etc2_textures: c.etc2 && !c.bc,
        };
        let mut why: Vec<String> = Vec::new();
        if !c.indirect_first_instance {
            why.push("no first-instance indirect draws: gpu_driven, gpu_cull off".into());
        }
        if c.bindless && !ch.bindless {
            why.push("phone: bindless off (issue #62)".into());
        }
        for q in QUIRKS.iter().filter(|q| q.family == c.family) {
            for k in q.off {
                if let Some(b) = ch.slot(k) {
                    *b = false;
                }
            }
            why.push(format!("{}: {} off", q.why, q.off.join(", ")));
        }
        // Old switches, kept.
        if env_on!("DXVIEW_SAFE_GPU") {
            for k in ["gpu_driven", "gpu_cull", "gpu_anim", "save_thumbnails", "full_light_pool"] {
                *ch.slot(k).unwrap() = false;
            }
            why.push("DXVIEW_SAFE_GPU".into());
        }
        if env_on!("DXVIEW_NO_BINDLESS") {
            ch.bindless = false;
        }
        if env_on!("DXVIEW_CPU_CULL") {
            ch.gpu_cull = false;
        }
        if env_on!("DXVIEW_CPU_ANIM") {
            ch.gpu_anim = false;
        }
        if env_on!("DXVIEW_NO_BC1") {
            ch.bc_textures = false;
        }
        if crate::platform::android() {
            match std::env::var("DXVIEW_ANDROID_MODERN").ok().as_deref() {
                Some("1") => ch.modern = true,
                Some("0") => ch.modern = false,
                _ => {}
            }
        } else {
            // Desktop: always (the family list only names phones).
            ch.modern = true;
        }
        for (k, v, from) in overrides() {
            if let Some(b) = ch.slot(&k) {
                *b = v;
                why.push(format!("{from}: {k}={}", v as u8));
            }
        }
        let table: Vec<String> =
            CHOICE_KEYS.iter().map(|k| format!("{k} {}", if ch.get(k) { "on" } else { "off" })).collect();
        let line = format!("gpu choices: {}", table.join(", "));
        println!("{line}");
        crate::platform::note(&line);
        for w in &why {
            println!("gpu:   {w}");
            crate::platform::note(&format!("gpu:   {w}"));
        }
        ch
    })
}

/// `gpu.txt` in the data folder, then `DXVIEW_GPU` (later wins).
fn overrides() -> Vec<(String, bool, &'static str)> {
    let mut out = Vec::new();
    let mut take = |text: &str, from: &'static str| {
        for part in text.split([',', '\n', ';']) {
            let part = part.trim();
            if part.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = part.split_once('=') {
                let v = v.trim();
                let on = matches!(v, "1" | "on" | "true" | "yes");
                let off = matches!(v, "0" | "off" | "false" | "no");
                if on || off {
                    out.push((k.trim().to_ascii_lowercase(), on, from));
                }
            }
        }
    };
    if let Ok(t) = std::fs::read_to_string(unreal_pkg::paths::data_dir().join("gpu.txt")) {
        take(&t, "gpu.txt");
    }
    if let Ok(t) = std::env::var("DXVIEW_GPU") {
        take(&t, "DXVIEW_GPU");
    }
    out
}

/// The simple drawing path: no GPU-driven indirect draws (Bevy's NoIndirectDrawing on every camera).
pub fn safe_gpu() -> bool {
    !choices().gpu_driven
}

/// Modern, its enhancements and mods may run here.
pub fn modern_capable() -> bool {
    choices().modern
}

fn bindless_fits() -> bool {
    choices().bindless
}

pub fn wgpu_settings() -> WgpuSettings {
    let mut s = WgpuSettings::default();
    // No binding arrays: every material takes its non-bindless path (phones, or DXVIEW_NO_BINDLESS / gpu.txt).
    if !bindless_fits() {
        s.disabled_features = Some(BINDLESS_FEATURES);
        println!("gpu: binding arrays off");
    }
    // Test aid: the WebGPU baseline limits (16 sampled textures / samplers per stage...), what small GPUs offer.
    if env_on!("DXVIEW_BASE_LIMITS") {
        s.constrained_limits = Some(bevy::render::settings::WgpuLimits::default());
        println!("gpu: baseline limits (DXVIEW_BASE_LIMITS)");
    }
    if std::env::var_os("WGPU_BACKEND").is_some() || env_on!("DXVIEW_INDIRECT_VALIDATION") {
        return s;
    }
    let Some(b) = native_backend() else { return s };
    s.backends = Some(b);
    s.instance_flags.remove(InstanceFlags::VALIDATION_INDIRECT_CALL);
    // The player's WGPU_* flag variables still win.
    s.instance_flags = s.instance_flags.with_env();
    println!("gpu: {b:?} only, indirect draw validation off");
    s
}

#[cfg(target_os = "macos")]
fn native_backend() -> Option<Backends> {
    Some(Backends::METAL)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn native_backend() -> Option<Backends> {
    Some(Backends::VULKAN)
}

#[cfg(windows)]
fn native_backend() -> Option<Backends> {
    (caps().backend == "Vulkan").then_some(Backends::VULKAN)
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux", target_os = "android")))]
fn native_backend() -> Option<Backends> {
    None
}
