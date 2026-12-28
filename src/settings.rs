//! What the user can configure, and what is remembered between runs.
//!
//! To add a setting: give `Settings` a field and `OPTIONS` an entry. The settings window
//! draws itself from that list and stores every change right away.
use crate::vault;
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use std::path::PathBuf;

/// The view a note opens in.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum OpenIn {
    /// Like the note that was open before.
    Same,
    Editing,
    Reading,
}

/// Where pasted images are saved.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum ImagePlace {
    /// What the vault's Obsidian settings say.
    Vault,
    /// `image_folder`, from the top of the vault.
    Folder,
    /// The folder of the note.
    BesideNote,
    /// `image_folder` within the folder of the note.
    UnderNote,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum ImageName {
    Date,
    NoteAndDate,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum ImageFormat {
    AsCopied,
    WebP,
    Jpeg,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    // What was open.
    pub vault: Option<PathBuf>,
    pub tabs: Vec<PathBuf>,
    /// Tabs on the right side of a split.
    pub right_tabs: Vec<PathBuf>,
    /// The tab in use and the one in front on the other side, counting `tabs` and then `right_tabs`.
    pub active: usize,
    pub beside: usize,
    /// How much of the width the left side of a split takes.
    pub split: f32,
    pub left: f32,
    pub right: f32,

    // What the settings window offers.
    pub light: bool,
    pub reopen: bool,
    pub open_in: OpenIn,
    pub text_size: usize,
    pub narrow: bool,
    pub image_place: ImagePlace,
    pub image_folder: String,
    pub image_name: ImageName,
    pub image_format: ImageFormat,
    /// Unset, the vault decides.
    pub image_wikilinks: Option<bool>,
    pub daily_folder: String,

    #[serde(skip)]
    pub file: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            vault: None,
            tabs: vec![],
            right_tabs: vec![],
            active: 0,
            beside: 0,
            split: 0.5,
            left: 270.,
            right: 270.,
            light: false,
            reopen: true,
            open_in: OpenIn::Same,
            text_size: 16,
            narrow: true,
            image_place: ImagePlace::Vault,
            image_folder: "Attachments".into(),
            image_name: ImageName::Date,
            image_format: ImageFormat::AsCopied,
            image_wikilinks: None,
            daily_folder: String::new(),
            file: None,
        }
    }
}

impl Settings {
    pub fn load(file: PathBuf) -> Self {
        let read = std::fs::read_to_string(&file).ok().and_then(|text| serde_json::from_str(&text).ok());
        Settings { file: Some(file), ..read.unwrap_or_default() }
    }

    pub fn save(&self) {
        let Some(file) = &self.file else { return };
        if let (Some(dir), Ok(text)) = (file.parent(), serde_json::to_string_pretty(self)) {
            std::fs::create_dir_all(dir).ok();
            vault::write_atomic(file, &text).ok();
        }
    }
}

type Get<T> = fn(&Settings) -> T;
type Set<T> = fn(&mut Settings, T);

pub enum Control {
    Switch(Get<bool>, Set<bool>),
    /// Labels, and which of them is chosen.
    Choice(&'static [&'static str], Get<usize>, Set<usize>),
    Number(RangeInclusive<usize>, Get<usize>, Set<usize>),
    /// A folder in the vault, with what an empty field means.
    Folder(&'static str, Get<String>, Set<String>),
}

pub struct Setting {
    pub section: &'static str,
    pub title: &'static str,
    pub help: &'static str,
    pub control: Control,
    /// Whether it matters, given the others.
    pub shown: Get<bool>,
}

const ALWAYS: Get<bool> = |_| true;

/// The index of `value`, for choices whose labels are in the same order.
fn index<T: PartialEq>(all: &[T], value: T) -> usize {
    all.iter().position(|v| *v == value).unwrap_or(0)
}

const OPEN_IN: [OpenIn; 3] = [OpenIn::Same, OpenIn::Editing, OpenIn::Reading];
const PLACES: [ImagePlace; 4] =
    [ImagePlace::Vault, ImagePlace::Folder, ImagePlace::BesideNote, ImagePlace::UnderNote];
const NAMES: [ImageName; 2] = [ImageName::Date, ImageName::NoteAndDate];
const FORMATS: [ImageFormat; 3] = [ImageFormat::AsCopied, ImageFormat::WebP, ImageFormat::Jpeg];
const LINKS: [Option<bool>; 3] = [None, Some(false), Some(true)];

/// Everything in the settings window, in order. Sections group what follows each other.
pub const OPTIONS: &[Setting] = &[
    Setting {
        section: "General",
        title: "Theme",
        help: "",
        control: Control::Choice(&["Dark", "Light"], |s| s.light as usize, |s, v| s.light = v == 1),
        shown: ALWAYS,
    },
    Setting {
        section: "General",
        title: "Open notes in",
        help: "New notes always open for editing.",
        control: Control::Choice(
            &["Same view as the last note", "Editing view", "Reading view"],
            |s| index(&OPEN_IN, s.open_in),
            |s, v| s.open_in = OPEN_IN[v],
        ),
        shown: ALWAYS,
    },
    Setting {
        section: "General",
        title: "Reopen tabs on start",
        help: "Continue with the notes that were open last time.",
        control: Control::Switch(|s| s.reopen, |s, v| s.reopen = v),
        shown: ALWAYS,
    },
    Setting {
        section: "Notes",
        title: "Text size",
        help: "",
        control: Control::Number(12..=24, |s| s.text_size, |s, v| s.text_size = v),
        shown: ALWAYS,
    },
    Setting {
        section: "Notes",
        title: "Limit line length",
        help: "Keeps lines easy to read in a wide window. Off, text uses the whole width.",
        control: Control::Switch(|s| s.narrow, |s, v| s.narrow = v),
        shown: ALWAYS,
    },
    Setting {
        section: "Notes",
        title: "Folder for daily notes",
        help: "Where today's note is created.",
        control: Control::Folder("Top of the vault", |s| s.daily_folder.clone(), |s, v| s.daily_folder = v),
        shown: ALWAYS,
    },
    Setting {
        section: "Images",
        title: "Save pasted images in",
        help: "",
        control: Control::Choice(
            &["The vault's Obsidian setting", "One folder in the vault", "The note's folder", "A folder next to the note"],
            |s| index(&PLACES, s.image_place),
            |s, v| s.image_place = PLACES[v],
        ),
        shown: ALWAYS,
    },
    Setting {
        section: "Images",
        title: "Folder for images",
        help: "Created when needed.",
        control: Control::Folder("Top of the vault", |s| s.image_folder.clone(), |s, v| s.image_folder = v),
        shown: |s| s.image_place == ImagePlace::Folder,
    },
    Setting {
        section: "Images",
        title: "Folder next to the note",
        help: "Created when needed.",
        control: Control::Folder("The note's folder", |s| s.image_folder.clone(), |s, v| s.image_folder = v),
        shown: |s| s.image_place == ImagePlace::UnderNote,
    },
    Setting {
        section: "Images",
        title: "Name pasted images",
        help: "Image files you copy keep their own name.",
        control: Control::Choice(
            &["Pasted image + date", "Note name + date"],
            |s| index(&NAMES, s.image_name),
            |s, v| s.image_name = NAMES[v],
        ),
        shown: ALWAYS,
    },
    Setting {
        section: "Images",
        title: "Save pasted images as",
        help: "WebP keeps every detail; JPEG suits photos. Image files you copy stay as they are.",
        control: Control::Choice(
            &["The format they were copied in", "WebP", "JPEG"],
            |s| index(&FORMATS, s.image_format),
            |s, v| s.image_format = FORMATS[v],
        ),
        shown: ALWAYS,
    },
    Setting {
        section: "Images",
        title: "Link pasted images as",
        help: "Links already in your notes stay as they are.",
        control: Control::Choice(
            &["The vault's Obsidian setting", "Markdown: ![name](path.png)", "Wikilink: ![[name.png]]"],
            |s| index(&LINKS, s.image_wikilinks),
            |s, v| s.image_wikilinks = LINKS[v],
        ),
        shown: ALWAYS,
    },
];

/// Whether `text` can be a folder within the vault; empty means its top.
pub fn valid_folder(text: &str) -> bool {
    text.is_empty() || text.split('/').all(vault::valid_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_option_stores_what_it_shows() {
        let mut s = Settings::default();
        for option in OPTIONS {
            match &option.control {
                Control::Switch(get, set) => {
                    for value in [true, false] {
                        set(&mut s, value);
                        assert_eq!(get(&s), value, "{}", option.title);
                    }
                }
                Control::Choice(labels, get, set) => {
                    for value in 0..labels.len() {
                        set(&mut s, value);
                        assert_eq!(get(&s), value, "{}", option.title);
                    }
                }
                Control::Number(range, get, set) => {
                    set(&mut s, *range.end());
                    assert_eq!(get(&s), *range.end(), "{}", option.title);
                }
                Control::Folder(_, get, set) => {
                    set(&mut s, "a/b".into());
                    assert_eq!(get(&s), "a/b", "{}", option.title);
                }
            }
        }
        // Survives the trip to disk; settings files from before still load.
        let read: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!((read.text_size, read.image_place, read.image_wikilinks), (24, ImagePlace::UnderNote, Some(true)));
        let old: Settings = serde_json::from_str(r#"{"vault":"/x","light":true,"image_wikilinks":null}"#).unwrap();
        assert!(old.light && old.reopen && old.text_size == 16);
        assert!(valid_folder("") && valid_folder("a/b c") && !valid_folder("../x") && !valid_folder("a/"));
    }
}
