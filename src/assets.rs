use anyhow::Result;
use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[
            $((concat!("icons/", $name, ".svg"),
               include_bytes!(concat!("../assets/icons/", $name, ".svg")))),*
        ];
    };
}

icons!(
    "arrow-left", "arrow-right", "between-horizontal-start", "between-vertical-start", "book-open", "calendar-days", "check", "chevron-down",
    "chevron-right", "chevrons-down-up", "circle-check", "circle-question-mark", "clipboard",
    "code", "columns-2", "copy", "download",
    "ellipsis-vertical", "file", "file-plus", "files", "flame", "folder", "folder-input",
    "folder-open", "folder-plus", "image", "info", "lightbulb", "link", "list", "minus", "moon",
    "panel-left", "panel-right", "pen-line", "pencil", "plus", "quote", "scissors", "search", "settings", "square",
    "square-pen", "sun", "table", "terminal", "trash", "triangle-alert", "x",
);

/// The app's icon, 512 pixels wide.
pub const LOGO: &[u8] = include_bytes!("../assets/logo/rubsidian.png");

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == "logo.png" {
            return Ok(Some(Cow::Borrowed(LOGO)));
        }
        Ok(ICONS.iter().find(|(p, _)| *p == path).map(|(_, data)| Cow::Borrowed(*data)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS.iter().filter(|(p, _)| p.starts_with(path)).map(|(p, _)| (*p).into()).collect())
    }
}

pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/RubsidianSans-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/RubsidianSans-SemiBold.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/RubsidianSans-Bold.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/RubsidianSans-Italic.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/RubsidianSans-SemiBoldItalic.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/RubsidianSans-BoldItalic.ttf")),
    ]
}
