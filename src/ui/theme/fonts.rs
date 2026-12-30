use eframe::egui::{Context, FontData, FontDefinitions, FontFamily};
use std::path::Path;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "windows")]
use windows as platform;

mod native;

pub fn install(ctx: &Context) -> Result<(), String> {
    install_for_language(ctx, crate::i18n::language().key())
}

fn install_for_language(ctx: &Context, language: &str) -> Result<(), String> {
    let mut fonts = FontDefinitions::default();
    let result = load(&mut fonts, language);
    let settings = settings_fonts(language, &fonts.families[&FontFamily::Proportional]);
    fonts
        .families
        .insert(FontFamily::Name("Settings".into()), settings);

    let mut heading = fonts.families[&FontFamily::Proportional].clone();
    if fonts.font_data.contains_key("PrimaryBold") {
        heading.insert(0, "PrimaryBold".into());
    }
    fonts
        .families
        .insert(FontFamily::Name("Transport".into()), heading.clone());
    fonts
        .families
        .insert(FontFamily::Name("SectionTitle".into()), heading);
    ctx.set_fonts(fonts);
    result
}

fn settings_fonts(language: &str, proportional: &[String]) -> Vec<String> {
    // NativeNoto is Noto Sans CJK JP. For Simplified Chinese keep the same
    // regional glyphs as the rest of the UI, with JP only as a fallback.
    let simplified = matches!(language, "zh" | "zh-cn" | "zh-sg" | "zh-hans")
        || language.starts_with("zh-hans-");
    let mut names = proportional.to_vec();
    if !simplified && let Some(index) = names.iter().position(|name| name == "NativeNoto") {
        names[..=index].rotate_right(1);
    }
    names
}

fn load(fonts: &mut FontDefinitions, language: &str) -> Result<(), String> {
    let installed = native::load(fonts);
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    let system = platform::load(fonts, language);
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    let system: Result<Vec<String>, String> = Ok(Vec::new());
    let mut chain = system.as_ref().ok().cloned().unwrap_or_default();
    chain.extend(installed);
    // Keep egui's actual configured families; bundled fonts can differ by build.
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .splice(0..0, chain.clone());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .extend(chain);
    #[cfg(windows)]
    for fallback in windows::script_fallbacks(fonts) {
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .push(fallback.clone());
        }
    }
    system.map(|_| ())
}

pub(super) fn read_font(path: &Path, index: u32) -> Result<FontData, String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("Cannot load UI font {}: {error}", path.display()))?;
    Ok(FontData {
        index,
        ..FontData::from_owned(bytes)
    })
}
