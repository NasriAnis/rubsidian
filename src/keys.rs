//! All commands and Vim keys, and which keys they have: the usual ones below, or those chosen
//! in the settings. The palette and the settings window are made from these lists.
//!
//! A shortcut is written as `ctrl-shift-f`, where `secondary` in the lists is Ctrl, or Cmd on
//! macOS. Vim keys are one or more keys after each other with spaces between: `g g`, `ctrl-w h`.
use crate::editor::{Op, TableOp, fixed_keys};
use crate::insert::Insert;
use crate::settings::Settings;
use crate::vim::{Act, FileAct, Motion, Operator, Place, Scroll};
use crate::workspace::Cmd;
use gpui::Keystroke;

pub struct Command {
    /// For the settings file; must never change.
    pub id: &'static str,
    pub title: &'static str,
    /// The usual shortcut, if any.
    pub key: &'static str,
    /// The usual Vim keys.
    pub vim: &'static [&'static str],
    pub cmd: Cmd,
}

const fn command(id: &'static str, title: &'static str, key: &'static str, vim: &'static [&'static str], cmd: Cmd) -> Command {
    Command { id, title, key, vim, cmd }
}

/// What the command palette offers, in order.
pub const COMMANDS: &[Command] = &[
    command("new-note", "Create a note", "secondary-n", &["space n"], Cmd::NewNote),
    command("new-drawing", "Create a drawing", "", &[], Cmd::NewDrawingHere),
    command("open-note", "Open a note", "secondary-o", &["space f"], Cmd::QuickOpen),
    command("tag-note", "Tag this note", "secondary-shift-t", &["space T"], Cmd::TagCurrent),
    command("daily-note", "Open today's daily note", "", &["space d"], Cmd::DailyNote),
    command("search", "Search all notes", "secondary-shift-f", &["space /"], Cmd::SearchVault),
    command("find-in-note", "Find in this note", "secondary-f", &["space s"], Cmd::Find),
    command("replace-in-note", "Find and replace in this note", "secondary-h", &["space S"], Cmd::Replace),
    command("commands", "Run a command", "secondary-p", &["space p"], Cmd::Palette),
    command("reading", "Switch between editing and reading", "secondary-e", &["space r"], Cmd::ToggleReading),
    command("bold", "Bold", "secondary-b", &[], Cmd::Editor(Op::Bold)),
    command("italic", "Italic", "secondary-i", &[], Cmd::Editor(Op::Italic)),
    command("code", "Code", "", &[], Cmd::Editor(Op::Code)),
    command("strike", "Strikethrough", "", &[], Cmd::Editor(Op::Insert(Insert::Wrap("~~")))),
    command("highlight", "Highlight", "", &[], Cmd::Editor(Op::Insert(Insert::Wrap("==")))),
    command("task", "Tick or untick a task", "secondary-l", &["space x"], Cmd::Editor(Op::ToggleTask)),
    command("insert-heading-1", "Insert heading 1", "", &[], Cmd::Editor(Op::Insert(Insert::Heading(1)))),
    command("insert-heading-2", "Insert heading 2", "", &[], Cmd::Editor(Op::Insert(Insert::Heading(2)))),
    command("insert-heading-3", "Insert heading 3", "", &[], Cmd::Editor(Op::Insert(Insert::Heading(3)))),
    command("insert-heading-4", "Insert heading 4", "", &[], Cmd::Editor(Op::Insert(Insert::Heading(4)))),
    command("insert-heading-5", "Insert heading 5", "", &[], Cmd::Editor(Op::Insert(Insert::Heading(5)))),
    command("insert-heading-6", "Insert heading 6", "", &[], Cmd::Editor(Op::Insert(Insert::Heading(6)))),
    command("insert-bullets", "Insert a bullet list", "", &[], Cmd::Editor(Op::Insert(Insert::Bullets))),
    command("insert-numbers", "Insert a numbered list", "", &[], Cmd::Editor(Op::Insert(Insert::Numbers))),
    command("insert-tasks", "Insert a task list", "", &[], Cmd::Editor(Op::Insert(Insert::Tasks))),
    command("insert-quote", "Insert a quote", "", &[], Cmd::Editor(Op::Insert(Insert::Quote))),
    command("insert-code-block", "Insert a code block", "", &[], Cmd::Editor(Op::Insert(Insert::CodeBlock))),
    command("insert-formula", "Insert a formula in the text", "", &[], Cmd::Editor(Op::Insert(Insert::Wrap("$")))),
    command("insert-formula-block", "Insert a formula on its own line", "", &[], Cmd::Editor(Op::Insert(Insert::MathBlock))),
    command("insert-link", "Insert a link to a note", "", &[], Cmd::Editor(Op::Insert(Insert::Link))),
    command("insert-web-link", "Insert a link to a website", "", &[], Cmd::Editor(Op::Insert(Insert::WebLink))),
    command("insert-picture", "Insert a picture or drawing", "", &[], Cmd::Editor(Op::Insert(Insert::Picture))),
    command("insert-tag", "Insert a tag", "", &[], Cmd::Editor(Op::Insert(Insert::Tag))),
    command("insert-divider", "Insert a dividing line", "", &[], Cmd::Editor(Op::Insert(Insert::Divider))),
    command("insert-properties", "Insert properties", "", &[], Cmd::Editor(Op::Insert(Insert::Properties))),
    command("insert-callout-note", "Insert a callout: note", "", &[], Cmd::Editor(Op::Insert(Insert::Callout("note")))),
    command("insert-callout-tip", "Insert a callout: tip", "", &[], Cmd::Editor(Op::Insert(Insert::Callout("tip")))),
    command("insert-callout-success", "Insert a callout: success", "", &[], Cmd::Editor(Op::Insert(Insert::Callout("success")))),
    command("insert-callout-question", "Insert a callout: question", "", &[], Cmd::Editor(Op::Insert(Insert::Callout("question")))),
    command("insert-callout-warning", "Insert a callout: warning", "", &[], Cmd::Editor(Op::Insert(Insert::Callout("warning")))),
    command("insert-callout-danger", "Insert a callout: danger", "", &[], Cmd::Editor(Op::Insert(Insert::Callout("danger")))),
    command("insert-callout-example", "Insert a callout: example", "", &[], Cmd::Editor(Op::Insert(Insert::Callout("example")))),
    command("insert-callout-quote", "Insert a callout: quote", "", &[], Cmd::Editor(Op::Insert(Insert::Callout("quote")))),
    command("insert-table", "Insert a table", "", &[], Cmd::Editor(Op::InsertTable)),
    command("row-above", "Table: add a row above", "", &[], Cmd::Editor(Op::Table(TableOp::RowAbove))),
    command("row-below", "Table: add a row below", "", &[], Cmd::Editor(Op::Table(TableOp::RowBelow))),
    command("column-left", "Table: add a column on the left", "", &[], Cmd::Editor(Op::Table(TableOp::ColumnLeft))),
    command("column-right", "Table: add a column on the right", "", &[], Cmd::Editor(Op::Table(TableOp::ColumnRight))),
    command("delete-row", "Table: delete the row", "", &[], Cmd::Editor(Op::Table(TableOp::DeleteRow))),
    command("delete-column", "Table: delete the column", "", &[], Cmd::Editor(Op::Table(TableOp::DeleteColumn))),
    command("back", "Go back", "alt-left", &["ctrl-o"], Cmd::Back),
    command("forward", "Go forward", "alt-right", &["ctrl-i", "tab"], Cmd::Forward),
    command("new-tab", "Open a new tab", "secondary-t", &["space t"], Cmd::NewTab),
    command("close-tab", "Close this tab", "secondary-w", &["ctrl-w c", "ctrl-w q"], Cmd::CloseTab),
    command("next-tab", "Go to the next tab", "ctrl-tab", &["g t"], Cmd::NextTab),
    command("previous-tab", "Go to the previous tab", "ctrl-shift-tab", &["g T"], Cmd::PreviousTab),
    command("split", "Open this to the side", "secondary-\\", &["ctrl-w v"], Cmd::Split),
    command("other-side", "Go to the other side", "f6", &["ctrl-w w"], Cmd::OtherSide),
    command("go-left", "Go to what is on the left", "", &["ctrl-w h"], Cmd::GoLeft),
    command("go-right", "Go to what is on the right", "", &["ctrl-w l"], Cmd::GoRight),
    command("files", "Go to the file list", "secondary-shift-e", &["space e"], Cmd::GoToFiles),
    command("tags", "Go to the tags", "", &["space #"], Cmd::GoToTags),
    command("backlinks", "Go to the links to this note", "", &["space b"], Cmd::GoToBacklinks),
    command("outline", "Go to the outline", "", &["space l"], Cmd::GoToOutline),
    command("left-sidebar", "Show or hide the left sidebar", "", &[], Cmd::ToggleLeft),
    command("right-sidebar", "Show or hide the right sidebar", "", &[], Cmd::ToggleRight),
    command("collapse", "Collapse all folders", "", &[], Cmd::CollapseAll),
    command("rename", "Rename this note", "f2", &["space R"], Cmd::RenameCurrent),
    command("delete", "Delete this note", "", &[], Cmd::DeleteCurrent),
    command("copy-link", "Copy a link to this note", "", &["space y"], Cmd::CopyLinkCurrent),
    command("save", "Save now", "secondary-s", &["space w"], Cmd::Save),
    command("theme", "Switch between light and dark", "", &[], Cmd::ToggleTheme),
    command("image-links", "Switch image links between wikilinks and Markdown", "", &[], Cmd::ToggleImageLinks),
    command("vim", "Switch Vim keys on or off", "", &[], Cmd::ToggleVim),
    command("switch-vault", "Switch to another vault", "secondary-shift-o", &["space v"], Cmd::SwitchVault),
    command("open-vault", "Open a folder as a vault", "", &[], Cmd::OpenVault),
    command("settings", "Open settings", "secondary-,", &["space ,"], Cmd::Settings),
    command("updates", "Check for a new version", "", &[], Cmd::CheckForUpdates),
];

pub struct VimKey {
    pub id: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    pub keys: &'static [&'static str],
    pub act: Act,
}

const fn key(group: &'static str, id: &'static str, title: &'static str, keys: &'static [&'static str], act: Act) -> VimKey {
    VimKey { id, group, title, keys, act }
}

const MOVE: &str = "Move";
const FIND: &str = "Find";
const SCROLL: &str = "Scroll";
const INSERT: &str = "Insert";
const CHANGE: &str = "Change";
const SELECT: &str = "Select and copy";
/// Keys that only do this in the file list, where they come first.
const FILES: &str = "In the file list";
const WINDOW: &str = "Everywhere";

pub const VIM_KEYS: &[VimKey] = &[
    key(MOVE, "left", "Left", &["h", "left", "backspace"], Act::Motion(Motion::Left)),
    key(MOVE, "down", "Down", &["j", "down"], Act::Motion(Motion::Down)),
    key(MOVE, "up", "Up", &["k", "up"], Act::Motion(Motion::Up)),
    key(MOVE, "right", "Right", &["l", "right"], Act::Motion(Motion::Right)),
    key(MOVE, "word", "Next word", &["w"], Act::Motion(Motion::Word(false))),
    key(MOVE, "big-word", "Next word, by spaces only", &["W"], Act::Motion(Motion::Word(true))),
    key(MOVE, "word-end", "End of the word", &["e"], Act::Motion(Motion::WordEnd(false))),
    key(MOVE, "big-word-end", "End of the word, by spaces only", &["E"], Act::Motion(Motion::WordEnd(true))),
    key(MOVE, "word-back", "Back a word", &["b"], Act::Motion(Motion::WordBack(false))),
    key(MOVE, "big-word-back", "Back a word, by spaces only", &["B"], Act::Motion(Motion::WordBack(true))),
    key(MOVE, "word-end-back", "Back to the end of a word", &["g e"], Act::Motion(Motion::WordEndBack)),
    key(MOVE, "line-start", "Start of the line", &["0", "home"], Act::Motion(Motion::LineStart)),
    key(MOVE, "text-start", "Start of the text in the line", &["^"], Act::Motion(Motion::TextStart)),
    key(MOVE, "line-end", "End of the line", &["$", "end"], Act::Motion(Motion::LineEnd)),
    key(MOVE, "next-line", "Start of the next line", &["enter", "+"], Act::Motion(Motion::NextLine)),
    key(MOVE, "previous-line", "Start of the line before", &["-"], Act::Motion(Motion::PreviousLine)),
    key(MOVE, "top", "First line, or the one with that number", &["g g", "ctrl-home"], Act::Motion(Motion::Top)),
    key(MOVE, "bottom", "Last line, or the one with that number", &["G", "ctrl-end"], Act::Motion(Motion::Bottom)),
    key(MOVE, "paragraph", "Next paragraph", &["}"], Act::Motion(Motion::Paragraph)),
    key(MOVE, "paragraph-back", "Back a paragraph", &["{"], Act::Motion(Motion::ParagraphBack)),
    key(MOVE, "bracket", "Matching bracket", &["%"], Act::Motion(Motion::Bracket)),
    key(MOVE, "view-top", "Top of the view", &["H"], Act::Motion(Motion::ViewTop)),
    key(MOVE, "view-middle", "Middle of the view", &["M"], Act::Motion(Motion::ViewMiddle)),
    key(MOVE, "view-bottom", "Bottom of the view", &["L"], Act::Motion(Motion::ViewBottom)),
    key(FIND, "find", "To a character in the line", &["f"], Act::Find { back: false, till: false }),
    key(FIND, "find-back", "Back to a character", &["F"], Act::Find { back: true, till: false }),
    key(FIND, "till", "Up to a character", &["t"], Act::Find { back: false, till: true }),
    key(FIND, "till-back", "Back up to a character", &["T"], Act::Find { back: true, till: true }),
    key(FIND, "find-again", "To the same character again", &[";"], Act::Motion(Motion::Again { turned: false })),
    key(FIND, "find-turned", "The same, the other way", &[","], Act::Motion(Motion::Again { turned: true })),
    key(FIND, "search-note", "Search in the note", &["/"], Act::Prompt('/')),
    key(FIND, "search-note-back", "Search backwards", &["?"], Act::Prompt('?')),
    key(FIND, "found-next", "Next place found", &["n"], Act::Motion(Motion::Found { turned: false })),
    key(FIND, "found-previous", "Previous place found", &["N"], Act::Motion(Motion::Found { turned: true })),
    key(FIND, "under", "Search for the word here", &["*"], Act::Under { back: false }),
    key(FIND, "under-back", "Search for it backwards", &["#"], Act::Under { back: true }),
    key(FIND, "follow", "Open the link here", &["g d", "g f"], Act::Follow { new_tab: false }),
    key(FIND, "follow-tab", "Open the link here in a new tab", &["g D"], Act::Follow { new_tab: true }),
    key(SCROLL, "half-down", "Half a page down", &["ctrl-d"], Act::Scroll(Scroll::HalfDown)),
    key(SCROLL, "half-up", "Half a page up", &["ctrl-u"], Act::Scroll(Scroll::HalfUp)),
    key(SCROLL, "page-down", "A page down", &["ctrl-f", "pagedown"], Act::Scroll(Scroll::PageDown)),
    key(SCROLL, "page-up", "A page up", &["ctrl-b", "pageup"], Act::Scroll(Scroll::PageUp)),
    key(SCROLL, "line-down", "Scroll a line down", &["ctrl-e"], Act::Scroll(Scroll::LineDown)),
    key(SCROLL, "line-up", "Scroll a line up", &["ctrl-y"], Act::Scroll(Scroll::LineUp)),
    key(SCROLL, "to-middle", "Put this line in the middle", &["z z"], Act::Scroll(Scroll::Middle)),
    key(SCROLL, "to-top", "Put this line at the top", &["z t"], Act::Scroll(Scroll::Top)),
    key(SCROLL, "to-bottom", "Put this line at the bottom", &["z b"], Act::Scroll(Scroll::Bottom)),
    key(INSERT, "insert", "Write before the cursor", &["i"], Act::Insert(Place::Before)),
    key(INSERT, "append", "Write after the cursor", &["a"], Act::Insert(Place::After)),
    key(INSERT, "insert-line", "Write at the start of the line", &["I"], Act::Insert(Place::TextStart)),
    key(INSERT, "append-line", "Write at the end of the line", &["A"], Act::Insert(Place::LineEnd)),
    key(INSERT, "open-below", "Write in a new line below", &["o"], Act::Insert(Place::Below)),
    key(INSERT, "open-above", "Write in a new line above", &["O"], Act::Insert(Place::Above)),
    key(CHANGE, "operate-delete", "Delete …", &["d"], Act::Operator(Operator::Delete)),
    key(CHANGE, "operate-change", "Change …", &["c"], Act::Operator(Operator::Change)),
    key(CHANGE, "delete-character", "Delete a character", &["x", "delete"], Act::Do(Operator::Delete, Some(Motion::Right))),
    key(CHANGE, "delete-before", "Delete the character before", &["X"], Act::Do(Operator::Delete, Some(Motion::Left))),
    key(CHANGE, "delete-rest", "Delete to the end of the line", &["D"], Act::Do(Operator::Delete, Some(Motion::LineEnd))),
    key(CHANGE, "change-rest", "Change to the end of the line", &["C"], Act::Do(Operator::Change, Some(Motion::LineEnd))),
    key(CHANGE, "change-character", "Change a character", &["s"], Act::Do(Operator::Change, Some(Motion::Right))),
    key(CHANGE, "change-line", "Change the line", &["S"], Act::Do(Operator::Change, None)),
    key(CHANGE, "replace", "Replace a character", &["r"], Act::Replace),
    key(CHANGE, "join", "Join the next line to this one", &["J"], Act::Join),
    key(CHANGE, "indent", "Indent …", &[">"], Act::Operator(Operator::Indent)),
    key(CHANGE, "outdent", "Indent less …", &["<"], Act::Operator(Operator::Outdent)),
    key(CHANGE, "swap-character", "Switch between small and capital", &["~"], Act::SwapCase),
    key(CHANGE, "lower", "Small letters …", &["g u"], Act::Operator(Operator::Lower)),
    key(CHANGE, "upper", "Capital letters …", &["g U"], Act::Operator(Operator::Upper)),
    key(CHANGE, "swap", "Switch between small and capital …", &["g ~"], Act::Operator(Operator::Swap)),
    key(CHANGE, "upper-selected", "Capital letters, for a selection", &["U"], Act::UpperCase),
    key(CHANGE, "undo", "Undo", &["u"], Act::Undo),
    key(CHANGE, "redo", "Redo", &["ctrl-r"], Act::Redo),
    key(CHANGE, "repeat", "Do the last change again", &["."], Act::Repeat),
    key(SELECT, "visual", "Select", &["v"], Act::Visual { lines: false }),
    key(SELECT, "visual-lines", "Select lines", &["V"], Act::Visual { lines: true }),
    key(SELECT, "yank", "Copy …", &["y"], Act::Operator(Operator::Yank)),
    key(SELECT, "yank-line", "Copy the line", &["Y"], Act::Do(Operator::Yank, None)),
    key(SELECT, "paste", "Paste after the cursor", &["p"], Act::Paste { before: false }),
    key(SELECT, "paste-before", "Paste before the cursor", &["P"], Act::Paste { before: true }),
    key(SELECT, "register", "Use a register", &["\""], Act::Register),
    key(FILES, "file-new", "New note here", &["a"], Act::File(FileAct::NewNote)),
    key(FILES, "file-folder", "New folder here", &["A"], Act::File(FileAct::NewFolder)),
    key(FILES, "file-rename", "Rename", &["r"], Act::File(FileAct::Rename)),
    key(FILES, "file-delete", "Delete", &["d d"], Act::File(FileAct::Delete)),
    key(FILES, "file-link", "Copy a link", &["y"], Act::File(FileAct::CopyLink)),
    key(FILES, "file-tab", "Open in a new tab", &["t"], Act::File(FileAct::NewTab)),
    key(FILES, "file-side", "Open to the side", &["s"], Act::File(FileAct::Beside)),
    key(WINDOW, "command-line", "Type a command", &[":"], Act::Prompt(':')),
];

/// A line in the settings that shows keys and lets them be changed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Row {
    /// The shortcut of an entry of `COMMANDS`.
    Shortcut(usize),
    /// Its Vim keys.
    Command(usize),
    /// An entry of `VIM_KEYS`.
    Vim(usize),
}

pub fn shortcuts() -> impl Iterator<Item = Row> {
    (0..COMMANDS.len()).map(Row::Shortcut)
}

pub fn vim_rows() -> impl Iterator<Item = Row> {
    (0..VIM_KEYS.len()).map(Row::Vim).chain((0..COMMANDS.len()).map(Row::Command))
}

impl Row {
    pub fn id(self) -> &'static str {
        match self {
            Row::Shortcut(i) | Row::Command(i) => COMMANDS[i].id,
            Row::Vim(i) => VIM_KEYS[i].id,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Row::Shortcut(i) | Row::Command(i) => COMMANDS[i].title,
            Row::Vim(i) => VIM_KEYS[i].title,
        }
    }

    pub fn group(self) -> &'static str {
        match self {
            Row::Shortcut(_) => "",
            Row::Command(_) => WINDOW,
            Row::Vim(i) => VIM_KEYS[i].group,
        }
    }

    /// What else to find it by.
    pub fn other_words(self) -> &'static str {
        match self {
            Row::Shortcut(i) | Row::Command(i) => other_words(&COMMANDS[i].cmd),
            Row::Vim(_) => "",
        }
    }

    pub fn is_vim(self) -> bool {
        !matches!(self, Row::Shortcut(_))
    }

    /// The keys it has when nothing else was chosen.
    pub fn usual(self) -> Vec<String> {
        match self {
            Row::Shortcut(i) if COMMANDS[i].key.is_empty() => vec![],
            Row::Shortcut(i) => vec![plain(COMMANDS[i].key)],
            Row::Command(i) => COMMANDS[i].vim.iter().map(|key| key.to_string()).collect(),
            Row::Vim(i) => VIM_KEYS[i].keys.iter().map(|key| key.to_string()).collect(),
        }
    }

    fn chosen(self, settings: &Settings) -> Option<&Vec<String>> {
        if self.is_vim() { &settings.vim_keys } else { &settings.keys }.get(self.id())
    }

    pub fn is_changed(self, settings: &Settings) -> bool {
        self.chosen(settings).is_some()
    }

    pub fn keys(self, settings: &Settings) -> Vec<String> {
        self.chosen(settings).cloned().unwrap_or_else(|| self.usual())
    }

    fn store(self, keys: Vec<String>, settings: &mut Settings) {
        let usual = keys == self.usual();
        let all = if self.is_vim() { &mut settings.vim_keys } else { &mut settings.keys };
        if usual {
            all.remove(self.id());
        } else {
            all.insert(self.id().into(), keys);
        }
    }

    /// Whether the same key cannot be used for both.
    fn clashes(self, key: &str, other: Row, with: &str) -> bool {
        let files = |row: Row| row.group() == FILES;
        if self.is_vim() != other.is_vim() || files(self) != files(other) {
            return false;
        }
        // The start of a longer one would never let that be typed.
        let starts = |a: &str, b: &str| a == b || a.starts_with(b) && a[b.len()..].starts_with(' ');
        starts(key, with) || starts(with, key)
    }

    /// Gives it these keys, and returns the titles of those that had one of them until now.
    pub fn assign(self, keys: Vec<String>, settings: &mut Settings) -> Vec<&'static str> {
        let mut losers = vec![];
        let others: Vec<Row> = if self.is_vim() { vim_rows().collect() } else { shortcuts().collect() };
        for other in others.into_iter().filter(|other| *other != self) {
            let theirs = other.keys(settings);
            let left: Vec<String> =
                theirs.iter().filter(|with| !keys.iter().any(|key| self.clashes(key, other, with))).cloned().collect();
            if left != theirs {
                losers.push(other.title());
                other.store(left, settings);
            }
        }
        self.store(keys, settings);
        losers
    }
}

/// Other names people may look for a command by.
pub fn other_words(cmd: &Cmd) -> &'static str {
    let what = match cmd {
        Cmd::Editor(Op::Insert(what)) => what,
        Cmd::TagCurrent => return "add remove tags label",
        Cmd::GoToTags => return "show list filter notes by tag",
        Cmd::Find => return "search text",
        _ => return "",
    };
    match what {
        Insert::Heading(1) => "header 1 h1 title",
        Insert::Heading(2) => "header 2 h2",
        Insert::Heading(3) => "header 3 h3",
        Insert::Heading(4) => "header 4 h4",
        Insert::Heading(5) => "header 5 h5",
        Insert::Heading(_) => "header 6 h6",
        Insert::Bullets => "unordered list points",
        Insert::Numbers => "ordered list",
        Insert::Tasks => "checkbox checklist to-do todo",
        Insert::Quote => "blockquote",
        Insert::CodeBlock => "fence snippet",
        Insert::MathBlock => "math block latex equation",
        Insert::Wrap("$") => "inline math latex equation",
        Insert::Link => "wikilink",
        Insert::WebLink => "url hyperlink",
        Insert::Picture => "image embed",
        Insert::Divider => "horizontal rule separator",
        Insert::Properties => "front matter frontmatter yaml metadata",
        Insert::Callout(_) => "admonition box",
        _ => "",
    }
}

/// A key from the lists as this system has it.
fn plain(key: &str) -> String {
    key.replace("secondary-", if cfg!(target_os = "macos") { "cmd-" } else { "ctrl-" })
}

/// The shortcut a pressed key makes, or why it cannot be one.
pub fn as_shortcut(stroke: &Keystroke) -> Result<String, &'static str> {
    let held = &stroke.modifiers;
    let function = stroke.key.strip_prefix('f').is_some_and(|n| n.parse::<u8>().is_ok());
    if !(held.control || held.alt || held.platform || function) {
        return Err("Shortcuts need Ctrl, Alt or Cmd, or a key like F5");
    }
    let key = spelled(stroke);
    if fixed_keys().iter().any(|(fixed, _)| plain(fixed) == key) {
        return Err("This key is needed for editing text");
    }
    Ok(key)
}

fn spelled(stroke: &Keystroke) -> String {
    let held = &stroke.modifiers;
    let mut key = String::new();
    for (on, name) in [(held.platform, "cmd-"), (held.control, "ctrl-"), (held.alt, "alt-"), (held.shift, "shift-")] {
        key.push_str(if on { name } else { "" });
    }
    key + &stroke.key
}

/// The character a key types, if it does.
pub fn typed(stroke: &Keystroke) -> Option<char> {
    let mut chars = stroke.key_char.as_deref()?.chars();
    let c = chars.next().filter(|_| chars.next().is_none())?;
    (!stroke.modifiers.control && !stroke.modifiers.platform && !c.is_control()).then_some(c)
}

/// A pressed key as Vim keys are written: letters as they are typed, others by name. Nothing for
/// Shift and the like on their own.
pub fn vim_name(stroke: &Keystroke) -> Option<String> {
    if stroke.is_modifier_key() || stroke.key.is_empty() {
        return None;
    }
    let held = &stroke.modifiers;
    let letter = stroke.key.len() == 1 && stroke.key.as_bytes()[0].is_ascii_alphabetic();
    if !held.control && !held.platform {
        // Alt with a letter is a shortcut, unless it types something else.
        let typed = typed(stroke).filter(|c| !c.is_whitespace() && !(held.alt && stroke.key.chars().eq([*c])));
        match typed {
            // Other scripts have the letter that is in that place on the keyboard.
            Some(c) if !c.is_ascii() && letter && !held.alt => {}
            Some(c) => return Some(c.to_string()),
            None => {}
        }
        if letter && !held.alt {
            return Some(if held.shift { stroke.key.to_uppercase() } else { stroke.key.clone() });
        }
    }
    Some(spelled(stroke))
}

/// How a key looks on screen.
pub fn shown(key: &str) -> String {
    let one = |key: &str| {
        let mut rest = key;
        let mut out = String::new();
        while let Some((held, more)) = rest.split_once('-').filter(|(held, more)| !held.is_empty() && !more.is_empty()) {
            out += &(held[..1].to_uppercase() + &held[1..] + "+");
            rest = more;
        }
        // Letters in Vim keys stay as they are, since capitals are different ones.
        let name = rest.chars().count() > 1 || !out.is_empty();
        let mut chars = rest.chars();
        match chars.next().filter(|_| name) {
            Some(first) => out + &first.to_uppercase().collect::<String>() + chars.as_str(),
            None => out + rest,
        }
    };
    key.split(' ').map(one).collect::<Vec<_>>().join(" ")
}

/// The keys to show next to a command.
pub fn hint(cmd: &Cmd, settings: &Settings) -> Option<String> {
    let i = COMMANDS.iter().position(|command| command.cmd == *cmd)?;
    let vim = Row::Command(i).keys(settings).into_iter().next().filter(|_| settings.vim);
    let key = Row::Shortcut(i).keys(settings).into_iter().next();
    // One of the two that works: Vim keys may have taken over the shortcut.
    let taken = |key: &String| settings.vim && vim_rows().any(|row| {
        row.group() != FILES && row.keys(settings).iter().any(|k| k.split(' ').next() == Some(key))
    });
    key.filter(|key| !taken(key)).or(vim).map(|key| shown(&key))
}

#[derive(Clone, PartialEq, Debug)]
pub enum Press {
    Act(Act),
    Cmd(Cmd),
}

pub enum Found {
    Press(Press),
    /// The start of longer ones.
    More,
    Nothing,
}

/// The Vim keys in use, ready to look up.
#[derive(Default)]
pub struct Keymap {
    files: Vec<(String, Press)>,
    all: Vec<(String, Press)>,
}

impl Keymap {
    pub fn new(settings: &Settings) -> Keymap {
        let mut map = Keymap::default();
        for row in vim_rows() {
            let press = match row {
                Row::Vim(i) => Press::Act(VIM_KEYS[i].act),
                Row::Command(i) | Row::Shortcut(i) => Press::Cmd(COMMANDS[i].cmd.clone()),
            };
            let list = if row.group() == FILES { &mut map.files } else { &mut map.all };
            list.extend(row.keys(settings).into_iter().map(|key| (key, press.clone())));
        }
        map
    }

    /// What these keys do, in the file list or elsewhere.
    pub fn find(&self, keys: &[String], files: bool) -> Found {
        let keys = keys.join(" ");
        for list in [files.then_some(&self.files), Some(&self.all)].into_iter().flatten() {
            if let Some((_, press)) = list.iter().find(|(key, _)| *key == keys) {
                return Found::Press(press.clone());
            }
            if list.iter().any(|(key, _)| key.strip_prefix(&keys).is_some_and(|rest| rest.starts_with(' '))) {
                return Found::More;
            }
        }
        Found::Nothing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::prelude::v1::test; // gpui exports a `test` macro of its own

    #[test]
    fn usual_keys_do_not_clash() {
        let settings = Settings::default();
        for rows in [shortcuts().collect::<Vec<_>>(), vim_rows().collect()] {
            let ids: HashSet<_> = rows.iter().map(|row| row.id()).collect();
            assert_eq!(ids.len(), rows.len());
            for row in &rows {
                assert_eq!(row.assign(row.keys(&settings), &mut settings.clone()), [""; 0], "{}", row.title());
            }
        }
        for row in shortcuts() {
            for key in row.keys(&settings) {
                let stroke = Keystroke::parse(Box::leak(key.clone().into_boxed_str())).unwrap();
                assert_eq!(as_shortcut(&stroke), Ok(key));
            }
        }
    }

    #[test]
    fn a_key_is_taken_from_what_had_it() {
        let mut settings = Settings::default();
        let row = |id: &str| vim_rows().find(|row| row.id() == id).unwrap();
        // The leader on its own takes all that start with it.
        assert!(row("down").assign(vec!["space".into()], &mut settings).contains(&"Create a note"));
        assert_eq!(row("new-note").keys(&settings), [""; 0]);
        assert_eq!(row("new-note").assign(row("new-note").usual(), &mut settings), ["Down"]);
        assert!(!row("new-note").is_changed(&settings) && row("down").is_changed(&settings));
        // Keys of the file list are apart.
        assert_eq!(row("file-new").assign(vec!["x".into()], &mut settings), [""; 0]);
        assert!(!row("delete-character").is_changed(&settings));
    }

    #[test]
    fn keys_have_names() {
        let name = |key| vim_name(&Keystroke::parse(key).unwrap().with_simulated_ime()).unwrap();
        assert_eq!(["g", "shift-g", "space", "ctrl-w", "escape", "$", "enter"].map(name), ["g", "G", "space", "ctrl-w", "escape", "$", "enter"]);
        let russian = Keystroke { key: "w".into(), key_char: Some("ц".into()), ..Default::default() };
        assert_eq!((vim_name(&russian).as_deref(), typed(&russian)), (Some("w"), Some('ц')));
        assert!(vim_name(&Keystroke { key: "shift".into(), ..Default::default() }).is_none());
        assert_eq!(["ctrl-shift-f", "g T", "ctrl-w h", "space R", "-", "ctrl--"].map(shown), ["Ctrl+Shift+F", "g T", "Ctrl+W h", "Space R", "-", "Ctrl+-"]);
        assert!(as_shortcut(&Keystroke::parse("shift-b").unwrap()).is_err());
        assert!(as_shortcut(&Keystroke::parse("ctrl-home").unwrap()).is_err());
    }
}
