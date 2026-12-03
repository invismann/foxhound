//! Native output sizes, for a title profile's `native_output` group
//! (`docs/title-profile-format.md`): the display mode (`output_width` x
//! `output_height`), the scanout reservation for it (`scanout_bytes`), and
//! the scene's scale of the output (`scene_scale`). The numbers here are the
//! console's: what a 1440p-tall output is, and how its tiled scanout
//! surfaces lay out. The `interface_canvas` group keeps the console's 4K
//! interface layout on a smaller 16:9 output.
//!
//! The native-output idea and its sizes come from DexNom's fork
//! (DexNom/VIctory, GPL-3.0-or-later).

use anyhow::Result;
use victory_formats::texture::{Dimension, Swizzle, Texture, TextureDesc};

pub(super) const WIDTH: u32 = 2560;
pub(super) const HEIGHT: u32 = 1440;
pub(super) const ULTRAWIDE_WIDTH: u32 = 3440;
const WIDE_1610: (u32, u32) = (1920, 1200);
pub(super) const CANVAS: (u32, u32) = (3840, 2160);
// The unscaled 3440x1440 scene exceeded the stock budget (upstream PR #422).
const WIDE_SCENE_SCALE: f32 = 0.7;

fn keeps_canvas(width: u32, height: u32) -> bool {
    u64::from(width) * 9 == u64::from(height) * 16 && width < CANVAS.0
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Output {
    Standard,
    Native1200,
    Ultrawide,
    Superwide1080,
    Superwide1440,
    Scaled1080,
}

impl Output {
    pub(super) fn ultrawide(value: Option<&str>) -> Option<Self> {
        match value {
            Some("1" | "3440x1440") => Some(Self::Ultrawide),
            Some("3840x1080") => Some(Self::Superwide1080),
            Some("5120x1440") => Some(Self::Superwide1440),
            _ => None,
        }
    }

    fn named(value: &str) -> Option<Self> {
        let (width, height) = value.trim().split_once('x')?;
        let size = (width.trim().parse().ok()?, height.trim().parse().ok()?);
        (Self::Native1200.size() == size).then_some(Self::Native1200)
    }

    pub(super) fn size(self) -> (u32, u32) {
        match self {
            Self::Standard | Self::Scaled1080 => (WIDTH, HEIGHT),
            Self::Native1200 => WIDE_1610,
            Self::Ultrawide => (ULTRAWIDE_WIDTH, HEIGHT),
            Self::Superwide1080 => (3840, 1080),
            Self::Superwide1440 => (5120, 1440),
        }
    }

    pub(super) fn is_wide(self) -> bool {
        matches!(
            self,
            Self::Ultrawide | Self::Superwide1080 | Self::Superwide1440
        )
    }

    #[cfg(windows)]
    pub(super) fn is_superwide(self) -> bool {
        matches!(self, Self::Superwide1080 | Self::Superwide1440)
    }

    pub(super) fn scene(self) -> (u32, u32, f32) {
        let (width, height) = self.size();
        match self {
            Self::Superwide1080 | Self::Superwide1440 => (width, height, 1.0),
            _ => scene_for(width, height, self == Self::Scaled1080),
        }
    }
}

/// The console's scene scale when the upscaler does not choose the render size.
fn scene_for(width: u32, height: u32, render_1080p: bool) -> (u32, u32, f32) {
    if render_1080p {
        (1920, 1080, 1920.0 / width as f32)
    } else if width > WIDTH {
        let s = WIDE_SCENE_SCALE;
        ((width as f32 * s).round() as u32, (height as f32 * s).round() as u32, s)
    } else {
        (width, height, 1.0)
    }
}

fn surface_bytes((width, height): (u32, u32)) -> Result<u64> {
    let texture = Texture::new(&TextureDesc {
        dimension: Dimension::Tex2d,
        width,
        height,
        depth_or_array: 1,
        mips: 1,
        format: 28,
        samples: 1,
        swizzle: Swizzle::SW_64KB_D_X,
    })
    .map_err(|error| anyhow::anyhow!("scanout layout for a {width}x{height} output: {error:?}"))?;
    Ok(texture.size.next_multiple_of(64 * 1024))
}

pub(super) fn scanout_bytes(output: (u32, u32)) -> Result<u32> {
    Ok(u32::try_from((surface_bytes(output)? * 2).next_multiple_of(2 << 20))?)
}

/// Two scanout surfaces each for the output and the 4K interface canvas.
fn canvas_scanout_bytes(output: (u32, u32)) -> Result<u32> {
    let both = (surface_bytes(output)? + surface_bytes(CANVAS)?) * 2;
    Ok(u32::try_from(both.next_multiple_of(2 << 20))?)
}

#[cfg(windows)]
pub(super) fn requested_output() -> Option<Output> {
    let wide = std::env::var("VICTORY_NATIVE_ULTRAWIDE").ok();
    Output::ultrawide(wide.as_deref())
        .or_else(|| {
            std::env::var("VICTORY_NATIVE_OUTPUT")
                .ok()
                .and_then(|value| Output::named(&value))
        })
        .or_else(|| enabled("VICTORY_RENDER_1080P").then_some(Output::Scaled1080))
        .or_else(|| enabled("VICTORY_NATIVE_1440P").then_some(Output::Standard))
}

#[cfg(windows)]
fn enabled(key: &str) -> bool {
    std::env::var_os(key).is_some_and(|value| value == "1")
}

#[cfg(windows)]
pub(super) fn upscaler_values(mode: victory_hle::streamline::Mode) -> victory_profile::Values {
    victory_profile::Values::default()
        .u8("upscaler_mode", mode.ffx_mode())
        .f32("upscaler_scale", mode.scale())
}

#[cfg(windows)]
pub(super) fn scale_values(scale: f32) -> victory_profile::Values {
    victory_profile::Values::default().f32("scene_scale", scale)
}

#[cfg(windows)]
pub(super) fn apply_stock_upscaler(
    mode: victory_hle::streamline::Mode,
    profile: Option<&victory_profile::Profile>,
    image: &mut victory_loader::PreparedImage,
) -> Result<()> {
    use anyhow::Context;

    let profile = profile.context("the upscaler needs a matching title profile")?;
    victory_loader::patch_groups::apply_prepared(
        profile,
        &[
            ("upscaler_path", &upscaler_values(mode)),
            ("scene_scale", &scale_values(mode.scale())),
        ],
        image,
    )?;
    Ok(())
}

#[cfg(windows)]
fn scene_needs_wide_pool((width, height): (u32, u32)) -> bool {
    u64::from(width) * u64::from(height) > u64::from(WIDTH) * u64::from(HEIGHT)
}

#[cfg(windows)]
pub(super) struct PlannedOutput {
    runs: Vec<(u64, Vec<u8>)>,
    array: Option<(u32, u32)>,
    pub scene: (u32, u32),
    pub upscaler: Option<victory_hle::streamline::Mode>,
    pub canvas: bool,
}

#[cfg(windows)]
impl PlannedOutput {
    pub(super) fn apply(&self, image: &mut victory_loader::PreparedImage) -> Result<()> {
        if let Some((rva, bytes)) = self.array {
            image.reserve_scene_array(rva, bytes)?;
        }
        victory_loader::patch_groups::write_prepared(&self.runs, image);
        Ok(())
    }
}

#[cfg(windows)]
fn plan_output(
    preset: Output,
    route: Option<victory_hle::streamline::Mode>,
    profile: &victory_profile::Profile,
    image: &victory_loader::PreparedImage,
    execute: bool,
    canvas: bool,
) -> Result<PlannedOutput> {
    use anyhow::Context;
    use victory_profile::Values;

    let (width, height) = preset.size();
    let (scene, scale) = if let Some(upscaler) = route {
        let [w, h] = upscaler.render_size([width, height]);
        ((w, h), upscaler.scale())
    } else {
        let (w, h, scale) = preset.scene();
        ((w, h), scale)
    };
    anyhow::ensure!(scene.0 <= 4096, "the {}x{} scene exceeds the 4096-pixel directional-shadow limit; select a lower render scale", scene.0, scene.1);

    let mode = if canvas { CANVAS } else { (width, height) };
    let scanout = if canvas {
        canvas_scanout_bytes(preset.size())?
    } else {
        scanout_bytes(preset.size())?
    };
    let output = interface_values(mode).u32("scanout_bytes", scanout);
    let interface = interface_values((width, height));
    let scale = scale_values(scale);
    let mut groups = vec![("native_output", &output), ("scene_scale", &scale)];
    if canvas {
        groups.push(("interface_canvas", &interface));
    } else if profile.has_group("native_viewport") {
        groups.push(("native_viewport", &output));
    }

    let upscaler = route.map(upscaler_values);
    if let Some(up) = &upscaler {
        groups.push(("upscaler_path", up));
    }

    let memory = Values::default();
    let array = if scene_needs_wide_pool(scene) {
        let place = |name| {
            profile
                .place(name)
                .with_context(|| format!("the title profile needs {name}"))
        };
        let rva = u32::try_from(place("wide_scene_array_rva")?)?;
        let bytes = u32::try_from(place("wide_scene_array_bytes")?)?;
        let minimum = place("wide_scene_commit_bytes")?;
        anyhow::ensure!(
            minimum != 0,
            "the wide display commit budget must be positive"
        );
        if execute && let Some(available) = available_commit() {
            anyhow::ensure!(
                minimum <= available,
                "the {width}-pixel output needs {} MiB of available Windows commit; {} MiB is available",
                minimum.div_ceil(1 << 20),
                available >> 20
            );
        }
        groups.push(("wide_scene_pool", &memory));
        Some((rva, bytes))
    } else {
        None
    };

    let runs = victory_loader::patch_groups::plan_prepared(profile, &groups, image)?;
    Ok(PlannedOutput {
        runs,
        array,
        scene,
        upscaler: route,
        canvas,
    })
}

#[cfg(windows)]
fn interface_values((width, height): (u32, u32)) -> victory_profile::Values {
    victory_profile::Values::default()
        .u32("output_width", width)
        .u32("output_height", height)
}

#[cfg(windows)]
fn keep_interface_canvas(
    preset: Output,
    profile: &victory_profile::Profile,
    image: &victory_loader::PreparedImage,
    want_canvas: bool,
) -> bool {
    let (width, height) = preset.size();
    if !keeps_canvas(width, height) {
        return false;
    }
    if !want_canvas {
        println!("interface      laid out at the output's size (VICTORY_INTERFACE_CANVAS=0)");
        return false;
    }
    if !profile.has_group("interface_canvas") {
        println!("interface      laid out at the output's size: the title profile has no interface_canvas group");
        return false;
    }
    let interface = interface_values((width, height));
    match victory_loader::patch_groups::plan_prepared(profile, &[("interface_canvas", &interface)], image) {
        Ok(_) => true,
        Err(error) => {
            println!("interface      laid out at the output's size: the 4K canvas was not patched in: {error:#}");
            false
        }
    }
}

#[cfg(windows)]
pub(super) fn plan_with_fallback(
    preset: Output,
    route: Option<victory_hle::streamline::Mode>,
    profile: &victory_profile::Profile,
    image: &victory_loader::PreparedImage,
    execute: bool,
    want_canvas: bool,
) -> Result<PlannedOutput> {
    let canvas = keep_interface_canvas(preset, profile, image, want_canvas);
    if let Some(mode) = route {
        let routed = if preset == Output::Scaled1080 {
            Output::Standard
        } else {
            preset
        };
        match plan_output(routed, Some(mode), profile, image, execute, canvas) {
            Ok(plan) => return Ok(plan),
            Err(error) => {
                println!("upscaling      the FidelityFX path was not patched in: {error:#}")
            }
        }
    }
    plan_output(preset, None, profile, image, execute, canvas)
}

#[cfg(windows)]
fn available_commit() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: Windows fills the initialized, correctly sized structure.
    let found = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
    found.then_some(status.ullAvailPageFile)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_and_scale_follow_the_width() {
        assert_eq!(Output::Standard.scene(), (2560, 1440, 1.0));
        assert_eq!(Output::Native1200.scene(), (1920, 1200, 1.0));
        assert_eq!(Output::Scaled1080.scene(), (1920, 1080, 0.75));
        assert_eq!(Output::Ultrawide.scene(), (2408, 1008, WIDE_SCENE_SCALE));
        assert_eq!(Output::Superwide1080.scene(), (3840, 1080, 1.0));
        assert_eq!(Output::Superwide1440.scene(), (5120, 1440, 1.0));
    }

    #[test]
    fn a_wide_scene_without_an_upscaler_stays_inside_the_profile_budget() {
        let (w, h, scale) = Output::Ultrawide.scene();
        assert!(w <= WIDTH && h <= HEIGHT, "{w}x{h}");
        assert_eq!(ULTRAWIDE_WIDTH as f32 * scale, w as f32);
        assert_eq!(HEIGHT as f32 * scale, h as f32);
    }

    #[test]
    fn only_known_outputs_are_named() {
        assert_eq!(Output::named("1920x1200"), Some(Output::Native1200));
        assert_eq!(Output::named(" 1920 x 1200 "), Some(Output::Native1200));
        assert_eq!(Output::named("3840x2400"), None);
        assert_eq!(Output::named("junk"), None);
    }

    #[test]
    fn scanouts_are_whole_2_mib() {
        for preset in [
            Output::Standard,
            Output::Native1200,
            Output::Ultrawide,
            Output::Superwide1080,
            Output::Superwide1440,
        ] {
            let (width, height) = preset.size();
            let bytes = scanout_bytes(preset.size()).unwrap();
            assert_eq!(bytes % (2 << 20), 0);
            assert!(u64::from(bytes) >= 2 * u64::from(width) * u64::from(height) * 4);
        }
    }

    #[test]
    fn selects_native_ultrawide_presets() {
        assert_eq!(Output::ultrawide(Some("1")), Some(Output::Ultrawide));
        assert_eq!(
            Output::ultrawide(Some("3840x1080")),
            Some(Output::Superwide1080)
        );
        assert_eq!(
            Output::ultrawide(Some("5120x1440")),
            Some(Output::Superwide1440)
        );
    }

    #[cfg(windows)]
    #[test]
    fn fidelityfx_on_stock_output_survives_a_refused_native_plan() {
        use victory_hle::streamline::Mode;

        let exe = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let mut image = victory_loader::prepare(&exe).unwrap();
        let section = &image.info.sections[0];
        let file = section.file_offset as usize;
        let rva = section.rva;
        let text = format!(
            "format = 1\n[image]\nblake3 = \"{}\"\n\
             [[patch]]\ngroup = \"upscaler_path\"\noffset = {rva}\n\
             stock = \"{:02x}\"\nreplace = \"{{upscaler_mode:u8}}\"\n\
             [[patch]]\ngroup = \"scene_scale\"\noffset = {}\n\
             stock = \"{}\"\nreplace = \"{{scene_scale:f32}}\"\n",
            image.original_hash.to_hex(),
            image.bytes[file],
            rva + 1,
            victory_profile::hex_of(&image.bytes[file + 1..file + 5])
        );
        let profile = victory_profile::Profile::parse(
            &text, std::path::Path::new("."), image.original_hash.as_bytes(),
        ).unwrap();
        let mode = Mode::Balanced;
        assert!(plan_with_fallback(Output::Standard, Some(mode), &profile, &image, false, true).is_err());
        apply_stock_upscaler(mode, Some(&profile), &mut image).unwrap();
        assert_eq!(image.bytes[file], mode.ffx_mode());
        assert_eq!(&image.bytes[file + 1..file + 5], &mode.scale().to_le_bytes());
    }

    #[cfg(windows)]
    #[test]
    fn wide_budgets_are_applied_only_when_the_effective_scene_exceeds_stock() {
        use std::{fmt::Write, path::Path};
        use victory_hle::streamline::Mode;

        let exe = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let image = victory_loader::prepare(&exe).unwrap();
        let section = &image.info.sections[0];
        let file = section.file_offset as usize;
        let rva = section.rva;
        let mut profile = format!("format = 1\n[image]\nblake3 = \"{}\"\n", image.original_hash.to_hex());
        for (i, group) in ["native_output", "scene_scale", "upscaler_path", "wide_scene_pool"].iter().enumerate() {
            writeln!(
                profile,
                "[[patch]]\ngroup = \"{group}\"\noffset = {}\nstock = \"{:02x}\"\nreplace = \"{:02x}\"",
                rva + i as u32, image.bytes[file + i], !image.bytes[file + i],
            ).unwrap();
        }
        let stock_budget = victory_profile::Profile::parse(&profile, Path::new("."), image.original_hash.as_bytes()).unwrap();
        for (name, value) in [
            ("wide_scene_array_rva", image.info.size_of_image),
            ("wide_scene_array_bytes", 4096),
            ("wide_scene_commit_bytes", 1),
        ] {
            writeln!(profile, "[[place]]\nname = \"{name}\"\nvalue = {value}").unwrap();
        }
        let wide_budget = victory_profile::Profile::parse(&profile, Path::new("."), image.original_hash.as_bytes()).unwrap();

        for (output, mode, pool) in [
            (Output::Standard, None, false),
            (Output::Ultrawide, None, false),
            (Output::Ultrawide, Some(Mode::Dlaa), true),
            (Output::Superwide1080, None, true),
            (Output::Superwide1440, Some(Mode::Quality), false),
        ] {
            let profile = if pool { &wide_budget } else { &stock_budget };
            let plan = plan_output(output, mode, profile, &image, false, false).unwrap();
            let writes = |i: u32| plan.runs.iter().any(|(at, _)| *at == u64::from(rva + i));
            assert_eq!(plan.array, pool.then_some((image.info.size_of_image, 4096)), "{output:?}, {mode:?}");
            assert_eq!(writes(3), pool, "{output:?}, {mode:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn refused_upscaling_does_not_fall_back_to_a_scene_above_the_shadow_limit() {
        use std::path::Path;
        use victory_hle::streamline::Mode;

        let bytes = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let image = victory_loader::prepare(&bytes).unwrap();
        let base_rva = image.info.sections[0].rva;
        let base_file = image.info.sections[0].file_offset as usize;
        let mut profile = format!(
            "format = 1\n[image]\nblake3 = \"{}\"\n",
            image.original_hash.to_hex()
        );
        for (i, group) in [
            "native_output",
            "scene_scale",
            "wide_scene_pool",
        ]
        .iter()
        .enumerate()
        {
            profile.push_str(&format!(
                "[[patch]]\ngroup = \"{group}\"\noffset = {}\nstock = \"{:02x}\"\nreplace = \"..\"\n",
                base_rva + i as u32,
                image.bytes[base_file + i],
            ));
        }
        for (name, value) in [
            ("wide_scene_array_rva", image.info.size_of_image),
            ("wide_scene_array_bytes", 4096),
            ("wide_scene_commit_bytes", 1),
        ] {
            profile.push_str(&format!("[[place]]\nname = \"{name}\"\nvalue = {value}\n"));
        }
        let profile = victory_profile::Profile::parse(
            &profile,
            Path::new("."),
            image.original_hash.as_bytes(),
        )
        .unwrap();
        let rejected = plan_with_fallback(
            Output::Superwide1440,
            Some(Mode::Balanced),
            &profile,
            &image,
            false,
            true,
        );
        assert!(
            rejected
                .err()
                .unwrap()
                .to_string()
                .contains("5120x1440 scene exceeds the 4096-pixel directional-shadow limit")
        );
    }

    #[test]
    fn the_canvas_is_kept_by_smaller_16_by_9_outputs_only() {
        assert!(keeps_canvas(WIDTH, HEIGHT));
        assert!(keeps_canvas(1920, 1080));
        assert!(!keeps_canvas(CANVAS.0, CANVAS.1));
        assert!(!keeps_canvas(ULTRAWIDE_WIDTH, HEIGHT));
        assert!(!keeps_canvas(WIDE_1610.0, WIDE_1610.1));
        for preset in [Output::Superwide1080, Output::Superwide1440] {
            let (width, height) = preset.size();
            assert!(!keeps_canvas(width, height));
        }
    }

    #[test]
    fn the_canvas_reservation_holds_both_surfaces() {
        // The size PR #358 measured for a 2560x1440 output beside the 4K canvas.
        assert_eq!(canvas_scanout_bytes((WIDTH, HEIGHT)).unwrap(), 0x05e0_0000);
        let alone = u64::from(scanout_bytes((WIDTH, HEIGHT)).unwrap()) + u64::from(scanout_bytes(CANVAS).unwrap());
        assert!(u64::from(canvas_scanout_bytes((WIDTH, HEIGHT)).unwrap()) <= alone);
        assert_eq!(canvas_scanout_bytes((WIDTH, HEIGHT)).unwrap() % (2 << 20), 0);
    }

    #[cfg(windows)]
    #[test]
    fn a_native_plan_keeps_the_canvas_and_output_at_distinct_sizes() {
        use std::{fmt::Write, path::Path};

        let exe = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let mut image = victory_loader::prepare(&exe).unwrap();
        let section = &image.info.sections[0];
        let file = section.file_offset as usize;
        let rva = section.rva;
        let mut text = format!("format = 1\n[image]\nblake3 = \"{}\"\n", image.original_hash.to_hex());
        for (i, section) in [
            ("native_output", "{output_width:u32}"),
            ("native_output", "{output_height:u32}"),
            ("native_output", "{scanout_bytes:u32}"),
            ("scene_scale", "{scene_scale:f32}"),
            ("interface_canvas", "{output_width:u32}"),
            ("interface_canvas", "{output_height:u32}"),
        ].into_iter().enumerate() {
            let (group, value) = section;
            let at = i * 4;
            writeln!(
                text,
                "[[patch]]\ngroup = \"{group}\"\noffset = {}\nstock = \"{}\"\nreplace = \"{value}\"",
                rva as usize + at,
                victory_profile::hex_of(&image.bytes[file + at..file + at + 4]),
            ).unwrap();
        }
        let profile = victory_profile::Profile::parse(&text, Path::new("."), image.original_hash.as_bytes()).unwrap();
        let canvas = plan_with_fallback(Output::Standard, None, &profile, &image, false, true).unwrap();
        let plain = plan_with_fallback(Output::Standard, None, &profile, &image, false, false).unwrap();
        assert!(canvas.canvas);
        assert!(!plain.canvas);
        assert_eq!(canvas.scene, (WIDTH, HEIGHT));
        canvas.apply(&mut image).unwrap();
        let values = image.bytes[file..file + 24]
            .chunks_exact(4)
            .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
            .collect::<Vec<_>>();
        assert_eq!(values, [CANVAS.0, CANVAS.1, canvas_scanout_bytes((WIDTH, HEIGHT)).unwrap(), 1.0_f32.to_bits(), WIDTH, HEIGHT]);
    }

    /// With a title profile folder and the executable it is for, named by
    /// `VICTORY_PROFILE_TEST_DIR` and `VICTORY_PROFILE_TEST_EXE` (neither part
    /// of the repository): a 2560x1440 output plans with and without the
    /// interface canvas, and with the canvas `native_output` changes fewer
    /// bytes of the image than at the output's own size (its display mode is
    /// written with the mode the program already has).
    #[test]
    #[ignore = "needs a title profile and its executable"]
    fn a_profile_plans_the_canvas_on_its_image() {
        let (Some(dir), Some(exe)) = (std::env::var_os("VICTORY_PROFILE_TEST_DIR"), std::env::var_os("VICTORY_PROFILE_TEST_EXE")) else {
            eprintln!("skipped: VICTORY_PROFILE_TEST_DIR and VICTORY_PROFILE_TEST_EXE name no profile and executable");
            return;
        };
        use victory_loader::patch_groups::{plan_prepared, write_prepared};
        use victory_profile::Values;
        let dir = std::path::PathBuf::from(dir);
        let bytes = std::fs::read(&exe).unwrap();
        let text = std::fs::read_to_string(dir.join("profile.toml")).unwrap();
        let profile = victory_profile::Profile::parse(&text, &dir, blake3::hash(&bytes).as_bytes()).unwrap();
        assert!(profile.has_group("interface_canvas"), "the profile has no interface_canvas group");
        let image = victory_loader::prepare(&bytes).unwrap();
        // How many bytes of the image `runs` change.
        let changed = |runs: &[(u64, Vec<u8>)]| -> usize {
            let mut copy = victory_loader::prepare(&bytes).unwrap();
            write_prepared(runs, &mut copy);
            image.bytes.iter().zip(&copy.bytes).filter(|(a, b)| a != b).count()
        };
        let scale = Values::default().f32("scene_scale", 1.0);
        let plain = Values::default().u32("output_width", WIDTH).u32("output_height", HEIGHT).u32("scanout_bytes", scanout_bytes((WIDTH, HEIGHT)).unwrap());
        let mode = Values::default().u32("output_width", CANVAS.0).u32("output_height", CANVAS.1).u32("scanout_bytes", canvas_scanout_bytes((WIDTH, HEIGHT)).unwrap());
        let interface = Values::default().u32("output_width", WIDTH).u32("output_height", HEIGHT);
        let before = plan_prepared(&profile, &[("native_output", &plain), ("scene_scale", &scale)], &image).unwrap();
        let with = plan_prepared(&profile, &[("native_output", &mode), ("interface_canvas", &interface), ("scene_scale", &scale)], &image).unwrap();
        let output_plain = plan_prepared(&profile, &[("native_output", &plain)], &image).unwrap();
        let output_canvas = plan_prepared(&profile, &[("native_output", &mode)], &image).unwrap();
        let interface_only = plan_prepared(&profile, &[("interface_canvas", &interface)], &image).unwrap();
        eprintln!(
            "without the canvas {} runs, with it {}; native_output changes {} bytes at the output's size, {} at the canvas's; interface_canvas {} bytes",
            before.len(),
            with.len(),
            changed(&output_plain),
            changed(&output_canvas),
            changed(&interface_only)
        );
        assert!(changed(&output_canvas) < changed(&output_plain));
    }
}
