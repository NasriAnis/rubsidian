//! "Oxide": Rubsidian's own warm palette, in a dark and a light variant.
use gpui::{App, Global, Hsla, SharedString, rgb, rgba};

pub const UI_FONT: &str = "Rubsidian Sans";

#[derive(Clone)]
pub struct Theme {
    pub dark: bool,
    pub mono: SharedString,
    /// Editor surface.
    pub bg: Hsla,
    /// Sidebars and tab strip.
    pub panel: Hsla,
    /// Ribbon and title strip.
    pub chrome: Hsla,
    /// Menus, pickers, tooltips.
    pub raised: Hsla,
    pub border: Hsla,
    pub hover: Hsla,
    pub active: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub on_accent: Hsla,
    pub selection: Hsla,
    pub code_bg: Hsla,
    pub highlight: Hsla,
    pub danger: Hsla,
    pub green: Hsla,
    pub blue: Hsla,
    pub gold: Hsla,
    pub shadow: Hsla,
}

impl Global for Theme {}

impl Theme {
    pub fn get(cx: &App) -> &Theme {
        cx.global::<Theme>()
    }

    pub fn new(dark: bool, mono: SharedString) -> Self {
        let c = |v: u32| Hsla::from(rgb(v));
        let a = |v: u32| Hsla::from(rgba(v));
        if dark {
            Theme {
                dark,
                mono,
                bg: c(0x1d1a18),
                panel: c(0x252120),
                chrome: c(0x2c2725),
                raised: c(0x2f2a28),
                border: c(0x3a3330),
                hover: a(0xffe8dc12),
                active: a(0xffe8dc1e),
                text: c(0xe6ded8),
                muted: c(0xaca099),
                faint: c(0x766b65),
                accent: c(0xe0784a),
                accent_soft: a(0xe0784a2b),
                on_accent: c(0x1d1a18),
                selection: a(0xe0784a4d),
                code_bg: c(0x292422),
                highlight: a(0xe6b45046),
                danger: c(0xe5645c),
                green: c(0x93b56f),
                blue: c(0x78a9b8),
                gold: c(0xdcab59),
                shadow: a(0x00000080),
            }
        } else {
            Theme {
                dark,
                mono,
                bg: c(0xfffdfa),
                panel: c(0xf7f2ec),
                chrome: c(0xefe8e0),
                raised: c(0xfffdfa),
                border: c(0xe2d8ce),
                hover: a(0x5a2d140f),
                active: a(0x5a2d141c),
                text: c(0x2e2622),
                muted: c(0x6f625b),
                faint: c(0xa89a91),
                accent: c(0xb9502a),
                accent_soft: a(0xb9502a1f),
                on_accent: c(0xfffdfa),
                selection: a(0xe0784a45),
                code_bg: c(0xf6f0e9),
                highlight: a(0xf2c14e66),
                danger: c(0xc23b34),
                green: c(0x58793a),
                blue: c(0x2f7185),
                gold: c(0x9a6b14),
                shadow: a(0x3c1e0a30),
            }
        }
    }

    /// First installed monospace family from a list of common ones.
    pub fn pick_mono(cx: &App) -> SharedString {
        let installed = cx.text_system().all_font_names();
        [
            "JetBrains Mono",
            "JetBrainsMono Nerd Font",
            "Cascadia Code",
            "SF Mono",
            "Menlo",
            "Adwaita Mono",
            "DejaVu Sans Mono",
            "Noto Sans Mono",
            "Liberation Mono",
            "Consolas",
        ]
        .into_iter()
        .find(|name| installed.iter().any(|f| f == name))
        .unwrap_or("monospace")
        .into()
    }
}
