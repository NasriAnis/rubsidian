//! What the user can configure, and what is remembered between runs.
//!
//! To add a setting: give `Settings` a field and `OPTIONS` an entry. The settings window
//! draws itself from that list and stores every change right away.
use crate::vault;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

/// The view a note opens in.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum OpenIn {
    /// Like the note that was open before.
    Same,
    Editing,
    Reading,
}

/// Where new notes are saved.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum NotePlace {
    /// What the vault's Obsidian settings say.
    Vault,
    Top,
    /// The folder of the note that is open.
    BesideNote,
    /// `note_folder`.
    Folder,
}

/// Settings that each vault has for itself. They are stored with its `Session`.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct VaultSettings {
    pub note_place: NotePlace,
    pub note_folder: String,
}

impl Default for VaultSettings {
    fn default() -> Self {
        VaultSettings { note_place: NotePlace::Vault, note_folder: String::new() }
    }
}

/// What searching looks at.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
pub enum SearchIn {
    #[default]
    Both,
    Names,
    Text,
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

/// Where someone was in a text.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct TextPlace {
    pub reading: bool,
    pub selected: (usize, usize),
    /// A place in the text, and how far it is below the top of the page. Unset at the very top.
    pub top: Option<(usize, f32)>,
}

/// Where someone was in a PDF.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct PdfPlace {
    pub page: usize,
    /// How far into the page the view starts, and how far to the right, as fractions.
    pub down: f32,
    pub across: f32,
    pub zoom: f32,
}

impl Default for PdfPlace {
    fn default() -> Self {
        PdfPlace { page: 0, down: 0., across: 0., zoom: 1. }
    }
}

/// What is behind a drawing.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Backdrop {
    Blank,
    Dots,
    Lines,
}

/// Where someone was in a drawing: the middle of the view.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct DrawingPlace {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

impl Default for DrawingPlace {
    fn default() -> Self {
        DrawingPlace { x: 0., y: 0., zoom: 1. }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct OpenTab {
    pub path: PathBuf,
    pub right: bool,
    pub text: TextPlace,
    pub pdf: Option<PdfPlace>,
    pub drawing: Option<DrawingPlace>,
    pub back: Vec<PathBuf>,
    pub forward: Vec<PathBuf>,
}

/// What was open in a vault, to go on from there. Each vault has a file of its own, so that
/// windows with different vaults do not overwrite each other's.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Session {
    pub vault: PathBuf,
    /// When it was last used, in milliseconds since 1970.
    pub used: u64,
    pub tabs: Vec<OpenTab>,
    /// Indices in `tabs` of the tab in use and of the one in front on the other side.
    pub active: usize,
    pub beside: usize,
    /// How much of the width the left side of a split takes.
    pub split: f32,
    /// The open sidebars.
    pub left: Option<LeftPane>,
    pub right: Option<RightPane>,
    pub expanded: Vec<PathBuf>,
    pub settings: VaultSettings,
}

impl Default for Session {
    fn default() -> Self {
        Session {
            vault: PathBuf::new(),
            used: 0,
            tabs: vec![],
            active: 0,
            beside: 0,
            split: 0.5,
            left: Some(LeftPane::Files),
            right: Some(RightPane::Backlinks),
            expanded: vec![],
            settings: VaultSettings::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum LeftPane {
    Files,
    Search,
    Tags,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum RightPane {
    Backlinks,
    Outline,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// The vault that was open last.
    pub vault: Option<PathBuf>,
    /// Widths of the sidebars.
    pub left: f32,
    pub right: f32,
    /// How much of the height the notes of the chosen tags take.
    pub tag_notes: f32,
    /// For the search of all notes, and that of the notes with a tag.
    pub search_in: [SearchIn; 2],
    /// Width and height of the window, and whether it filled the screen.
    pub window: Option<(f32, f32, bool)>,

    // The open tabs were here up to version 0.1.1.
    #[serde(skip_serializing)]
    pub tabs: Vec<PathBuf>,
    #[serde(skip_serializing)]
    pub active: usize,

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
    /// Whether new things in drawings look drawn by hand.
    pub sketchy: bool,
    pub backdrop: Backdrop,
    /// Whether things in drawings keep to a grid.
    pub grid: bool,
    /// Whether to look for new versions.
    pub updates: bool,
    pub vim: bool,
    /// Two letters that leave insert mode, or nothing.
    pub vim_escape: String,
    pub vim_clipboard: bool,
    /// Shortcuts and Vim keys that are not the usual ones, by the names in `keys.rs`.
    pub keys: BTreeMap<String, Vec<String>>,
    pub vim_keys: BTreeMap<String, Vec<String>>,

    /// When that was last done, in milliseconds since 1970.
    pub update_checked: u64,
    /// The version that was turned down, and until when not to ask about it again.
    pub update_later: Option<(String, u64)>,

    /// Those of the open vault.
    #[serde(skip)]
    pub here: VaultSettings,
    #[serde(skip)]
    pub file: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            vault: None,
            left: 270.,
            right: 270.,
            tag_notes: 0.45,
            search_in: Default::default(),
            window: None,
            tabs: vec![],
            active: 0,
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
            sketchy: true,
            backdrop: Backdrop::Dots,
            grid: false,
            updates: true,
            vim: false,
            vim_escape: String::new(),
            vim_clipboard: true,
            keys: BTreeMap::new(),
            vim_keys: BTreeMap::new(),
            update_checked: 0,
            update_later: None,
            here: VaultSettings::default(),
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

    fn session_file(&self, vault: &Path) -> Option<PathBuf> {
        // FNV-1a: has to stay the same from version to version.
        let hash = vault.as_os_str().as_encoded_bytes().iter().fold(0xcbf29ce484222325u64, |hash, byte| {
            (hash ^ *byte as u64).wrapping_mul(0x100000001b3)
        });
        Some(self.file.as_ref()?.parent()?.join("vaults").join(format!("{hash:016x}.json")))
    }

    /// What was open in `vault`, if it was open before.
    pub fn session(&self, vault: &Path) -> Option<Session> {
        let read = self.session_file(vault).and_then(|file| read_session(&file)).filter(|s| s.vault == vault);
        read.or_else(|| {
            let old = self.vault.as_deref() == Some(vault) && !self.tabs.is_empty();
            let tabs = self.tabs.iter().map(|path| OpenTab { path: path.clone(), ..Default::default() });
            old.then(|| Session { vault: vault.into(), tabs: tabs.collect(), active: self.active, ..Default::default() })
        })
    }

    pub fn save_session(&self, session: &Session) {
        let Some(file) = self.session_file(&session.vault) else { return };
        if let (Some(dir), Ok(text)) = (file.parent(), serde_json::to_string_pretty(session)) {
            std::fs::create_dir_all(dir).ok();
            vault::write_atomic(&file, &text).ok();
        }
    }

    /// The vaults that were open before and are still there, the last one first.
    pub fn recent_vaults(&self) -> Vec<PathBuf> {
        let Some(dir) = self.session_file(Path::new("")).and_then(|file| Some(file.parent()?.to_path_buf())) else {
            return vec![];
        };
        let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
        let mut sessions: Vec<_> = files.filter_map(|file| read_session(&file.path())).collect();
        sessions.sort_by(|a, b| b.used.cmp(&a.used).then_with(|| a.vault.cmp(&b.vault)));
        sessions.into_iter().map(|session| session.vault).filter(|vault| vault.is_dir()).collect()
    }
}

fn read_session(file: &Path) -> Option<Session> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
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
const BACKDROPS: [Backdrop; 3] = [Backdrop::Blank, Backdrop::Dots, Backdrop::Lines];
const PLACES: [ImagePlace; 4] =
    [ImagePlace::Vault, ImagePlace::Folder, ImagePlace::BesideNote, ImagePlace::UnderNote];
const NOTE_PLACES: [NotePlace; 4] = [NotePlace::Vault, NotePlace::Top, NotePlace::BesideNote, NotePlace::Folder];
const NAMES: [ImageName; 2] = [ImageName::Date, ImageName::NoteAndDate];
const FORMATS: [ImageFormat; 3] = [ImageFormat::AsCopied, ImageFormat::WebP, ImageFormat::Jpeg];
const ESCAPES: [&str; 4] = ["", "jk", "jj", "kj"];
const LINKS: [Option<bool>; 3] = [None, Some(false), Some(true)];

/// The sections that also list keys, see `keys.rs`.
pub const SHORTCUTS: &str = "Shortcuts";
pub const VIM: &str = "Vim keys";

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
        title: "Go on where you left off",
        help: "Opens a vault with the tabs and places from last time.",
        control: Control::Switch(|s| s.reopen, |s, v| s.reopen = v),
        shown: ALWAYS,
    },
    Setting {
        section: "General",
        title: "Look for new versions",
        help: "Asks GitHub once a day. Nothing is installed unless you say so.",
        control: Control::Switch(|s| s.updates, |s, v| s.updates = v),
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
        title: "Save new notes in",
        help: "Only for this vault.",
        control: Control::Choice(
            &["The vault's Obsidian setting", "Top of the vault", "The open note's folder", "One folder in the vault"],
            |s| index(&NOTE_PLACES, s.here.note_place),
            |s, v| s.here.note_place = NOTE_PLACES[v],
        ),
        shown: |s| s.vault.is_some(),
    },
    Setting {
        section: "Notes",
        title: "Folder for new notes",
        help: "Only for this vault. Created when needed.",
        control: Control::Folder("Top of the vault", |s| s.here.note_folder.clone(), |s, v| s.here.note_folder = v),
        shown: |s| s.vault.is_some() && s.here.note_place == NotePlace::Folder,
    },
    Setting {
        section: "Notes",
        title: "Folder for daily notes",
        help: "Where today's note is created.",
        control: Control::Folder("Top of the vault", |s| s.daily_folder.clone(), |s, v| s.daily_folder = v),
        shown: ALWAYS,
    },
    Setting {
        section: "Drawings",
        title: "Hand-drawn look",
        help: "For what you draw next. Off, lines are straight and even.",
        control: Control::Switch(|s| s.sketchy, |s, v| s.sketchy = v),
        shown: ALWAYS,
    },
    Setting {
        section: "Drawings",
        title: "Page",
        help: "",
        control: Control::Choice(
            &["Blank", "Dots", "Lines"],
            |s| index(&BACKDROPS, s.backdrop),
            |s, v| s.backdrop = BACKDROPS[v],
        ),
        shown: ALWAYS,
    },
    Setting {
        section: "Drawings",
        title: "Keep to a grid",
        help: "Shapes move and grow in even steps.",
        control: Control::Switch(|s| s.grid, |s, v| s.grid = v),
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
    Setting {
        section: VIM,
        title: "Use Vim keys",
        help: "In notes, and to get around the whole window.",
        control: Control::Switch(|s| s.vim, |s, v| s.vim = v),
        shown: ALWAYS,
    },
    Setting {
        section: VIM,
        title: "Leave insert mode with",
        help: "Two letters typed quickly do the same as Escape.",
        control: Control::Choice(
            &["Escape", "Escape or jk", "Escape or jj", "Escape or kj"],
            |s| index(&ESCAPES, s.vim_escape.as_str()),
            |s, v| s.vim_escape = ESCAPES[v].into(),
        ),
        shown: |s| s.vim,
    },
    Setting {
        section: VIM,
        title: "Share the clipboard",
        help: "Yanked and deleted text can be pasted in other programs, and the other way around.",
        control: Control::Switch(|s| s.vim_clipboard, |s, v| s.vim_clipboard = v),
        shown: |s| s.vim,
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
    fn sessions_are_kept_for_each_vault() {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings { file: Some(dir.path().join("state.json")), ..Default::default() };
        let vaults = ["a", "b", "gone"].map(|name| dir.path().join(name));
        vaults[..2].iter().for_each(|vault| std::fs::create_dir(vault).unwrap());
        for (i, vault) in vaults.iter().enumerate() {
            let pdf = Some(PdfPlace { page: i, down: 0.3, across: 0.1, zoom: 1.7 });
            let tabs = vec![OpenTab { path: "x.pdf".into(), pdf, ..Default::default() }];
            let session = Session { vault: vault.clone(), used: i as u64, tabs, ..Default::default() };
            settings.save_session(&session);
            assert_eq!(settings.session(vault), Some(session));
        }
        assert_eq!(settings.recent_vaults(), [vaults[1].clone(), vaults[0].clone()]);
        // A damaged file is as good as none.
        std::fs::write(settings.session_file(&vaults[1]).unwrap(), "{").unwrap();
        assert_eq!(settings.session(&vaults[1]), None);
        assert_eq!(settings.recent_vaults(), [vaults[0].clone()]);
    }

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
        assert!(old.session(Path::new("/x")).is_none());
        // Tabs stored by version 0.1.1.
        let old: Settings = serde_json::from_str(r#"{"vault":"/x","tabs":["a.md","b.md"],"active":1}"#).unwrap();
        let session = old.session(Path::new("/x")).unwrap();
        assert_eq!((session.tabs[1].path.as_path(), session.active), (Path::new("b.md"), 1));
        assert!(old.session(Path::new("/y")).is_none());
        assert!(valid_folder("") && valid_folder("a/b c") && !valid_folder("../x") && !valid_folder("a/"));
    }
}
