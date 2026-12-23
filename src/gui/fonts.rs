use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{Context, FontData, FontDefinitions, FontFamily};
use tracing::{info, warn};

const CJK_FONT: &str = "system-cjk";

/// Candidate system fonts containing Chinese glyphs, with their index in the font collection.
fn cjk_font_candidates() -> Vec<(PathBuf, u32)> {
    if cfg!(target_os = "windows") {
        let fonts_dir = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:\\Windows"))
            .join("Fonts");
        // Microsoft YaHei ships with every language edition of Windows, the others are part of the
        // optional Chinese supplemental fonts.
        ["msyh.ttc", "Deng.ttf", "simhei.ttf"]
            .into_iter()
            .map(|name| (fonts_dir.join(name), 0))
            .collect()
    } else {
        // Simplified Chinese is the third font in the Noto CJK collections.
        [
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/google-noto-sans-cjk-vf-fonts/NotoSansCJK-VF.ttc",
        ]
        .into_iter()
        .map(|path| (PathBuf::from(path), 2))
        .collect()
    }
}

/// egui's built-in fonts have no CJK glyphs, so add a system font as fallback for them.
pub fn install_cjk_fallback(ctx: &Context) {
    let Some((path, index, data)) = cjk_font_candidates()
        .into_iter()
        .find_map(|(path, index)| std::fs::read(&path).ok().map(|data| (path, index, data)))
    else {
        warn!("no system font with Chinese glyphs found, Chinese text will not be displayed");
        return;
    };
    info!("using {} as fallback font", path.display());

    let mut font = FontData::from_owned(data);
    font.index = index;

    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(CJK_FONT.to_owned(), Arc::new(font));
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push(CJK_FONT.to_owned());
    }
    ctx.set_fonts(fonts);
}
