//! The window: ribbon, sidebars, tabs, and everything that happens between them.
use crate::board::{self, Board};
use crate::editor::{Attachment, Editor, Event, Links, Mode, Op, TableOp, image_size, popup_shadow};
use crate::markdown::{self, Target};
pub use crate::settings::{OpenTab, Session, Settings};
use crate::settings::{Control, ImageFormat as SaveAs, ImageName, ImagePlace, LeftPane, OPTIONS, OpenIn, RightPane, valid_folder};
use crate::theme::{Theme, UI_FONT};
use crate::ui::{Grab, Label, bind, icon, scrollbar, tip};
use crate::pdf::{self, PdfView};
use crate::update::{Next, Progress, Release, Updater, Version};
use crate::vault::{self, Mention, Note, Vault, is_drawing, is_edited, is_note, is_pdf, is_picture, is_shown, label, stem};
use gpui::{prelude::*, *};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

#[derive(Clone, PartialEq, Debug)]
pub enum Cmd {
    NewNote,
    NewNoteIn(PathBuf),
    CreateNamed(String),
    /// Creates a drawing in a folder.
    NewDrawing(PathBuf),
    /// The same next to what is open.
    NewDrawingHere,
    NewFolder(PathBuf),
    NewTab,
    CloseTab,
    NextTab,
    PreviousTab,
    Back,
    Forward,
    OpenNote(PathBuf),
    OpenInNewTab(PathBuf),
    /// Opens a file on the other side, splitting the window if it is not.
    OpenBeside(PathBuf),
    /// The same for what is open now.
    Split,
    /// Moves to the other side of a split.
    OtherSide,
    /// Hands a file to the system's own program for it.
    OpenOutside(PathBuf),
    OpenVault,
    /// Lists the vaults that were open before.
    SwitchVault,
    GoToVault(PathBuf),
    StarterVault,
    QuickOpen,
    Palette,
    SearchVault,
    ToggleLeft,
    ToggleRight,
    ToggleReading,
    /// Something for the open PDF to do.
    Pdf(pdf::Op),
    /// Something for the open drawing to do.
    Draw(board::Op),
    ToggleTheme,
    ToggleImageLinks,
    DailyNote,
    Rename(PathBuf),
    RenameCurrent,
    Delete(PathBuf),
    DeleteCurrent,
    CopyLink(PathBuf),
    CollapseAll,
    Save,
    Settings,
    /// Gives an entry of `OPTIONS` a value.
    Set(usize, usize),
    CheckForUpdates,
    /// Installs the new version on offer.
    Update,
    /// Turns it down for now, or stops fetching it.
    UpdateLater,
    /// Opens the web page of the new version.
    UpdatePage,
    /// Close whatever is in front.
    Dismiss,
    /// Something for the open note's editor to do.
    Editor(Op),
}

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = rubsidian, no_json)]
pub struct Run(pub Cmd);

const KEYS: &[(&str, Cmd)] = &[
    ("secondary-n", Cmd::NewNote),
    ("secondary-t", Cmd::NewTab),
    ("secondary-w", Cmd::CloseTab),
    ("ctrl-tab", Cmd::NextTab),
    ("ctrl-shift-tab", Cmd::PreviousTab),
    ("alt-left", Cmd::Back),
    ("alt-right", Cmd::Forward),
    ("secondary-\\", Cmd::Split),
    ("f6", Cmd::OtherSide),
    ("secondary-o", Cmd::QuickOpen),
    ("secondary-shift-o", Cmd::SwitchVault),
    ("secondary-p", Cmd::Palette),
    ("secondary-shift-f", Cmd::SearchVault),
    ("secondary-e", Cmd::ToggleReading),
    ("secondary-s", Cmd::Save),
    ("f2", Cmd::RenameCurrent),
    ("secondary-,", Cmd::Settings),
    ("escape", Cmd::Dismiss),
];

/// What the command palette offers.
const COMMANDS: &[(&str, Cmd)] = &[
    ("Create a note", Cmd::NewNote),
    ("Create a drawing", Cmd::NewDrawingHere),
    ("Open a note", Cmd::QuickOpen),
    ("Open today's daily note", Cmd::DailyNote),
    ("Search all notes", Cmd::SearchVault),
    ("Switch between editing and reading", Cmd::ToggleReading),
    ("Switch between light and dark", Cmd::ToggleTheme),
    ("Switch image links between wikilinks and Markdown", Cmd::ToggleImageLinks),
    ("Show or hide the left sidebar", Cmd::ToggleLeft),
    ("Show or hide the right sidebar", Cmd::ToggleRight),
    ("Go back", Cmd::Back),
    ("Go forward", Cmd::Forward),
    ("Open a new tab", Cmd::NewTab),
    ("Close this tab", Cmd::CloseTab),
    ("Open this to the side", Cmd::Split),
    ("Go to the other side", Cmd::OtherSide),
    ("Rename this note", Cmd::RenameCurrent),
    ("Delete this note", Cmd::DeleteCurrent),
    ("Collapse all folders", Cmd::CollapseAll),
    ("Switch to another vault", Cmd::SwitchVault),
    ("Open a folder as a vault", Cmd::OpenVault),
    ("Open settings", Cmd::Settings),
    ("Check for a new version", Cmd::CheckForUpdates),
    ("Insert a table", Cmd::Editor(Op::InsertTable)),
];

pub fn bind_keys(cx: &mut App) {
    let keys: Vec<_> = KEYS.iter().map(|(key, cmd)| bind(key, Run(cmd.clone()), "Workspace", cx)).collect();
    cx.bind_keys(keys);
}

fn shortcut(cmd: &Cmd) -> Option<String> {
    let (key, _) = KEYS.iter().find(|(_, c)| c == cmd)?;
    let parts = key.split('-').map(|part| match part {
        "secondary" => if cfg!(target_os = "macos") { "Cmd".into() } else { "Ctrl".into() },
        part => part[..1].to_uppercase() + &part[1..],
    });
    Some(parts.collect::<Vec<String>>().join("+"))
}

struct Tab {
    id: usize,
    /// Whether it is on the right of a split. Without a split, all tabs are on the left.
    right: bool,
    path: Option<PathBuf>,
    /// `path` as its editor sees it.
    place: Rc<RefCell<PathBuf>>,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    title: Entity<Editor>,
    body: Entity<Editor>,
    /// Set when the tab shows a PDF.
    pdf: Option<Entity<PdfView>>,
    /// Set when it is a drawing. `body` is then empty and never shown.
    drawing: Option<Entity<Board>>,
    /// What we last read from or wrote to disk, with `\n` line ends.
    saved: String,
    crlf: bool,
    dirty: bool,
    _subscriptions: Vec<Subscription>,
}

struct TreeRow {
    path: PathBuf,
    folder: bool,
    depth: usize,
}

struct PickItem {
    label: String,
    detail: String,
    cmd: Cmd,
}

#[derive(Clone, Copy, PartialEq)]
enum Pick {
    File,
    Command,
    Vault,
}

struct Picker {
    kind: Pick,
    query: Entity<Editor>,
    items: Vec<PickItem>,
    selected: usize,
    scroll: ScrollHandle,
    _subscription: Subscription,
}

/// The open settings window.
struct Panel {
    section: &'static str,
    /// Text fields, by index in `OPTIONS`.
    fields: Vec<(usize, Entity<Editor>, Subscription)>,
    scroll: ScrollHandle,
}

/// Icon, label and command of each entry.
type MenuItems = Vec<(&'static str, &'static str, Cmd)>;

struct Menu {
    at: Point<Pixels>,
    items: MenuItems,
}

struct Renaming {
    path: PathBuf,
    input: Entity<Editor>,
    _subscription: Subscription,
}

#[derive(Clone)]
struct DraggedPath(PathBuf);

#[derive(Clone, Copy, PartialEq)]
enum DraggedEdge {
    Left,
    Right,
    /// Between the two sides of a split.
    Middle,
}

/// The card about a new version.
struct Offer {
    release: Release,
    stage: Stage,
}

enum Stage {
    Asking,
    Fetching(Arc<Progress>),
    Installing,
    Failed(String),
}

const DAY: u64 = 24 * 60 * 60 * 1000;

/// Milliseconds since 1970.
fn clock() -> u64 {
    std::time::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_millis() as u64)
}

/// How narrow a side of a split may get before the sidebars give way.
const NARROWEST: f32 = 280.;

#[derive(Clone)]
struct DraggedTab {
    id: usize,
    right: bool,
}

pub struct Workspace {
    focus: FocusHandle,
    settings: Settings,
    vault: Rc<RefCell<Arc<Vault>>>,
    /// Bumped by our own file changes so a scan that raced with one is discarded.
    generation: usize,
    /// Whether pasted images become `![[wikilinks]]`.
    image_wikilinks: bool,
    tabs: Vec<Tab>,
    /// The tab in use. Its side is the one that commands act on.
    active: usize,
    /// The id of the tab in front on the other side of a split.
    beside: Option<usize>,
    /// How much of the width the left side of a split takes.
    split: f32,
    next_id: usize,
    left: Option<LeftPane>,
    right: Option<RightPane>,
    last_left: LeftPane,
    last_right: RightPane,
    expanded: HashSet<PathBuf>,
    tree: Vec<TreeRow>,
    tree_scroll: UniformListScrollHandle,
    /// Sidebar widths on screen: the chosen ones, or less in a small window.
    shown: (f32, f32),
    /// Where the space for notes starts and how wide it is.
    middle: (f32, f32),
    side_scroll: [ScrollHandle; 2],
    grabs: [Grab; 3],
    search: Entity<Editor>,
    results: Vec<Mention>,
    backlinks: Vec<Mention>,
    outline: Vec<(usize, usize, String)>,
    stats: (usize, usize),
    /// Width, height and file size of the open picture.
    picture: Option<(f32, f32, u64)>,
    picker: Option<Picker>,
    panel: Option<Panel>,
    menu: Option<Menu>,
    renaming: Option<Renaming>,
    toast: Option<SharedString>,
    toast_task: Option<Task<()>>,
    save_task: Option<Task<()>>,
    updater: Option<Arc<Updater>>,
    offer: Option<Offer>,
    /// Looks for new versions now and then.
    update_watch: Option<Task<()>>,
    /// The check or installation going on.
    update_task: Option<Task<()>>,
    /// What `remember` stored last.
    remembered: Option<(Settings, Option<Session>)>,
    _watch: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Workspace {
    pub fn new(settings: Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mono = Theme::pick_mono(cx);
        cx.set_global(Theme::new(!settings.light, mono));
        let search = cx.new(|cx| {
            let mut field = Editor::new(Mode::Field, "", window, cx);
            field.placeholder = "Search all notes".into();
            field
        });
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this, _, event, window, cx| match event {
                Event::Changed => this.refresh_search(cx),
                Event::Submit => {
                    if let Some(hit) = this.results.first() {
                        let (path, offset) = (hit.path.clone(), hit.offset);
                        this.open_at(&path, offset, window, cx);
                    }
                }
                Event::Cancel => this.focus_active(window, cx),
                _ => {}
            }),
            cx.on_app_quit(|this, cx| {
                this.save_all(cx);
                this.remember(cx);
                async {}
            }),
            cx.observe_window_bounds(window, |this, window, _| {
                let (bounds, full) = match window.window_bounds() {
                    WindowBounds::Windowed(bounds) => (bounds, false),
                    WindowBounds::Maximized(bounds) | WindowBounds::Fullscreen(bounds) => (bounds, true),
                };
                this.settings.window = Some((bounds.size.width.into(), bounds.size.height.into(), full));
            }),
        ];
        // When the desktop closes the window, this view is gone before the app quits.
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            let saved = this.update(cx, |this, cx| {
                this.save_all(cx);
                this.remember(cx);
                !this.tabs.iter().any(|t| t.dirty)
            });
            saved.unwrap_or(true)
        });
        let watch = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let Ok((old, generation)) = this.update(cx, |this, cx| {
                    // Now and then, so that a crash does not lose the place either.
                    this.remember(cx);
                    (this.vault(), this.generation)
                }) else {
                    break;
                };
                if old.root.as_os_str().is_empty() {
                    continue;
                }
                let scan = cx.background_executor().spawn(async move {
                    let new = Vault::scan(&old.root, Some(&old));
                    (new != *old).then_some(new)
                });
                if let Some(new) = scan.await {
                    this.update_in(cx, |this, window, cx| {
                        if this.generation == generation && this.vault().root == new.root {
                            this.vault.replace(Arc::new(new));
                            this.reload_tabs(window, cx);
                            this.vault_changed(cx);
                        }
                    })
                    .ok();
                }
            }
        });
        let mut this = Workspace {
            focus: cx.focus_handle(),
            settings: settings.clone(),
            vault: Default::default(),
            generation: 0,
            image_wikilinks: true,
            tabs: vec![],
            active: 0,
            beside: None,
            split: 0.5,
            next_id: 0,
            left: Some(LeftPane::Files),
            right: Some(RightPane::Backlinks),
            last_left: LeftPane::Files,
            last_right: RightPane::Backlinks,
            expanded: HashSet::new(),
            tree: vec![],
            tree_scroll: UniformListScrollHandle::new(),
            shown: (settings.left, settings.right),
            middle: (0., 1.),
            side_scroll: Default::default(),
            grabs: Default::default(),
            search,
            results: vec![],
            backlinks: vec![],
            outline: vec![],
            stats: (0, 0),
            picture: None,
            picker: None,
            panel: None,
            menu: None,
            renaming: None,
            toast: None,
            toast_task: None,
            save_task: None,
            updater: None,
            offer: None,
            update_watch: None,
            update_task: None,
            remembered: None,
            _watch: watch,
            _subscriptions: subscriptions,
        };
        if let Some(root) = settings.vault.filter(|root| root.is_dir()) {
            this.open_vault(root, window, cx);
        }
        if this.tabs.is_empty() {
            window.focus(&this.focus, cx);
        }
        this
    }

    fn vault(&self) -> Arc<Vault> {
        self.vault.borrow().clone()
    }

    fn has_vault(&self) -> bool {
        !self.vault.borrow().root.as_os_str().is_empty()
    }

    /// Stores the settings and what is open, if anything changed.
    fn remember(&mut self, cx: &App) {
        self.settings.vault = self.has_vault().then(|| self.vault().root.clone());
        let session = self.has_vault().then(|| self.session(cx));
        let now = (self.settings.clone(), session);
        if self.remembered.as_ref() == Some(&now) {
            return;
        }
        if let Some(session) = &now.1 {
            self.settings.save_session(&Session { used: clock(), ..session.clone() });
        }
        self.settings.save();
        self.remembered = Some(now);
    }

    /// What is open and where the reader is.
    pub fn session(&self, cx: &App) -> Session {
        let tabs: Vec<&Tab> = self.tabs.iter().filter(|t| t.path.is_some()).collect();
        let place = |index: Option<usize>| {
            let id = self.tabs.get(index?)?.id;
            tabs.iter().position(|t| t.id == id)
        };
        let mut expanded: Vec<_> = self.expanded.iter().cloned().collect();
        expanded.sort();
        Session {
            vault: self.vault().root.clone(),
            used: 0,
            active: place(Some(self.active)).unwrap_or(0),
            beside: place(self.front(!self.side())).unwrap_or(0),
            tabs: tabs
                .iter()
                .map(|tab| OpenTab {
                    path: tab.path.clone().unwrap(),
                    right: tab.right,
                    text: tab.body.read(cx).place(),
                    pdf: tab.pdf.as_ref().and_then(|pdf| pdf.read(cx).place()),
                    drawing: tab.drawing.as_ref().and_then(|board| board.read(cx).place()),
                    back: tab.back.clone(),
                    forward: tab.forward.clone(),
                })
                .collect(),
            split: self.split,
            left: self.left,
            right: self.right,
            expanded,
        }
    }

    /// Brings back what was open. Files that are gone are left out.
    fn restore(&mut self, session: Session, window: &mut Window, cx: &mut Context<Self>) {
        self.split = session.split;
        (self.left, self.right) = (session.left, session.right);
        self.last_left = session.left.unwrap_or(self.last_left);
        self.last_right = session.right.unwrap_or(self.last_right);
        self.expanded = session.expanded.into_iter().collect();
        self.rebuild_tree();
        for (i, open) in session.tabs.into_iter().enumerate() {
            if !self.vault().can_open(&open.path) {
                continue;
            }
            let Some(mut tab) = self.make_tab(Some(open.path), window, cx) else { continue };
            tab.right = open.right;
            (tab.back, tab.forward) = (open.back, open.forward);
            tab.body.update(cx, |body, cx| body.go_back_to(&open.text, cx));
            if let (Some(pdf), Some(place)) = (&tab.pdf, open.pdf) {
                pdf.update(cx, |pdf, cx| pdf.go_back_to(place, cx));
            }
            if let (Some(board), Some(place)) = (&tab.drawing, open.drawing) {
                board.update(cx, |board, cx| board.go_back_to(place, cx));
            }
            if i == session.active {
                self.active = self.tabs.len();
            } else if i == session.beside {
                self.beside = Some(tab.id);
            }
            self.tabs.push(tab);
        }
    }

    pub fn open_vault(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.save_all(cx);
        if self.tabs.iter().any(|t| t.dirty) {
            return; // Saving failed and said so; do not drop the text.
        }
        let root = std::fs::canonicalize(&root).unwrap_or(root);
        if self.has_vault() && self.vault().root == root {
            return;
        }
        if !root.is_dir() {
            return self.say(format!("“{}” is not there any more", root.display()), cx);
        }
        // Before the current vault changes, as that is what it is stored for.
        let session = self.settings.session(&root);
        if self.has_vault() {
            self.remember(cx);
        }
        self.tabs.clear();
        self.active = 0;
        self.beside = None;
        self.renaming = None;
        self.expanded.clear();
        self.generation += 1;
        self.vault.replace(Arc::new(Vault::scan(&root, None)));
        self.image_wikilinks = self.settings.image_wikilinks.unwrap_or_else(|| self.vault().prefers_wikilinks());
        self.vault_changed(cx);
        if let Some(session) = session.filter(|_| self.settings.reopen) {
            self.restore(session, window, cx);
        }
        self.active_changed(window, cx);
        self.remember(cx);
    }

    /// Rereads the folder now, after we changed files ourselves.
    fn rescan(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let old = self.vault();
        self.vault.replace(Arc::new(Vault::scan(&old.root, Some(&old))));
        self.vault_changed(cx);
    }

    fn vault_changed(&mut self, cx: &mut Context<Self>) {
        self.rebuild_tree();
        for tab in &self.tabs {
            tab.body.update(cx, |body, cx| body.refresh(cx));
        }
        self.refresh_search(cx);
        self.refresh_note(cx);
    }

    fn rebuild_tree(&mut self) {
        let vault = self.vault();
        let mut children: HashMap<&Path, Vec<(&PathBuf, bool)>> = HashMap::new();
        for (path, folder) in vault.folders.iter().map(|p| (p, true)).chain(vault.notes.keys().chain(vault.shown_files()).map(|p| (p, false))) {
            children.entry(path.parent().unwrap_or(Path::new(""))).or_default().push((path, folder));
        }
        for list in children.values_mut() {
            list.sort_by_cached_key(|(path, folder)| {
                (!folder, path.file_name().unwrap_or_default().to_string_lossy().to_lowercase())
            });
        }
        self.tree.clear();
        let mut pending: Vec<(&PathBuf, bool, usize)> = Vec::new();
        let push = |pending: &mut Vec<_>, dir: &Path, depth| {
            pending.extend(children.get(dir).into_iter().flatten().rev().map(|(p, f)| (*p, *f, depth)));
        };
        push(&mut pending, Path::new(""), 0);
        while let Some((path, folder, depth)) = pending.pop() {
            self.tree.push(TreeRow { path: path.clone(), folder, depth });
            if folder && self.expanded.contains(path) {
                push(&mut pending, path, depth + 1);
            }
        }
    }

    fn refresh_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).text().to_string();
        self.results = self.vault().search(&query, 200);
        cx.notify();
    }

    /// Recomputes what the right sidebar and status bar say about the active note.
    fn refresh_note(&mut self, cx: &mut Context<Self>) {
        self.backlinks = match self.current_path() {
            Some(path) => self.vault().backlinks(&path),
            None => vec![],
        };
        self.picture = self.current_path().filter(|path| is_picture(path)).and_then(|path| {
            let full = self.vault().root.join(path);
            let (width, height) = image_size(&full)?;
            Some((width, height, std::fs::metadata(&full).ok()?.len()))
        });
        self.refresh_text(cx);
    }

    fn refresh_text(&mut self, cx: &mut Context<Self>) {
        let text = self.tabs.get(self.active).map(|t| t.body.read(cx).text()).unwrap_or("");
        self.outline = markdown::headings(text);
        self.stats = (text.split_whitespace().count(), text.chars().count());
        cx.notify();
    }

    fn say(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.toast = Some(message.into());
        self.toast_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            this.update(cx, |this, cx| {
                this.toast = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    // ---- new versions -----------------------------------------------------

    /// Starts looking for new versions, soon and then every day.
    pub fn updates_from(&mut self, updater: Option<Updater>, cx: &mut Context<Self>) {
        self.updater = updater.map(Arc::new);
        if !self.updater.as_ref().is_some_and(|updater| updater.automatic()) {
            return;
        }
        self.update_watch = Some(cx.spawn(async move |this, cx| {
            // Not while everything else is starting.
            let mut wait = Duration::from_secs(10);
            loop {
                cx.background_executor().timer(wait).await;
                wait = Duration::from_secs(60 * 60);
                let checked = this.update(cx, |this, cx| {
                    // The clock may have been set back.
                    let due = clock().checked_sub(this.settings.update_checked).is_none_or(|passed| passed >= DAY);
                    if this.settings.updates && due && this.offer.is_none() {
                        this.check_for_updates(false, cx);
                    }
                });
                if checked.is_err() {
                    break;
                }
            }
        }));
    }

    /// `asked` by the user, who then hears about it whatever comes out.
    fn check_for_updates(&mut self, asked: bool, cx: &mut Context<Self>) {
        let Some(updater) = self.updater.clone() else {
            return self.say("This copy of Rubsidian does not look for new versions", cx);
        };
        if matches!(&self.offer, Some(Offer { stage: Stage::Fetching(_) | Stage::Installing, .. })) {
            return;
        }
        if asked {
            self.say("Looking for a new version…", cx);
        }
        let check = cx.background_executor().spawn(async move { updater.check() });
        self.update_task = Some(cx.spawn(async move |this, cx| {
            let found = check.await;
            this.update(cx, |this, cx| {
                if found.is_ok() {
                    this.settings.update_checked = clock();
                }
                match found {
                    Ok(Some(release)) => {
                        let version = release.version.to_string();
                        let later = this.settings.update_later.as_ref();
                        if asked || !later.is_some_and(|(turned_down, until)| *turned_down == version && clock() < *until) {
                            this.toast = None;
                            this.offer = Some(Offer { release, stage: Stage::Asking });
                        }
                    }
                    Ok(None) if asked => {
                        this.say(format!("You have the newest version, {}", env!("CARGO_PKG_VERSION")), cx)
                    }
                    Err(error) if asked => this.say(format!("Could not look for a new version: {error:#}"), cx),
                    // Tried again in an hour.
                    _ => {}
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Fetches the version on offer, puts it in the place of this one and starts it.
    fn update_now(&mut self, cx: &mut Context<Self>) {
        let (Some(updater), Some(offer)) = (self.updater.clone(), &mut self.offer) else { return };
        if !updater.installs() || matches!(offer.stage, Stage::Fetching(_) | Stage::Installing) {
            return;
        }
        let progress = Arc::new(Progress::default());
        offer.stage = Stage::Fetching(progress.clone());
        let release = offer.release.clone();
        let fetch = cx.background_executor().spawn({
            let (updater, release) = (updater.clone(), release.clone());
            async move { updater.download(&release, &progress) }
        });
        self.update_task = Some(cx.spawn(async move |this, cx| {
            // Shows how far it is.
            let shown = cx.spawn({
                let this = this.clone();
                async move |cx| {
                    while this.update(cx, |_, cx| cx.notify()).is_ok() {
                        cx.background_executor().timer(Duration::from_millis(150)).await;
                    }
                }
            });
            let result = async {
                let file = fetch.await?;
                drop(shown);
                this.update(cx, |this, cx| {
                    this.save_all(cx);
                    anyhow::ensure!(!this.tabs.iter().any(|t| t.dirty), "a note could not be saved");
                    if let Some(offer) = &mut this.offer {
                        offer.stage = Stage::Installing;
                    }
                    cx.notify();
                    Ok(())
                })??;
                cx.background_executor().spawn(async move { updater.install(&release, &file) }).await
            };
            let result = result.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(next) => {
                        // Typing may have gone on meanwhile.
                        this.save_all(cx);
                        this.remember(cx);
                        match next {
                            Next::Restart(program) => {
                                cx.set_restart_path(program);
                                cx.set_restart_arguments(this.settings.vault.iter().map(|v| v.into()).collect());
                                cx.restart();
                            }
                            Next::Quit => cx.quit(),
                        }
                    }
                    Err(error) => {
                        if let Some(offer) = &mut this.offer {
                            offer.stage = Stage::Failed(format!("{error:#}"));
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The new version that is on offer.
    pub fn offered(&self) -> Option<Version> {
        self.offer.as_ref().map(|offer| offer.release.version)
    }

    fn render_offer(&self, offer: &Offer, cx: &Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let installs = self.updater.as_ref().is_some_and(|updater| updater.installs());
        let version = offer.release.version;
        let button = |label: &'static str, main: bool, cmd: Cmd| {
            div()
                .id(label)
                .h(px(30.))
                .px_3()
                .flex()
                .items_center()
                .rounded_md()
                .text_size(px(13.))
                .map(|d| match main {
                    true => d.bg(theme.accent).text_color(theme.on_accent).hover(|d| d.opacity(0.9)),
                    false => d.border_1().border_color(theme.border).hover(|d| d.bg(theme.hover)),
                })
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| this.run(cmd.clone(), window, cx)))
        };
        let (title, text) = match &offer.stage {
            Stage::Asking if installs => (
                format!("Rubsidian {version} is available"),
                format!("You have {}. Your notes are saved first, and open again after the restart.", env!("CARGO_PKG_VERSION")),
            ),
            Stage::Asking => (
                format!("Rubsidian {version} is available"),
                format!("You have {}. This copy cannot update itself, but you can download the new one.", env!("CARGO_PKG_VERSION")),
            ),
            Stage::Fetching(progress) => {
                let megabytes = |bytes: u64| bytes as f64 / 1e6;
                let (done, total) = (progress.done.load(Relaxed), progress.total.load(Relaxed));
                let of = if total > 0 { format!(" of {:.1}", megabytes(total)) } else { String::new() };
                (format!("Fetching Rubsidian {version}"), format!("{:.1}{of} MB", megabytes(done)))
            }
            Stage::Installing => (format!("Installing Rubsidian {version}"), "It restarts in a moment.".into()),
            Stage::Failed(error) => (format!("Rubsidian {version} was not installed"), format!("You still have {}. The reason: {error}.", env!("CARGO_PKG_VERSION"))),
        };
        let buttons = div().pt_3().flex().justify_end().gap_2();
        div()
            .id("offer")
            .occlude()
            .absolute()
            .right(px(16.))
            .bottom(px(40.))
            .w(px(380.))
            .p_4()
            .rounded_xl()
            .border_1()
            .border_color(theme.border)
            .bg(theme.raised)
            .shadow(vec![popup_shadow(theme)])
            // Leaves the caret in the note.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon("download", 16., theme.accent))
                    .child(div().flex_1().min_w_0().child(title)),
            )
            .child(div().pt_1().text_size(px(13.)).text_color(theme.muted).child(text))
            .map(|d| match &offer.stage {
                Stage::Asking => d.child(
                    buttons
                        .child(button("Not now", false, Cmd::UpdateLater))
                        .when(installs, |d| {
                            d.child(button("What's new", false, Cmd::UpdatePage))
                                .child(button("Update and restart", true, Cmd::Update))
                        })
                        .when(!installs, |d| d.child(button("Download page", true, Cmd::UpdatePage))),
                ),
                Stage::Fetching(progress) => {
                    let total = progress.total.load(Relaxed).max(1) as f32;
                    let part = (progress.done.load(Relaxed) as f32 / total).min(1.);
                    d.child(
                        div().mt_3().h(px(4.)).rounded_full().bg(theme.active).child(
                            div().h_full().w(relative(part)).rounded_full().bg(theme.accent),
                        ),
                    )
                    .child(buttons.child(button("Stop", false, Cmd::UpdateLater)))
                }
                Stage::Installing => d,
                Stage::Failed(_) => d.child(
                    buttons
                        .child(button("Not now", false, Cmd::UpdateLater))
                        .child(button("Try again", false, Cmd::Update))
                        .child(button("Download page", true, Cmd::UpdatePage)),
                ),
            })
    }

    // ---- tabs and files ---------------------------------------------------

    /// The PDF in front.
    pub fn open_pdf(&self) -> Option<&Entity<PdfView>> {
        self.tabs.get(self.active)?.pdf.as_ref()
    }

    /// The drawing in front.
    pub fn open_drawing(&self) -> Option<&Entity<Board>> {
        self.tabs.get(self.active)?.drawing.as_ref()
    }

    /// The note, picture, PDF or drawing in front.
    pub fn open_file(&self) -> Option<PathBuf> {
        self.current_path()
    }

    /// The texts of all tabs, for tests.
    pub fn texts(&self, cx: &App) -> Vec<String> {
        self.tabs.iter().map(|t| t.body.read(cx).text().to_string()).collect()
    }

    /// Where in its text each tab is scrolled to, for tests.
    pub fn tops(&self, cx: &App) -> Vec<usize> {
        self.tabs.iter().map(|t| t.body.read(cx).top()).collect()
    }

    /// Goes to a place in the open note.
    pub fn jump(&mut self, offset: usize, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active) {
            tab.body.update(cx, |body, cx| body.jump(offset, cx));
        }
    }

    fn current_path(&self) -> Option<PathBuf> {
        self.tabs.get(self.active)?.path.clone()
    }

    /// Whether commands act on the right side.
    fn side(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|t| t.right)
    }

    fn is_split(&self) -> bool {
        self.tabs.iter().any(|t| t.right)
    }

    /// The tab that shows on a side.
    fn front(&self, right: bool) -> Option<usize> {
        if self.tabs.get(self.active).is_some_and(|t| t.right == right) {
            return Some(self.active);
        }
        let beside = self.tabs.iter().position(|t| t.right == right && Some(t.id) == self.beside);
        beside.or_else(|| self.tabs.iter().position(|t| t.right == right))
    }

    /// The tab to show when the one that was at `index` is gone.
    fn neighbor(&self, index: usize, right: bool) -> Option<usize> {
        let on_side = |i: &usize| self.tabs[*i].right == right;
        let after = (index..self.tabs.len()).find(on_side);
        after.or_else(|| (0..index.min(self.tabs.len())).rev().find(on_side))
    }

    /// The tab that shows `path` on a side.
    fn tab_with(&self, path: &Path, right: bool) -> Option<usize> {
        self.tabs.iter().position(|t| t.right == right && t.path.as_deref() == Some(path))
    }

    /// Opens a file on the other side.
    fn open_beside(&mut self, path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let right = !self.side();
        if let Some(index) = path.as_ref().and_then(|path| self.tab_with(path, right)) {
            return self.activate(index, window, cx);
        }
        if self.tabs.is_empty() {
            return path.into_iter().for_each(|path| self.open(&path, true, window, cx));
        }
        let Some(mut tab) = self.make_tab(path.clone(), window, cx) else { return };
        tab.right = right;
        let from = &self.tabs[self.active];
        if from.path == path {
            // Go on from the same place.
            let source = from.body.clone();
            tab.body.update(cx, |body, cx| body.join(source.read(cx)));
            let place = from.pdf.as_ref().and_then(|pdf| pdf.read(cx).place());
            if let (Some(place), Some(pdf)) = (place, &tab.pdf) {
                pdf.update(cx, |pdf, cx| pdf.go_back_to(place, cx));
            }
        } else {
            let reading = self.opens_reading(cx);
            tab.body.update(cx, |body, _| body.reading = reading);
        }
        self.tabs.push(tab);
        self.activate(self.tabs.len() - 1, window, cx);
    }

    /// Puts a tab on a side, splitting the window if it is not.
    fn move_tab(&mut self, id: usize, right: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else { return };
        if self.tabs[index].right == right {
            return;
        }
        let path = self.tabs[index].path.clone();
        if let Some(there) = path.as_ref().and_then(|path| self.tab_with(path, right)) {
            let there = self.tabs[there].id;
            self.close(index, window, cx);
            if let Some(there) = self.tabs.iter().position(|t| t.id == there) {
                self.activate(there, window, cx);
            }
            return;
        }
        if !self.is_split() && self.tabs.len() == 1 {
            // The only tab stays, or nothing would be left beside it.
            return self.open_beside(path, window, cx);
        }
        self.save(self.active, cx);
        self.tabs[index].right = right;
        self.beside = self.neighbor(index, !right).map(|i| self.tabs[i].id);
        self.active = index;
        self.active_changed(window, cx);
    }

    /// A click on a side makes it the one in use. The focus is left to what was clicked, so that
    /// no Markdown shows up and moves the text under the pointer.
    fn enter_side(&mut self, right: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.front(right).filter(|_| self.side() != right) else { return };
        let left = &self.tabs[self.active];
        let mut handles = vec![left.body.read(cx).focus.clone(), left.title.read(cx).focus.clone(), self.focus.clone()];
        handles.extend(left.pdf.as_ref().map(|pdf| pdf.read(cx).focus.clone()));
        handles.extend(left.drawing.as_ref().map(|board| board.read(cx).focus.clone()));
        self.save(self.active, cx);
        self.beside = Some(self.tabs[self.active].id);
        self.active = index;
        self.show_active(window, cx);
        cx.defer_in(window, move |this, window, cx| {
            if handles.iter().any(|handle| handle.is_focused(window)) {
                this.focus_active(window, cx);
            }
        });
    }

    /// Whether a file opened now starts in the reading view.
    fn opens_reading(&self, cx: &App) -> bool {
        match self.settings.open_in {
            OpenIn::Same => self.tabs.get(self.active).is_some_and(|t| t.body.read(cx).reading),
            OpenIn::Editing => false,
            OpenIn::Reading => true,
        }
    }

    fn make_tab(
        &mut self,
        path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Tab> {
        // The other side may show the same note, with text that is not saved yet.
        let twin = path.as_ref().and_then(|path| self.tabs.iter().find(|t| t.path.as_ref() == Some(path)));
        let twin = twin.map(|t| (t.body.clone(), t.drawing.clone(), t.saved.clone(), t.crlf, t.dirty));
        let mut raw = String::new();
        // The tab of a picture or PDF has an empty text that is never shown or saved.
        if let Some(path) = path.as_ref().filter(|path| twin.is_none() && is_edited(path)) {
            match std::fs::read(self.vault().root.join(path)).map(String::from_utf8) {
                Ok(Ok(text)) => raw = text,
                Ok(Err(_)) => {
                    self.say(format!("“{}” is not UTF-8 text, so it was left alone", stem(path)), cx);
                    return None;
                }
                Err(error) => {
                    self.say(format!("Could not open “{}”: {error}", stem(path)), cx);
                    return None;
                }
            }
        }
        let crlf = raw.contains("\r\n");
        let text = raw.replace("\r\n", "\n");
        let id = self.next_id;
        self.next_id += 1;
        let name = path.as_deref().map(stem).unwrap_or_default();
        let title = cx.new(|cx| {
            let mut title = Editor::new(Mode::Field, &name, window, cx);
            title.placeholder = "Untitled".into();
            title
        });
        let (exists, image, complete) = (self.vault.clone(), self.vault.clone(), self.vault.clone());
        // Relative links depend on where the note is, which changes when it is moved.
        let place = Rc::new(RefCell::new(path.clone().unwrap_or_default()));
        let (here, also_here) = (place.clone(), place.clone());
        let links = Links {
            exists: Box::new(move |name| {
                let (vault, here) = (exists.borrow(), here.borrow());
                vault.resolve_from(&here, name).is_some() || vault.split_address(&here, name).is_some()
            }),
            image: Box::new(move |name| image.borrow().resolve_file(&also_here.borrow(), name)),
            complete: Box::new(move |query| {
                let vault = complete.borrow();
                let mut found: Vec<_> = vault
                    .notes
                    .keys()
                    .filter_map(|p| Some((-vault::fuzzy(query, &stem(p))?, p)))
                    .collect();
                found.sort();
                found.into_iter().take(8).map(|(_, p)| vault.link_text(p)).collect()
            }),
        };
        let zoom = self.zoom();
        let draws = path.as_deref().is_some_and(is_drawing);
        let drawing = draws.then(|| {
            let settings = self.settings.clone();
            cx.new(|cx| {
                let mut board = Board::new(&text, window, cx);
                board.configure(&settings, cx);
                board
            })
        });
        let body = cx.new(|cx| {
            let mut body = Editor::new(Mode::Document, if draws { "" } else { &text }, window, cx);
            body.links = Some(Rc::new(links));
            body.zoom = zoom;
            body
        });
        let (saved, crlf, dirty) = match twin {
            Some((twin, board, saved, crlf, dirty)) => {
                body.update(cx, |body, cx| body.join(twin.read(cx)));
                if let (Some(drawing), Some(board)) = (&drawing, board) {
                    drawing.update(cx, |drawing, cx| drawing.join(board.read(cx)));
                }
                (saved, crlf, dirty)
            }
            None => (text, crlf, false),
        };
        let pdf = path.as_ref().filter(|path| is_pdf(path)).map(|path| {
            let file = self.vault().root.join(path);
            cx.new(|cx| PdfView::new(file, cx))
        });
        let mut subscriptions = vec![
            cx.subscribe_in(&title, window, move |this, _, event, window, cx| match event {
                Event::Submit | Event::Next => {
                    this.commit_title(id, window, cx);
                    this.focus_active(window, cx);
                }
                Event::Blur => this.commit_title(id, window, cx),
                Event::Cancel => {
                    this.reset_title(id, cx);
                    this.focus_active(window, cx);
                }
                _ => {}
            }),
            cx.subscribe_in(&body, window, move |this, _, event, window, cx| match event {
                Event::Changed => this.edited(id, cx),
                Event::Open { target, new_tab } => this.follow(target.clone(), *new_tab, window, cx),
                Event::Cancel => this.run(Cmd::Dismiss, window, cx),
                Event::Attach(images) => this.attach(id, images, cx),
                Event::Menu(at, picture) => {
                    let mut items = this.text_menu(cx);
                    if let Some(path) = picture.as_ref().and_then(|p| p.strip_prefix(&this.vault().root).ok()) {
                        items.insert(0, ("image", "Open picture", Cmd::OpenNote(path.to_path_buf())));
                    }
                    this.open_menu(*at, items, cx);
                }
                _ => {}
            }),
        ];
        // The page number is shown outside of the view.
        if let Some(board) = &drawing {
            subscriptions.push(cx.observe(board, |_, _, cx| cx.notify()));
            subscriptions.push(cx.subscribe(board, move |this, _, event, cx| match event {
                board::Event::Changed => this.edited(id, cx),
                board::Event::Unreadable => this.say("This picture could not be read", cx),
                board::Event::Menu(at) => {
                    let items = this.drawing_menu(cx);
                    this.open_menu(*at, items, cx);
                }
            }));
        }
        subscriptions.extend(pdf.as_ref().map(|pdf| cx.observe(pdf, |_, _, cx| cx.notify())));
        Some(Tab {
            id,
            right: self.side(),
            path,
            place,
            back: vec![],
            forward: vec![],
            title,
            body,
            pdf,
            drawing,
            saved,
            crlf,
            dirty,
            _subscriptions: subscriptions,
        })
    }

    fn open(&mut self, path: &Path, new_tab: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.tab_with(path, self.side()) {
            return self.activate(index, window, cx);
        }
        let Some(mut tab) = self.make_tab(Some(path.to_path_buf()), window, cx) else { return };
        let reading = self.opens_reading(cx);
        tab.body.update(cx, |body, _| body.reading = reading);
        if new_tab || self.tabs.is_empty() {
            let at = (self.active + 1).min(self.tabs.len());
            self.tabs.insert(at, tab);
            return self.activate(at, window, cx);
        }
        if !self.save(self.active, cx) {
            return;
        }
        let old = &self.tabs[self.active];
        tab.back = old.back.clone();
        tab.back.extend(old.path.clone());
        self.tabs[self.active] = tab;
        self.active_changed(window, cx);
    }

    fn open_at(&mut self, path: &Path, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.open(path, false, window, cx);
        if self.current_path().as_deref() == Some(path) {
            self.tabs[self.active].body.update(cx, |body, cx| body.jump(offset, cx));
        }
    }

    fn step(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let (mut behind, mut ahead) = (tab.back.clone(), tab.forward.clone());
        let (from, to) = if back { (&mut behind, &mut ahead) } else { (&mut ahead, &mut behind) };
        let vault = self.vault.borrow().clone();
        let Some(path) = std::iter::from_fn(|| from.pop()).find(|p| vault.can_open(p)) else { return };
        to.extend(tab.path.clone());
        if self.tab_with(&path, self.side()).is_some() {
            return self.open(&path, false, window, cx);
        }
        self.open(&path, false, window, cx);
        if self.current_path().as_ref() == Some(&path) {
            let tab = &mut self.tabs[self.active];
            (tab.back, tab.forward) = (behind, ahead);
        }
    }

    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.active < self.tabs.len() {
            self.save(self.active, cx);
        }
        if let (Some(old), Some(new)) = (self.tabs.get(self.active), self.tabs.get(index))
            && old.right != new.right
        {
            self.beside = Some(old.id);
        }
        self.active = index;
        self.active_changed(window, cx);
    }

    fn active_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_active(window, cx);
        self.focus_active(window, cx);
    }

    /// Brings everything around the notes in line with the tab in use.
    fn show_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.iter().all(|t| t.right) {
            // The left side is empty: the right one gets the whole window.
            self.tabs.iter_mut().for_each(|t| t.right = false);
        }
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
        let fronts = [self.front(false), self.front(true)];
        for (_, tab) in self.tabs.iter().enumerate().filter(|(i, _)| !fronts.contains(&Some(*i))) {
            if let Some(pdf) = &tab.pdf {
                pdf.update(cx, |pdf, cx| pdf.rest(cx));
            }
        }
        self.menu = None;
        if let Some(path) = self.current_path() {
            let mut opened = false;
            for folder in path.ancestors().skip(1).filter(|p| !p.as_os_str().is_empty()) {
                opened |= self.expanded.insert(folder.to_path_buf());
            }
            if opened {
                self.rebuild_tree();
            }
            if let Some(row) = self.tree.iter().position(|row| row.path == path) {
                self.tree_scroll.scroll_to_item(row, ScrollStrategy::Nearest);
            }
        }
        let name = self.current_path().map(|p| format!("{} – ", label(&p))).unwrap_or_default();
        window.set_window_title(&format!("{name}Rubsidian"));
        self.refresh_note(cx);
    }

    fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.tabs.get(self.active).filter(|t| t.path.as_deref().is_some_and(is_note)) {
            Some(tab) => window.focus(&tab.body.read(cx).focus.clone(), cx),
            None => match self.open_pdf() {
                Some(pdf) => window.focus(&pdf.read(cx).focus.clone(), cx),
                None => match self.open_drawing() {
                    Some(board) => window.focus(&board.read(cx).focus.clone(), cx),
                    None => window.focus(&self.focus, cx),
                },
            },
        }
        cx.notify();
    }

    fn close(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() || !self.save(index, cx) {
            return;
        }
        let gone = self.tabs.remove(index);
        let next = self.neighbor(index, gone.right);
        if index < self.active {
            self.active -= 1;
        } else if index == self.active {
            self.active = next.or(self.front(!gone.right)).unwrap_or(0);
        }
        if self.beside == Some(gone.id) {
            self.beside = next.map(|i| self.tabs[i].id);
        }
        self.active_changed(window, cx);
    }

    fn follow(&mut self, target: Target, new_tab: bool, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            Target::Url(url) => {
                if ["http://", "https://", "mailto:"].iter().any(|scheme| url.starts_with(scheme)) {
                    cx.open_url(&url);
                }
            }
            Target::Tag(tag) => {
                self.show_left(LeftPane::Search, cx);
                self.search.update(cx, |search, cx| search.set_text(&tag, cx));
                self.refresh_search(cx);
            }
            Target::File(file) => {
                if let Ok(path) = file.strip_prefix(&self.vault().root) {
                    self.open(path, new_tab, window, cx);
                }
            }
            Target::Note(name) => {
                let (note, heading) = name.split_once('#').unwrap_or((&name, ""));
                let from = self.current_path().unwrap_or_default();
                let path = if note.is_empty() { Some(from.clone()) } else { self.vault().resolve_from(&from, note) };
                if path.is_none()
                    && let Some((file, address)) = self.vault().split_address(&from, &name)
                {
                    if is_shown(&file) {
                        self.follow(Target::File(file), new_tab, window, cx);
                        let page = name[address.len()..].strip_prefix("#page=").and_then(|page| page.parse::<usize>().ok());
                        if let (Some(page), Some(pdf)) = (page, self.open_pdf().cloned()) {
                            pdf.update(cx, |pdf, cx| pdf.go_to(page.saturating_sub(1), cx));
                        }
                        return;
                    }
                    return cx.open_with_system(&file);
                }
                match path {
                    Some(path) => {
                        self.open(&path, new_tab, window, cx);
                        let line = self.outline.iter().find(|(_, _, t)| t.eq_ignore_ascii_case(heading.trim()));
                        if let Some((line, ..)) = line.cloned() {
                            self.tabs[self.active].body.update(cx, |body, cx| body.jump_to_line(line, cx));
                        }
                    }
                    None => self.create_named(note, new_tab, window, cx),
                }
            }
        }
    }

    /// Saves pasted images into the vault and links them where the caret is.
    fn attach(&mut self, id: usize, images: &[Attachment], cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else { return };
        let (Some(note), body) = (tab.path.clone(), tab.body.clone()) else { return };
        let vault = self.vault();
        let folder = {
            let own = PathBuf::from(&self.settings.image_folder);
            let beside = note.parent().unwrap_or(Path::new("")).to_path_buf();
            match self.settings.image_place {
                ImagePlace::Vault => vault.attachment_folder(&note),
                ImagePlace::Folder => own,
                ImagePlace::BesideNote => beside,
                ImagePlace::UnderNote => beside.join(own),
            }
        };
        let start = match self.settings.image_name {
            ImageName::Date => "Pasted image".to_string(),
            ImageName::NoteAndDate => stem(&note),
        };
        let name = format!("{start} {}", chrono::Local::now().format("%Y%m%d%H%M%S"));
        let mut added = Vec::new();
        for image in images {
            let path = match image {
                Attachment::Data { ext, bytes } => {
                    let converted = convert_image(ext, bytes, self.settings.image_format);
                    let (ext, bytes) = converted.as_ref().map_or((*ext, bytes), |(ext, bytes)| (*ext, bytes));
                    vault.add_attachment(&folder, &name, ext, bytes)
                }
                Attachment::File(file) => match file.strip_prefix(&vault.root) {
                    // Already here: link to it where it is.
                    Ok(path) => Ok(path.to_path_buf()),
                    Err(_) => {
                        let ext = file.extension().unwrap_or_default().to_string_lossy();
                        let bytes = std::fs::read(file).map_err(Into::into);
                        bytes.and_then(|bytes| vault.add_attachment(&folder, &stem(file), &ext, &bytes))
                    }
                },
            };
            match path {
                Ok(path) => added.push(path),
                Err(error) => self.say(format!("Could not save the image: {error}"), cx),
            }
        }
        if added.is_empty() {
            return;
        }
        self.rescan(cx);
        let links: Vec<_> = added.iter().map(|p| self.vault().image_link(&note, p, self.image_wikilinks)).collect();
        body.update(cx, |body, cx| body.insert(&links.join("\n"), cx));
    }

    /// Creates (or opens) a note called `name`, which may include folders.
    fn create_named(&mut self, name: &str, new_tab: bool, window: &mut Window, cx: &mut Context<Self>) {
        let name = name.trim().trim_end_matches(".md");
        if !name.split('/').all(vault::valid_name) {
            return self.say(format!("“{name}” cannot be used as a note name"), cx);
        }
        let path = PathBuf::from(format!("{name}.md"));
        let new = !self.vault().root.join(&path).exists();
        if new {
            if let Err(error) = self.vault().create_note(&path, "") {
                return self.say(format!("Could not create the note: {error}"), cx);
            }
            self.rescan(cx);
        }
        self.open(&path, new_tab, window, cx);
        if new {
            self.start_editing(cx);
        }
    }

    /// New notes are for writing, whatever view others open in.
    fn start_editing(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active) {
            tab.body.update(cx, |body, cx| {
                body.reading = false;
                cx.notify();
            });
        }
    }

    fn new_note(&mut self, folder: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_vault() {
            return;
        }
        let path = self.vault().free_path(folder, "Untitled", ".md");
        if let Err(error) = self.vault().create_note(&path, "") {
            return self.say(format!("Could not create the note: {error}"), cx);
        }
        self.rescan(cx);
        self.open(&path, false, window, cx);
        self.start_editing(cx);
        if let Some(tab) = self.tabs.get(self.active) {
            let title = tab.title.clone();
            title.update(cx, |title, cx| title.select_all(cx));
            window.focus(&title.read(cx).focus.clone(), cx);
        }
    }

    fn new_drawing(&mut self, folder: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_vault() {
            return;
        }
        let text = crate::drawing::Scene::default().to_text();
        match self.vault().add_attachment(folder, "Drawing", vault::DRAWING, text.as_bytes()) {
            Ok(path) => {
                self.rescan(cx);
                self.open(&path, false, window, cx);
            }
            Err(error) => self.say(format!("Could not create the drawing: {error}"), cx),
        }
    }

    fn edited(&mut self, id: usize, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.dirty = true;
            if let Some(path) = tab.path.clone() {
                let (body, drawing) = (tab.body.clone(), tab.drawing.clone());
                // The same note on the other side changes along.
                for twin in self.tabs.iter_mut().filter(|t| t.id != id && t.path.as_ref() == Some(&path)) {
                    twin.dirty = true;
                    if let (Some(drawing), Some(twin)) = (&drawing, &twin.drawing) {
                        let scene = drawing.read(cx).scene();
                        twin.update(cx, |twin, cx| twin.mirror(scene, cx));
                        continue;
                    }
                    let text = body.read(cx).text().to_string();
                    twin.body.update(cx, |twin, cx| twin.mirror(&text, cx));
                }
            }
        }
        self.refresh_text(cx);
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            this.update(cx, |this, cx| this.save_all(cx)).ok();
        }));
    }

    fn save_all(&mut self, cx: &mut Context<Self>) {
        for index in 0..self.tabs.len() {
            self.save(index, cx);
        }
    }

    /// Returns false when unsaved text would be lost by moving on.
    fn save(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        let vault = self.vault();
        let tab = &mut self.tabs[index];
        let Some(path) = tab.path.clone().filter(|path| tab.dirty && is_edited(path)) else { return true };
        let full = vault.root.join(&path);
        let text = match &tab.drawing {
            Some(board) if board.read(cx).is_broken() => return true,
            Some(board) => board.read(cx).to_text(),
            None => tab.body.read(cx).text().to_string(),
        };
        let mut conflict = None;
        // Another program may have changed the file since we read it: keep its version too.
        if let Ok(disk) = std::fs::read(&full) {
            let theirs = String::from_utf8_lossy(&disk).replace("\r\n", "\n");
            if theirs != tab.saved && theirs != text {
                let folder = path.parent().unwrap_or(Path::new(""));
                let ending = if is_drawing(&path) { ".excalidraw" } else { ".md" };
                let copy = vault.free_path(folder, &format!("{} (conflict)", stem(&path)), ending);
                if let Err(error) = std::fs::copy(&full, vault.root.join(&copy)) {
                    self.say(format!("Not saved, the file changed on disk: {error}"), cx);
                    return false;
                }
                conflict = Some(copy);
            }
        }
        let out = if tab.crlf { text.replace('\n', "\r\n") } else { text.clone() };
        if let Err(error) = vault::write_atomic(&full, &out) {
            self.say(format!("Not saved: {error:#}"), cx);
            return false;
        }
        for tab in self.tabs.iter_mut().filter(|t| t.path.as_ref() == Some(&path)) {
            tab.saved = text.clone();
            tab.dirty = false;
        }
        self.generation += 1;
        let modified = std::fs::metadata(&full).and_then(|m| m.modified()).ok();
        drop(vault);
        let drawing = is_drawing(&path);
        let known = {
            let mut vault = self.vault.borrow_mut();
            let vault = Arc::make_mut(&mut *vault);
            match drawing {
                true => vault.drawings.insert(path, modified).is_some(),
                false => vault.notes.insert(path, Note { modified, text: out.into() }).is_some(),
            }
        };
        if drawing {
            // Notes that show it have to look again.
            for tab in self.tabs.iter().filter(|t| t.drawing.is_none()) {
                tab.body.update(cx, |body, cx| body.refresh(cx));
            }
        }
        if let Some(copy) = conflict {
            self.say(format!("This {} changed on disk. The other version is in “{}”", if drawing { "drawing" } else { "note" }, stem(&copy)), cx);
        }
        if !known {
            self.rescan(cx);
        }
        true
    }

    /// Picks up changes other programs made to open notes.
    fn reload_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let vault = self.vault();
        let mut gone = false;
        for tab in self.tabs.iter_mut().filter(|t| !t.dirty) {
            if let (Some(path), Some(board)) = (&tab.path, &tab.drawing)
                && vault.can_open(path)
            {
                let Ok(text) = std::fs::read_to_string(vault.root.join(path)) else { continue };
                let plain = text.replace("\r\n", "\n");
                if plain != tab.saved {
                    board.update(cx, |board, cx| board.load(&plain, cx));
                    tab.crlf = text.contains("\r\n");
                    tab.saved = plain;
                }
                continue;
            }
            let Some(path) = tab.path.as_ref().filter(|path| !is_shown(path) || !vault.can_open(path)) else { continue };
            match vault.notes.get(path) {
                Some(note) => {
                    let text = note.text.replace("\r\n", "\n");
                    if text != tab.saved {
                        tab.body.update(cx, |body, cx| body.set_text(&text, cx));
                        tab.crlf = note.text.contains("\r\n");
                        tab.saved = text;
                    }
                }
                None => {
                    tab.path = None;
                    gone = true;
                }
            }
        }
        if gone {
            self.drop_empty_tabs(window, cx);
        }
    }

    fn drop_empty_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (active, right) = (self.tabs.get(self.active).map(|t| t.id), self.side());
        self.tabs.retain(|t| t.path.is_some());
        let found = self.tabs.iter().position(|t| Some(t.id) == active);
        self.active = found.or(self.neighbor(self.active, right)).unwrap_or(0);
        self.active_changed(window, cx);
    }

    fn commit_title(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else { return };
        let Some(path) = tab.path.clone() else { return };
        let name = tab.title.read(cx).text().trim().to_string();
        self.rename_to(&path, &name, window, cx);
        self.reset_title(id, cx);
    }

    fn reset_title(&mut self, id: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else { return };
        let name = tab.path.as_deref().map(stem).unwrap_or_default();
        tab.title.update(cx, |title, cx| {
            if title.text() != name {
                title.set_text(&name, cx)
            }
        });
    }

    fn rename_to(&mut self, path: &Path, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self.vault().folders.iter().any(|f| f == path);
        let old = if folder { path.file_name().unwrap_or_default().to_string_lossy().into_owned() } else { stem(path) };
        if name.is_empty() || name == old {
            return;
        }
        if !vault::valid_name(name) {
            return self.say(r#"Names cannot start with a dot or contain / \ : * ? " < > | # ^ [ ]"#, cx);
        }
        let to = path.with_file_name(match path.extension() {
            Some(ext) if !folder => format!("{name}.{}", ext.to_string_lossy()),
            _ => name.to_string(),
        });
        self.relocate(path, &to, window, cx);
    }

    /// Moves a file or folder and keeps links and open tabs pointing at it.
    fn relocate(&mut self, from: &Path, to: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.save_all(cx);
        if from == to || to.starts_with(from) || self.tabs.iter().any(|t| t.dirty) {
            return;
        }
        let moved = |path: &Path| match path.strip_prefix(from) {
            Ok(rest) if rest.as_os_str().is_empty() => to.to_path_buf(),
            Ok(rest) => to.join(rest),
            Err(_) => path.to_path_buf(),
        };
        // Work out link edits against the old layout, then move, then write them.
        let mut scratch = (*self.vault()).clone();
        let mut edits: HashMap<PathBuf, String> = HashMap::new();
        for (path, text) in scratch.relink_notes(&moved) {
            scratch.notes.get_mut(&path).unwrap().text = text.as_str().into();
            edits.insert(path, text);
        }
        edits.extend(scratch.relink_files(&moved));
        if let Err(error) = self.vault().rename(from, to) {
            return self.say(format!("{error:#}"), cx);
        }
        let count = edits.len();
        for (path, text) in edits {
            if let Err(error) = vault::write_atomic(&self.vault().root.join(moved(&path)), &text) {
                self.say(format!("{error:#}"), cx);
            }
        }
        for tab in &mut self.tabs {
            for path in tab.path.iter_mut().chain(&mut tab.back).chain(&mut tab.forward) {
                *path = moved(path);
            }
            tab.place.replace(tab.path.clone().unwrap_or_default());
        }
        self.expanded = self.expanded.iter().map(|p| moved(p)).collect();
        self.rescan(cx);
        self.reload_tabs(window, cx);
        for id in self.tabs.iter().map(|t| t.id).collect::<Vec<_>>() {
            self.reset_title(id, cx);
        }
        if count > 0 {
            self.say(format!("Updated links in {count} {}", if count == 1 { "note" } else { "notes" }), cx);
        }
    }

    fn delete(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.save_all(cx);
        if let Err(error) = self.vault().trash(path) {
            return self.say(format!("{error:#}"), cx);
        }
        self.rescan(cx);
        self.reload_tabs(window, cx);
        self.say(format!("Moved “{}” to .trash in this vault", label(path)), cx);
    }

    fn start_rename(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.show_left(LeftPane::Files, cx);
        for folder in path.ancestors().skip(1).filter(|p| !p.as_os_str().is_empty()) {
            self.expanded.insert(folder.to_path_buf());
        }
        self.rebuild_tree();
        if let Some(row) = self.tree.iter().position(|row| row.path == path) {
            self.tree_scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
        let folder = self.vault().folders.contains(&path);
        let name = if folder { path.file_name().unwrap_or_default().to_string_lossy().into_owned() } else { stem(&path) };
        let input = cx.new(|cx| {
            let mut input = Editor::new(Mode::Field, &name, window, cx);
            input.select_all(cx);
            input
        });
        let subscription = cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            let commit = matches!(event, Event::Submit | Event::Blur);
            if !commit && !matches!(event, Event::Cancel) {
                return;
            }
            if let Some(renaming) = this.renaming.take() {
                if commit {
                    let name = renaming.input.read(cx).text().trim().to_string();
                    this.rename_to(&renaming.path, &name, window, cx);
                }
                if !matches!(event, Event::Blur) {
                    this.focus_active(window, cx);
                }
                cx.notify();
            }
        });
        window.focus(&input.read(cx).focus.clone(), cx);
        self.renaming = Some(Renaming { path, input, _subscription: subscription });
        cx.notify();
    }

    fn show_left(&mut self, pane: LeftPane, cx: &mut Context<Self>) {
        self.left = Some(pane);
        self.last_left = pane;
        cx.notify();
    }

    // ---- commands ---------------------------------------------------------

    pub fn run(&mut self, cmd: Cmd, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() && cmd == Cmd::Dismiss {
            return cx.notify();
        }
        let panel = self.panel.is_some();
        if !matches!(cmd, Cmd::Set(..) | Cmd::Settings) {
            self.panel = None;
        }
        if self.picker.take().is_some() {
            self.focus_active(window, cx);
        }
        let folder = self.current_path().and_then(|p| Some(p.parent()?.to_path_buf())).unwrap_or_default();
        match cmd {
            Cmd::NewNote => self.new_note(&folder, window, cx),
            Cmd::Editor(op) => {
                self.focus_active(window, cx);
                if let Some(tab) = self.tabs.get(self.active).filter(|t| t.path.as_deref().is_some_and(is_note)) {
                    tab.body.clone().update(cx, |body, cx| body.perform(op, window, cx));
                }
            }
            Cmd::NewNoteIn(folder) => self.new_note(&folder, window, cx),
            Cmd::NewDrawing(folder) => self.new_drawing(&folder, window, cx),
            Cmd::NewDrawingHere => self.new_drawing(&folder, window, cx),
            Cmd::CreateNamed(name) => self.create_named(&name, false, window, cx),
            Cmd::NewFolder(parent) if self.has_vault() => {
                let path = self.vault().free_path(&parent, "New folder", "");
                match std::fs::create_dir_all(self.vault().root.join(&path)) {
                    Ok(()) => {
                        self.rescan(cx);
                        self.start_rename(path, window, cx);
                    }
                    Err(error) => self.say(format!("Could not create the folder: {error}"), cx),
                }
            }
            Cmd::NewTab if self.has_vault() => {
                if let Some(tab) = self.make_tab(None, window, cx) {
                    self.tabs.push(tab);
                    self.activate(self.tabs.len() - 1, window, cx);
                }
            }
            Cmd::CloseTab => self.close(self.active, window, cx),
            Cmd::NextTab | Cmd::PreviousTab if !self.tabs.is_empty() => {
                let side: Vec<_> = (0..self.tabs.len()).filter(|i| self.tabs[*i].right == self.side()).collect();
                let at = side.iter().position(|i| *i == self.active).unwrap_or(0);
                let by = if cmd == Cmd::NextTab { 1 } else { side.len() - 1 };
                self.activate(side[(at + by) % side.len()], window, cx)
            }
            Cmd::Back => self.step(true, window, cx),
            Cmd::Forward => self.step(false, window, cx),
            Cmd::OpenNote(path) => self.open(&path, false, window, cx),
            Cmd::OpenInNewTab(path) => self.open(&path, true, window, cx),
            Cmd::OpenBeside(path) => self.open_beside(Some(path), window, cx),
            Cmd::Split if self.has_vault() => self.open_beside(self.current_path(), window, cx),
            Cmd::OtherSide => {
                if let Some(index) = self.front(!self.side()) {
                    self.activate(index, window, cx);
                }
            }
            Cmd::OpenOutside(path) => cx.open_with_system(&self.vault().root.join(path)),
            Cmd::OpenVault => {
                let chosen = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("Open vault".into()),
                });
                cx.spawn_in(window, async move |this, cx| {
                    let chosen = chosen.await;
                    this.update_in(cx, |this, window, cx| match chosen {
                        Ok(Ok(Some(paths))) => {
                            if let Some(root) = paths.into_iter().next() {
                                this.open_vault(root, window, cx);
                            }
                        }
                        Ok(Err(error)) => this.say(format!("No folder picker available: {error}"), cx),
                        _ => {}
                    })
                    .ok();
                })
                .detach();
            }
            Cmd::StarterVault => {
                let root = std::env::home_dir().unwrap_or_default().join("Rubsidian Notes");
                match write_starter(&root) {
                    Ok(()) => {
                        self.open_vault(root, window, cx);
                        self.open(Path::new("Welcome.md"), false, window, cx);
                    }
                    Err(error) => self.say(format!("Could not create the vault: {error}"), cx),
                }
            }
            Cmd::QuickOpen if self.has_vault() => self.open_picker(Pick::File, window, cx),
            Cmd::Palette => self.open_picker(Pick::Command, window, cx),
            Cmd::SwitchVault => self.open_picker(Pick::Vault, window, cx),
            Cmd::GoToVault(root) => self.open_vault(root, window, cx),
            Cmd::SearchVault => {
                self.show_left(LeftPane::Search, cx);
                self.search.update(cx, |search, cx| search.select_all(cx));
                window.focus(&self.search.read(cx).focus.clone(), cx);
            }
            Cmd::ToggleLeft => self.left = self.left.is_none().then_some(self.last_left),
            Cmd::ToggleRight => self.right = self.right.is_none().then_some(self.last_right),
            Cmd::ToggleReading => {
                if let Some(tab) = self.tabs.get(self.active).filter(|t| !t.path.as_deref().is_some_and(is_shown)) {
                    tab.body.update(cx, |body, cx| {
                        body.reading = !body.reading;
                        cx.notify();
                    });
                }
            }
            Cmd::Pdf(op) => {
                if let Some(pdf) = self.open_pdf().cloned() {
                    pdf.update(cx, |pdf, cx| pdf.perform(op, cx));
                }
            }
            Cmd::Draw(op) => {
                if let Some(board) = self.open_drawing().cloned() {
                    board.update(cx, |board, cx| board.perform(op, window, cx));
                    self.focus_active(window, cx);
                }
            }
            Cmd::ToggleTheme => {
                self.settings.light = !self.settings.light;
                self.apply_settings(window, cx);
            }
            Cmd::ToggleImageLinks => {
                self.settings.image_wikilinks = Some(!self.image_wikilinks);
                self.apply_settings(window, cx);
                let example = if self.image_wikilinks { "![[image.png]]" } else { "![image](path/image.png)" };
                self.say(format!("Pasted images are now linked as {example}"), cx);
            }
            Cmd::Settings => self.open_settings(window, cx),
            Cmd::Set(option, value) => {
                match &OPTIONS[option].control {
                    Control::Switch(_, set) => set(&mut self.settings, value == 1),
                    Control::Choice(_, _, set) | Control::Number(_, _, set) => set(&mut self.settings, value),
                    Control::Folder(..) => {}
                }
                self.apply_settings(window, cx);
            }
            Cmd::Dismiss if panel => self.focus_active(window, cx),
            Cmd::DailyNote if self.has_vault() => {
                let name = chrono::Local::now().format("%Y-%m-%d").to_string();
                match self.vault().resolve(&name) {
                    Some(path) => self.open(&path, false, window, cx),
                    None => {
                        let folder = &self.settings.daily_folder;
                        let name = if folder.is_empty() { name } else { format!("{folder}/{name}") };
                        self.create_named(&name, false, window, cx)
                    }
                }
            }
            Cmd::Rename(path) => self.start_rename(path, window, cx),
            Cmd::RenameCurrent => {
                if let Some(path) = self.current_path() {
                    self.start_rename(path, window, cx);
                }
            }
            Cmd::Delete(path) => self.delete(&path, window, cx),
            Cmd::DeleteCurrent => {
                if let Some(path) = self.current_path() {
                    self.delete(&path, window, cx);
                }
            }
            Cmd::CopyLink(path) => {
                let vault = self.vault();
                let link = match is_shown(&path) {
                    // A PDF is linked rather than embedded.
                    true => vault.image_link(Path::new(""), &path, true).split_off(is_pdf(&path) as usize),
                    false => format!("[[{}]]", vault.link_text(&path)),
                };
                cx.write_to_clipboard(ClipboardItem::new_string(link));
                self.say("Link copied", cx);
            }
            Cmd::CollapseAll => {
                self.expanded.clear();
                self.rebuild_tree();
            }
            Cmd::Save => self.save_all(cx),
            Cmd::CheckForUpdates => self.check_for_updates(true, cx),
            Cmd::Update => self.update_now(cx),
            Cmd::UpdateLater => {
                if let Some(Offer { release, stage }) = self.offer.take() {
                    if let Stage::Fetching(progress) = stage {
                        progress.stop.store(true, Relaxed);
                        self.update_task = None;
                    }
                    self.settings.update_later = Some((release.version.to_string(), clock() + 7 * DAY));
                }
            }
            Cmd::UpdatePage => {
                if let (Some(offer), Some(updater)) = (&self.offer, &self.updater) {
                    cx.open_url(&updater.page(offer.release.version));
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn zoom(&self) -> f32 {
        self.settings.text_size as f32 / 16.
    }

    /// Stores the settings and brings everything on screen in line with them.
    fn apply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.save();
        self.image_wikilinks = self.settings.image_wikilinks.unwrap_or_else(|| self.vault().prefers_wikilinks());
        let mono = Theme::get(cx).mono.clone();
        cx.set_global(Theme::new(!self.settings.light, mono));
        let zoom = self.zoom();
        for tab in &self.tabs {
            tab.body.update(cx, |body, cx| {
                body.zoom = zoom;
                body.refresh(cx);
            });
            if let Some(board) = &tab.drawing {
                board.update(cx, |board, cx| board.configure(&self.settings, cx));
            }
        }
        window.refresh();
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut fields = Vec::new();
        for (option, setting) in OPTIONS.iter().enumerate() {
            let Control::Folder(empty, get, set) = &setting.control else { continue };
            let (text, set) = (get(&self.settings), *set);
            let field = cx.new(|cx| {
                let mut field = Editor::new(Mode::Field, &text, window, cx);
                field.placeholder = (*empty).into();
                field
            });
            let subscription = cx.subscribe_in(&field, window, move |this, field, event, window, cx| match event {
                Event::Changed => {
                    let text = field.read(cx).text().trim().trim_end_matches('/').to_string();
                    if valid_folder(&text) {
                        set(&mut this.settings, text);
                        this.settings.save();
                    }
                    cx.notify();
                }
                Event::Submit => window.focus(&this.focus, cx),
                Event::Cancel => this.run(Cmd::Dismiss, window, cx),
                _ => {}
            });
            fields.push((option, field, subscription));
        }
        self.panel = Some(Panel { section: OPTIONS[0].section, fields, scroll: ScrollHandle::new() });
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn open_picker(&mut self, kind: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let query = cx.new(|cx| {
            let mut query = Editor::new(Mode::Field, "", window, cx);
            let hint = match kind {
                Pick::File => "Find or create a note",
                Pick::Command => "Run a command",
                Pick::Vault => "Switch to a vault",
            };
            query.placeholder = hint.into();
            query
        });
        let subscription = cx.subscribe_in(&query, window, |this, _, event, window, cx| {
            let Some(picker) = &mut this.picker else { return };
            let count = picker.items.len().max(1);
            match event {
                Event::Changed => {
                    picker.selected = 0;
                    this.filter_picker(cx);
                }
                Event::Next => picker.selected = (picker.selected + 1) % count,
                Event::Previous => picker.selected = (picker.selected + count - 1) % count,
                Event::Submit => {
                    if let Some(item) = picker.items.get(picker.selected) {
                        let cmd = item.cmd.clone();
                        this.run(cmd, window, cx);
                    }
                }
                Event::Cancel => {
                    this.picker = None;
                    this.focus_active(window, cx);
                }
                _ => {}
            }
            if let Some(picker) = &this.picker {
                picker.scroll.scroll_to_item(picker.selected);
            }
            cx.notify();
        });
        window.focus(&query.read(cx).focus.clone(), cx);
        self.picker =
            Some(Picker { kind, query, items: vec![], selected: 0, scroll: ScrollHandle::new(), _subscription: subscription });
        self.filter_picker(cx);
    }

    fn filter_picker(&mut self, cx: &mut Context<Self>) {
        let vault = self.vault();
        let recent = match &self.picker {
            Some(picker) if picker.kind == Pick::Vault => self.settings.recent_vaults(),
            _ => vec![],
        };
        let Some(picker) = &mut self.picker else { return };
        let query = picker.query.read(cx).text().trim().to_string();
        let mut found: Vec<(i32, PickItem)> = Vec::new();
        if picker.kind == Pick::Vault {
            let home = std::env::home_dir().unwrap_or_default();
            // The last one first, so that Enter goes back and forth between two.
            for (i, root) in recent.into_iter().filter(|root| *root != vault.root).enumerate() {
                let label = root.file_name().unwrap_or(root.as_os_str()).to_string_lossy().into_owned();
                let detail = match root.strip_prefix(&home) {
                    Ok(rest) if !home.as_os_str().is_empty() => Path::new("~").join(rest).display().to_string(),
                    _ => root.display().to_string(),
                };
                let score = vault::fuzzy(&query, &label).or_else(|| Some(vault::fuzzy(&query, &detail)? - 500));
                if let Some(score) = score {
                    let score = if query.is_empty() { -(i as i32) } else { score };
                    found.push((score, PickItem { label, detail, cmd: Cmd::GoToVault(root) }));
                }
            }
        } else if picker.kind == Pick::File {
            for path in vault.notes.keys().chain(vault.shown_files()) {
                let label = label(path);
                let folder = path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                let score = vault::fuzzy(&query, &label)
                    .or_else(|| Some(vault::fuzzy(&query, &path.to_string_lossy())? - 500));
                // Other files give way to notes that fit as well.
                let score = score.map(|score| if is_shown(path) { score - 300 } else { score });
                if let Some(score) = score {
                    found.push((score, PickItem { label, detail: folder, cmd: Cmd::OpenNote(path.clone()) }));
                }
            }
        } else {
            for (label, cmd) in COMMANDS {
                if let Some(score) = vault::fuzzy(&query, label) {
                    let detail = shortcut(cmd).unwrap_or_default();
                    let score = if query.is_empty() { 0 } else { score };
                    found.push((score, PickItem { label: label.to_string(), detail, cmd: cmd.clone() }));
                }
            }
        }
        found.sort_by(|a, b| b.0.cmp(&a.0));
        found.truncate(60);
        picker.items = found.into_iter().map(|(_, item)| item).collect();
        let exact = picker.items.iter().any(|item| item.label.eq_ignore_ascii_case(&query));
        if picker.kind == Pick::Vault {
            picker.items.push(PickItem { label: "Open another folder…".into(), detail: String::new(), cmd: Cmd::OpenVault });
        }
        if picker.kind == Pick::File && !query.is_empty() && !exact {
            let label = format!("Create “{query}”");
            picker.items.push(PickItem { label, detail: "New note".into(), cmd: Cmd::CreateNamed(query) });
        }
        cx.notify();
    }

    fn open_menu(&mut self, at: Point<Pixels>, items: MenuItems, cx: &mut Context<Self>) {
        self.menu = Some(Menu { at, items });
        cx.notify();
    }

    /// What a right-click in the note offers.
    fn text_menu(&self, cx: &App) -> MenuItems {
        let Some(tab) = self.tabs.get(self.active) else { return vec![] };
        let body = tab.body.read(cx);
        let mut items = vec![];
        if body.has_selection() {
            items.push(("copy", "Copy", Op::Copy));
        }
        if !body.reading {
            if body.has_selection() {
                items.insert(0, ("scissors", "Cut", Op::Cut));
            }
            items.push(("clipboard", "Paste", Op::Paste));
            if let Some(header) = body.in_table() {
                if !header {
                    items.push(("between-horizontal-start", "Add row above", Op::Table(TableOp::RowAbove)));
                }
                items.extend([
                    ("between-horizontal-start", "Add row below", Op::Table(TableOp::RowBelow)),
                    ("between-vertical-start", "Add column left", Op::Table(TableOp::ColumnLeft)),
                    ("between-vertical-start", "Add column right", Op::Table(TableOp::ColumnRight)),
                ]);
                if !header {
                    items.push(("trash", "Delete row", Op::Table(TableOp::DeleteRow)));
                }
                items.push(("trash", "Delete column", Op::Table(TableOp::DeleteColumn)));
                items.push(("trash", "Delete table", Op::Table(TableOp::Delete)));
            } else {
                if body.has_selection() {
                    items.push(("pen-line", "Bold", Op::Bold));
                    items.push(("code", "Code", Op::Code));
                }
                items.push(("table", "Insert table", Op::InsertTable));
            }
        }
        items.into_iter().map(|(icon, label, op)| (icon, label, Cmd::Editor(op))).collect()
    }

    /// What a right-click in a drawing offers.
    fn drawing_menu(&self, cx: &App) -> MenuItems {
        use board::Op;
        let chosen = self.open_drawing().is_some_and(|board| board.read(cx).has_selection());
        let items: &[(&'static str, &'static str, Op)] = match chosen {
            true => &[
                ("scissors", "Cut", Op::Cut),
                ("copy", "Copy", Op::Copy),
                ("clipboard", "Paste", Op::Paste),
                ("plus", "Duplicate", Op::Duplicate),
                ("between-horizontal-start", "Bring to front", Op::Front),
                ("between-horizontal-start", "Send to back", Op::Back),
                ("trash", "Delete", Op::Delete),
            ],
            false => &[
                ("clipboard", "Paste", Op::Paste),
                ("square", "Select all", Op::SelectAll),
                ("maximize", "Show everything", Op::Fit),
            ],
        };
        items.iter().map(|(icon, label, op)| (*icon, *label, Cmd::Draw(*op))).collect()
    }

    fn note_menu(path: &Path) -> MenuItems {
        let path = path.to_path_buf();
        let mut items = vec![
            ("plus", "Open in new tab", Cmd::OpenInNewTab(path.clone())),
            ("columns-2", "Open to the side", Cmd::OpenBeside(path.clone())),
            ("link", "Copy link", Cmd::CopyLink(path.clone())),
            ("pencil", "Rename", Cmd::Rename(path.clone())),
            ("trash", "Delete", Cmd::Delete(path.clone())),
        ];
        if is_shown(&path) {
            items.insert(1, ("folder-open", "Open in another app", Cmd::OpenOutside(path)));
        }
        items
    }

    fn folder_menu(path: &Path) -> MenuItems {
        let path = path.to_path_buf();
        let mut items = vec![
            ("square-pen", "New note here", Cmd::NewNoteIn(path.clone())),
            ("shapes", "New drawing here", Cmd::NewDrawing(path.clone())),
            ("folder-plus", "New folder here", Cmd::NewFolder(path.clone())),
        ];
        if !path.as_os_str().is_empty() {
            items.push(("pencil", "Rename", Cmd::Rename(path.clone())));
            items.push(("trash", "Delete", Cmd::Delete(path)));
        }
        items
    }

    // ---- rendering --------------------------------------------------------

    fn button(&self, name: &'static str, label: &'static str, on: bool, cmd: Cmd, cx: &Context<Self>) -> Stateful<Div> {
        let theme = Theme::get(cx);
        let label = match shortcut(&cmd) {
            Some(keys) => format!("{label}  {keys}"),
            None => label.to_string(),
        };
        div()
            .id(SharedString::from(format!("{name}-{label}")))
            .size(px(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .hover(|d| d.bg(theme.hover))
            .active(|d| d.bg(theme.active))
            .when(on, |d| d.bg(theme.active))
            .child(icon(name, 17., if on { theme.text } else { theme.muted }))
            .tooltip(tip(label))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| this.run(cmd.clone(), window, cx)))
    }

    /// Makes an empty stretch of the top strip move the window.
    fn drag_area(d: Div) -> Div {
        d.window_control_area(WindowControlArea::Drag).on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
    }

    fn render_ribbon(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        div()
            .w(px(44.))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .pb_2()
            .bg(theme.chrome)
            .border_r_1()
            .border_color(theme.border)
            .child(
                Self::drag_area(div()).w_full().h(px(40.)).flex_none().flex().items_center().justify_center().child(
                    self.button("panel-left", "Left sidebar", false, Cmd::ToggleLeft, cx),
                ),
            )
            .child(self.button("file", "Open a note", false, Cmd::QuickOpen, cx))
            .child(self.button("calendar-days", "Today's daily note", false, Cmd::DailyNote, cx))
            .child(self.button("shapes", "New drawing", false, Cmd::NewDrawingHere, cx))
            .child(self.button("terminal", "Commands", false, Cmd::Palette, cx))
            .child(div().flex_1())
            .child(self.button("folder-input", "Switch vault", false, Cmd::SwitchVault, cx))
            .child(self.button("settings", "Settings", self.panel.is_some(), Cmd::Settings, cx))
            .child(self.button(if theme.dark { "sun" } else { "moon" }, "Light or dark", false, Cmd::ToggleTheme, cx))
    }

    fn pane_tab(
        &self,
        name: &'static str,
        label: &'static str,
        on: bool,
        cx: &Context<Self>,
        pick: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let theme = Theme::get(cx);
        div()
            .id(label)
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .hover(|d| d.bg(theme.hover))
            .when(on, |d| d.bg(theme.active))
            .child(icon(name, 17., if on { theme.accent } else { theme.muted }))
            .tooltip(tip(label))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                pick(this, window, cx);
                cx.notify();
            }))
    }

    fn render_left(&self, pane: LeftPane, cx: &Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let header = Self::drag_area(div())
            .h(px(40.))
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .bg(theme.chrome)
            .border_b_1()
            .border_color(theme.border)
            .child(self.pane_tab("files", "Files", pane == LeftPane::Files, cx, |this, _, cx| {
                this.show_left(LeftPane::Files, cx)
            }))
            .child(self.pane_tab("search", "Search", pane == LeftPane::Search, cx, |this, window, cx| {
                this.run(Cmd::SearchVault, window, cx)
            }));
        let here = self.current_path().and_then(|p| Some(p.parent()?.to_path_buf())).unwrap_or_default();
        div()
            .relative()
            .w(px(self.shown.0))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.panel)
            .border_r_1()
            .border_color(theme.border)
            .child(header)
            .map(|d| match pane {
                LeftPane::Files => d
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .h(px(38.))
                            .pl_4()
                            .pr_2()
                            .child(
                                div()
                                    .id("vault-name")
                                    .flex_1()
                                    .truncate()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted)
                                    .hover(|d| d.text_color(theme.text))
                                    .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::SwitchVault, window, cx)))
                                    .child(self.vault().name()),
                            )
                            .child(self.button("square-pen", "New note", false, Cmd::NewNote, cx))
                            .child(self.button("folder-plus", "New folder", false, Cmd::NewFolder(here), cx))
                            .child(self.button("chevrons-down-up", "Collapse all", false, Cmd::CollapseAll, cx)),
                    )
                    .child(self.render_tree(cx)),
                LeftPane::Search => d
                    .child(
                        div()
                            .m_2()
                            .px_2()
                            .h(px(32.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_2()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.bg)
                            .child(icon("search", 14., theme.faint))
                            .child(div().flex_1().min_w_0().line_height(px(20.)).child(self.search.clone())),
                    )
                    .child(self.render_mentions(&self.results, 0, cx).map(|d| {
                        let empty = self.results.is_empty() && !self.search.read(cx).text().trim().is_empty();
                        d.when(empty, |d| d.child(hint("No notes match", theme)))
                    })),
            })
            .child(self.edge(DraggedEdge::Left, cx))
    }

    fn edge(&self, side: DraggedEdge, cx: &Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        div()
            .id(match side {
                DraggedEdge::Left => "left-edge",
                DraggedEdge::Right => "right-edge",
                DraggedEdge::Middle => "middle-edge",
            })
            .absolute()
            .top_0()
            .h_full()
            .w(px(6.))
            .map(|d| if side == DraggedEdge::Left { d.right(px(-3.)) } else { d.left(px(-3.)) })
            .cursor(CursorStyle::ResizeLeftRight)
            .hover(|d| d.bg(theme.accent_soft))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_drag(side, |_, _, _, cx| cx.new(|_| Label("".into())))
    }

    fn render_tree(&self, cx: &Context<Self>) -> impl IntoElement {
        let rows = uniform_list(
            "tree",
            self.tree.len(),
            cx.processor(|this, range: Range<usize>, _, cx| range.map(|i| this.render_tree_row(i, cx)).collect()),
        )
        .track_scroll(&self.tree_scroll)
        .size_full()
        .px_2();
        let handle = self.tree_scroll.0.borrow().base_handle.clone();
        div()
            .id("tree-area")
            .relative()
            .flex_1()
            .min_h_0()
            .on_mouse_down(MouseButton::Right, cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.open_menu(event.position, Self::folder_menu(Path::new("")), cx)
            }))
            .on_drop(cx.listener(|this, dragged: &DraggedPath, window, cx| {
                this.drop_into(&dragged.0, Path::new(""), window, cx)
            }))
            .child(rows)
            .child(scrollbar(handle, self.grabs[0].clone()))
    }

    fn drop_into(&mut self, path: &Path, folder: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let to = folder.join(path.file_name().unwrap_or_default());
        self.relocate(path, &to, window, cx);
    }

    fn render_tree_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::get(cx).clone();
        let TreeRow { path, folder, depth } = &self.tree[index];
        let (folder, depth) = (*folder, *depth);
        let current = !folder && self.current_path().as_ref() == Some(path);
        let open = folder && self.expanded.contains(path);
        let mark = match () {
            _ if folder => None,
            _ if is_picture(path) => Some("image"),
            _ if is_pdf(path) => Some("file"),
            _ if is_drawing(path) => Some("shapes"),
            _ => None,
        };
        let name = if folder { path.file_name().unwrap_or_default().to_string_lossy().into_owned() } else { label(path) };
        let renaming = self.renaming.as_ref().filter(|r| r.path == *path).map(|r| r.input.clone());
        let shown = match &renaming {
            Some(input) => div()
                .flex_1()
                .min_w_0()
                .px_1()
                .rounded_sm()
                .border_1()
                .border_color(theme.accent)
                .bg(theme.bg)
                .text_color(theme.text)
                .child(input.clone()),
            None => div().flex_1().min_w_0().truncate().child(name.clone()),
        };
        let menu = if folder { Self::folder_menu(path) } else { Self::note_menu(path) };
        let home = if folder { path.clone() } else { path.parent().unwrap_or(Path::new("")).to_path_buf() };
        let (clicked, middle) = (path.clone(), path.clone());
        div()
            .id(index)
            .w_full()
            .h(px(28.))
            .flex()
            .items_center()
            .gap_1()
            .pr_2()
            .rounded_md()
            .text_size(px(13.5))
            .line_height(px(20.))
            .text_color(if current { theme.text } else { theme.muted })
            .when(current, |d| d.bg(theme.accent_soft))
            .hover(|d| if current { d } else { d.bg(theme.hover).text_color(theme.text) })
            .children((0..depth).map(|_| {
                div().w(px(16.)).h_full().flex_none().pl(px(11.)).child(div().w(px(1.)).h_full().bg(theme.border))
            }))
            .child(div().w(px(20.)).flex_none().flex().justify_center().when(folder, |d| {
                d.child(icon(if open { "chevron-down" } else { "chevron-right" }, 14., theme.faint))
            }).children(mark.map(|mark| icon(mark, 13., theme.faint))))
            .child(shown)
            .when(renaming.is_none(), |d| {
                d.on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    if folder {
                        if !this.expanded.remove(&clicked) {
                            this.expanded.insert(clicked.clone());
                        }
                        this.rebuild_tree();
                        cx.notify();
                    } else {
                        this.open(&clicked, event.modifiers().secondary(cx), window, cx);
                    }
                }))
                .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, window, cx| {
                    if !folder {
                        this.open(&middle, true, window, cx);
                    }
                }))
                .on_drag(DraggedPath(path.clone()), move |_, _, _, cx| cx.new(|_| Label(name.clone().into())))
            })
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.open_menu(event.position, menu.clone(), cx);
            }))
            .when(folder, |d| d.drag_over::<DraggedPath>(move |d, _, _, _| d.bg(theme.accent_soft)))
            .on_drop(cx.listener(move |this, dragged: &DraggedPath, window, cx| {
                cx.stop_propagation();
                this.drop_into(&dragged.0, &home, window, cx);
            }))
            .into_any_element()
    }

    /// Search results and backlinks: snippets grouped by note.
    fn render_mentions(&self, mentions: &[Mention], slot: usize, cx: &Context<Self>) -> Div {
        let theme = Theme::get(cx);
        let mut list = div()
            .id(("mentions", slot))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.side_scroll[slot])
            .px_2()
            .pb_8()
            .flex()
            .flex_col();
        let mut previous: Option<&Path> = None;
        for (i, mention) in mentions.iter().enumerate() {
            let (path, offset) = (mention.path.clone(), mention.offset);
            let go = cx.listener(move |this, _: &ClickEvent, window, cx| this.open_at(&path, offset, window, cx));
            if previous != Some(&mention.path) {
                let count = mentions[i..].iter().take_while(|m| m.path == mention.path).count();
                list = list.child(
                    div()
                        .id(("note", i))
                        .flex_none()
                        .mt_2()
                        .px_2()
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .rounded_md()
                        .text_size(px(13.5))
                        .text_color(theme.text)
                        .hover(|d| d.bg(theme.hover))
                        .child(div().flex_1().min_w_0().truncate().child(stem(&mention.path)))
                        .child(div().text_size(px(11.)).text_color(theme.faint).child(count.to_string()))
                        .on_click({
                            let path = mention.path.clone();
                            cx.listener(move |this, _, window, cx| this.open(&path, false, window, cx))
                        }),
                );
                previous = Some(&mention.path);
            }
            if mention.snippet.is_empty() {
                continue;
            }
            let mark = HighlightStyle {
                background_color: Some(theme.highlight),
                color: Some(theme.text),
                ..Default::default()
            };
            list = list.child(
                div()
                    .id(("hit", i))
                    .flex_none()
                    .mt_1()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg)
                    .text_size(px(12.5))
                    .line_height(px(18.))
                    .text_color(theme.muted)
                    .hover(|d| d.border_color(theme.faint))
                    .child(StyledText::new(mention.snippet.clone()).with_highlights([(mention.hit.clone(), mark)]))
                    .on_click(go),
            );
        }
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(list)
            .when(!mentions.is_empty(), |d| {
                d.child(scrollbar(self.side_scroll[slot].clone(), self.grabs[slot + 1].clone()))
            })
    }

    fn render_right(&self, pane: RightPane, client: bool, cx: &Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let pick = |pane| {
            move |this: &mut Self, _: &mut Window, _: &mut Context<Self>| {
                this.right = Some(pane);
                this.last_right = pane;
            }
        };
        let count = self.backlinks.len();
        let what = match self.current_path() {
            Some(path) if is_picture(&path) => "picture",
            Some(path) if is_pdf(&path) => "PDF",
            Some(path) if is_drawing(&path) => "drawing",
            _ => "note",
        };
        let title = match pane {
            RightPane::Backlinks if count == 1 => format!("1 link to this {what}"),
            RightPane::Backlinks => format!("{count} links to this {what}"),
            RightPane::Outline => "Outline".to_string(),
        };
        let shallowest = self.outline.iter().map(|(_, level, _)| *level).min().unwrap_or(1);
        div()
            .relative()
            .w(px(self.shown.1))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.panel)
            .border_l_1()
            .border_color(theme.border)
            .child(
                Self::drag_area(div())
                    .h(px(40.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .bg(theme.chrome)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(self.pane_tab("link", "Backlinks", pane == RightPane::Backlinks, cx, pick(RightPane::Backlinks)))
                    .child(self.pane_tab("list", "Outline", pane == RightPane::Outline, cx, pick(RightPane::Outline)))
                    .child(div().flex_1())
                    .child(self.button("panel-right", "Right sidebar", false, Cmd::ToggleRight, cx))
                    .when(client, |d| d.child(self.window_buttons(cx))),
            )
            .child(
                div()
                    .px_4()
                    .pt_3()
                    .pb_1()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted)
                    .child(title),
            )
            .child(match pane {
                RightPane::Backlinks => self.render_mentions(&self.backlinks, 1, cx),
                RightPane::Outline => div().flex_1().min_h_0().child(
                    div()
                        .id("outline")
                        .size_full()
                        .overflow_y_scroll()
                        .px_2()
                        .pb_8()
                        .when(self.outline.is_empty(), |d| d.child(hint("Headings will show up here", theme)))
                        .children(self.outline.iter().map(|(line, level, title)| {
                            let line = *line;
                            div()
                                .id(("heading", line))
                                .h(px(27.))
                                .flex()
                                .items_center()
                                .pr_2()
                                .pl(px(8. + (level - shallowest) as f32 * 16.))
                                .rounded_md()
                                .text_size(px(13.5))
                                .text_color(theme.muted)
                                .hover(|d| d.bg(theme.hover).text_color(theme.text))
                                .child(div().truncate().child(title.clone()))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if let Some(tab) = this.tabs.get(this.active) {
                                        tab.body.update(cx, |body, cx| body.jump_to_line(line, cx));
                                        this.focus_active(window, cx);
                                    }
                                }))
                        })),
                ),
            })
            .child(self.edge(DraggedEdge::Right, cx))
    }

    fn window_buttons(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let button = |name: &'static str, danger: bool| {
            div()
                .id(SharedString::from(format!("window-{name}")))
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .hover(|d| d.bg(if danger { theme.danger.opacity(0.35) } else { theme.hover }))
                .child(icon(name, if name == "square" { 13. } else { 16. }, theme.muted))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        div()
            .flex()
            .flex_none()
            .ml_1()
            .child(button("minus", false).on_click(|_, window, _| window.minimize_window()))
            .child(button("square", false).on_click(|_, window, _| window.zoom_window()))
            .child(button("x", true).on_click(cx.listener(|this, _, _, cx| {
                this.save_all(cx);
                if !this.tabs.iter().any(|t| t.dirty) {
                    cx.quit();
                }
            })))
    }

    /// One side of the notes: its tabs and what is open in front.
    fn render_side(&self, right: bool, client: bool, cx: &Context<Self>) -> Stateful<Div> {
        let theme = Theme::get(cx);
        let split = self.is_split();
        let content = match self.front(right).map(|index| &self.tabs[index]) {
            Some(tab) if tab.path.is_some() => {
                let path = tab.path.as_deref().unwrap();
                match &tab.pdf {
                    _ if tab.drawing.is_some() => self.render_drawing(tab, path, cx),
                    Some(pdf) => self.render_pdf(tab, path, pdf, cx),
                    None if is_picture(path) => self.render_picture(tab, path, cx),
                    None => self.render_note(tab, path, cx),
                }
                .into_any_element()
            }
            _ => self.render_blank(cx).into_any_element(),
        };
        // While a tab is dragged: where it can go.
        let zone = |to: bool| {
            let accent = theme.accent_soft;
            div()
                .id("zone")
                .absolute()
                .bottom_0()
                .right_0()
                .map(|d| if split { d.top_0().left_0() } else { d.top(px(40.)).w(relative(0.5)) })
                .drag_over::<DraggedTab>(move |d, dragged, _, _| if dragged.right != to { d.bg(accent) } else { d })
                .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                    this.move_tab(dragged.id, to, window, cx)
                }))
        };
        div()
            .id(if right { "right-side" } else { "left-side" })
            .relative()
            .h_full()
            .min_w_0()
            .flex()
            .flex_col()
            .capture_any_mouse_down(cx.listener(move |this, _, window, cx| this.enter_side(right, window, cx)))
            .child(self.render_tabs(right, client, cx))
            .child(content)
            .when(cx.has_active_drag(), |d| d.child(zone(right || !split)))
    }

    fn render_tabs(&self, right: bool, client: bool, cx: &Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let front = self.front(right);
        let (split, used) = (self.is_split(), right == self.side());
        // The one at the edge of the window has what belongs there.
        let last = right || !split;
        div()
            .h(px(40.))
            .flex_none()
            .flex()
            .items_end()
            .pl_2()
            .bg(theme.chrome)
            .border_b_1()
            .border_color(theme.border)
            .children(self.tabs.iter().enumerate().filter(|(_, tab)| tab.right == right).map(|(i, tab)| {
                let on = Some(i) == front;
                let name = tab.path.as_deref().map(label).unwrap_or("New tab".into());
                div()
                    .id(("tab", tab.id))
                    .group("tab")
                    .h(px(34.))
                    .min_w(px(60.))
                    .max_w(px(200.))
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl_3()
                    .pr_1()
                    .mb(px(-1.))
                    .rounded_t_lg()
                    .border_1()
                    .border_b_0()
                    .text_size(px(13.))
                    .map(|d| match on {
                        true => d
                            .bg(theme.bg)
                            .border_color(theme.border)
                            .text_color(if used { theme.text } else { theme.muted }),
                        false => d
                            .border_color(transparent_black())
                            .text_color(theme.muted)
                            .hover(|d| d.bg(theme.hover)),
                    })
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .on_drag(DraggedTab { id: tab.id, right }, move |_, _, _, cx| {
                        cx.new(|_| Label(name.clone().into()))
                    })
                    .child(
                        div()
                            .id("close")
                            .size(px(20.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .when(!on, |d| d.invisible().group_hover("tab", |d| d.visible()))
                            .hover(|d| d.bg(theme.active))
                            .child(icon("x", 13., theme.muted))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close(i, window, cx)
                            })),
                    )
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                        this.activate(i, window, cx)
                    }))
                    .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, window, cx| {
                        this.close(i, window, cx)
                    }))
            }))
            .child(
                div().h_full().flex().items_center().px_1().child(self.button("plus", "New tab", false, Cmd::NewTab, cx)),
            )
            .child(
                Self::drag_area(div()).flex_1().min_w(px(40.)).h_full().flex().items_center().justify_end().pr_2().when(
                    !split && self.has_vault(),
                    |d| d.child(self.button("columns-2", "Split", false, Cmd::Split, cx)),
                ).when(
                    last && self.right.is_none(),
                    |d| {
                        d.child(self.button("panel-right", "Right sidebar", false, Cmd::ToggleRight, cx))
                            .when(client, |d| d.child(self.window_buttons(cx)))
                    },
                ),
            )
    }

    /// The line above a note or picture: where it is and what can be done with it.
    fn render_header(&self, tab: &Tab, path: &Path, view: Vec<Stateful<Div>>, menu: MenuItems, cx: &Context<Self>) -> Div {
        let theme = Theme::get(cx);
        let nav = |name, label, cmd, usable: bool| self.button(name, label, false, cmd, cx).when(!usable, |d| d.opacity(0.4));
        let folder = path.parent().map(|p| p.to_string_lossy().replace('/', " / ")).filter(|p| !p.is_empty());
        div()
            .h(px(40.))
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .child(nav("arrow-left", "Back", Cmd::Back, !tab.back.is_empty()))
            .child(nav("arrow-right", "Forward", Cmd::Forward, !tab.forward.is_empty()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .justify_center()
                    .text_size(px(13.))
                    .text_color(theme.faint)
                    .children(folder.map(|f| div().truncate().child(format!("{f} / "))))
                    .child(div().truncate().text_color(theme.muted).child(label(path))),
            )
            .children(view)
            .child(
                self.pane_tab("ellipsis-vertical", "More", false, cx, move |this, window, _| {
                    let at = window.mouse_position();
                    this.menu = Some(Menu { at, items: menu.clone() });
                }),
            )
    }

    /// Whether the counts and links we know are about this tab.
    fn is_used(&self, tab: &Tab) -> bool {
        self.tabs.get(self.active).is_some_and(|t| t.id == tab.id)
    }

    /// The strip in the corner that sums up what is open.
    fn render_status(facts: Vec<String>, theme: &Theme) -> Div {
        div()
            .absolute()
            .bottom_0()
            .right_0()
            .h(px(26.))
            .px_3()
            .flex()
            .items_center()
            .gap_4()
            .rounded_tl_lg()
            .border_t_1()
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.panel)
            .text_size(px(12.))
            .text_color(theme.muted)
            .when(facts.is_empty(), |d| d.invisible())
            .children(facts)
    }

    fn render_pdf(&self, tab: &Tab, path: &Path, view: &Entity<PdfView>, cx: &Context<Self>) -> Div {
        let pdf = view.read(cx);
        let links = self.backlinks.len();
        let mut facts = vec![];
        if self.is_used(tab) {
            facts.push(format!("{links} backlink{}", if links == 1 { "" } else { "s" }));
        }
        if let Some(scale) = pdf.scale() {
            facts.push(format!("{:.0}%", scale * 100.));
            facts.push(format!("Page {} of {}", pdf.current_page() + 1, pdf.page_count()));
        }
        let tools = vec![
            self.button("minus", "Zoom out", false, Cmd::Pdf(pdf::Op::ZoomOut), cx),
            self.button("plus", "Zoom in", false, Cmd::Pdf(pdf::Op::ZoomIn), cx),
        ];
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.render_header(tab, path, tools, Self::note_menu(path), cx))
            .child(div().flex_1().min_h_0().child(view.clone()))
            .child(Self::render_status(facts, Theme::get(cx)))
    }

    fn render_drawing(&self, tab: &Tab, path: &Path, cx: &Context<Self>) -> Div {
        let Some(view) = &tab.drawing else { return div() };
        let (count, zoom, links) = (view.read(cx).count(), view.read(cx).zoom(), self.backlinks.len());
        let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
        let mut facts = vec![];
        if self.is_used(tab) {
            facts.push(plural(links, "backlink"));
        }
        facts.push(plural(count, "object"));
        facts.push(format!("{:.0}%", zoom * 100.));
        let tool = |name, label, op| self.button(name, label, false, Cmd::Draw(op), cx);
        let tools = vec![
            tool("undo", "Undo", board::Op::Undo),
            tool("redo", "Redo", board::Op::Redo),
            tool("minus", "Zoom out", board::Op::ZoomOut),
            tool("plus", "Zoom in", board::Op::ZoomIn),
            tool("maximize", "Show everything", board::Op::Fit),
        ];
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.render_header(tab, path, tools, Self::note_menu(path), cx))
            .child(div().flex_1().min_h_0().child(view.clone()))
            .child(Self::render_status(facts, Theme::get(cx)))
    }

    fn render_picture(&self, tab: &Tab, path: &Path, cx: &Context<Self>) -> Div {
        let theme = Theme::get(cx);
        let faint = theme.faint;
        let links = self.backlinks.len();
        let mut facts = vec![];
        if self.is_used(tab) {
            facts.push(format!("{links} backlink{}", if links == 1 { "" } else { "s" }));
        }
        if let Some((width, height, bytes)) = self.picture.filter(|_| self.is_used(tab)) {
            facts.push(format!("{width} × {height}"));
            facts.push(match bytes {
                0..1_000 => format!("{bytes} B"),
                1_000..1_000_000 => format!("{} KB", bytes / 1_000),
                _ => format!("{:.1} MB", bytes as f64 / 1e6),
            });
        }
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.render_header(tab, path, vec![], Self::note_menu(path), cx))
            .child(
                div().flex_1().min_h_0().px(px(24.)).pt(px(8.)).pb(px(40.)).child(
                    // Shrunk to fit, never blown up.
                    img(self.vault().root.join(path))
                        .id(("picture", tab.id))
                        .size_full()
                        .object_fit(ObjectFit::ScaleDown)
                        .with_fallback(move || {
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(14.))
                                .text_color(faint)
                                .child("This picture cannot be shown")
                                .into_any_element()
                        }),
                ),
            )
            .child(Self::render_status(facts, theme))
    }

    fn render_note(&self, tab: &Tab, path: &Path, cx: &Context<Self>) -> Div {
        let theme = Theme::get(cx);
        let body = tab.body.read(cx);
        let (reading, scroll, grab) = (body.reading, body.scroll.clone(), body.grab.clone());
        let mut menu = Self::note_menu(path);
        let mark = if self.image_wikilinks { "check" } else { "square" };
        menu.insert(4, (mark, "Wikilinks for images", Cmd::ToggleImageLinks));
        let view = if reading {
            self.button("pen-line", "Edit", false, Cmd::ToggleReading, cx)
        } else {
            self.button("book-open", "Read", false, Cmd::ToggleReading, cx)
        };
        let (words, chars) = self.stats;
        let links = self.backlinks.len();
        let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
        let facts = match self.is_used(tab) {
            true => vec![plural(links, "backlink"), plural(words, "word"), plural(chars, "character")],
            false => vec![],
        };
        let editor = tab.body.clone();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.render_header(tab, path, vec![view], menu, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id(("note", tab.id))
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&scroll)
                            .cursor(CursorStyle::IBeam)
                            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                                // The empty space around the text belongs to the text.
                                editor.update(cx, |editor, cx| editor.press_around(event, window, cx));
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .mx_auto()
                                    .w_full()
                                    .when(self.settings.narrow, |d| d.max_w(px(780.).max(px(700. * self.zoom() + 80.))))
                                    .px(px(40.))
                                    .pt(px(28.))
                                    .pb(px(220.))
                                    .child(
                                        div()
                                            .mb_4()
                                            .text_size(px(30.))
                                            .line_height(px(40.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(tab.title.clone()),
                                    )
                                    .child(tab.body.clone()),
                            ),
                    )
                    .child(scrollbar(scroll.clone(), grab)),
            )
            .child(Self::render_status(facts, theme))
    }

    fn render_blank(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let known = self.has_vault();
        let row = |name: &'static str, label: &'static str, cmd: Cmd| {
            div()
                .id(label)
                .w(px(280.))
                .h(px(36.))
                .px_3()
                .flex()
                .items_center()
                .gap_3()
                .rounded_md()
                .text_color(theme.text)
                .hover(|d| d.bg(theme.hover))
                .child(icon(name, 16., theme.accent))
                .child(div().flex_1().child(label))
                .children(shortcut(&cmd).map(|k| div().text_size(px(12.)).text_color(theme.faint).child(k)))
                .on_click(cx.listener(move |this, _, window, cx| this.run(cmd.clone(), window, cx)))
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .text_size(px(14.))
            .child(img("logo.png").size(px(88.)))
            .child(
                div().mt_3().mb_4().text_color(theme.muted).child(if known {
                    "Pick a note on the left, or start one"
                } else {
                    "A vault is a folder of Markdown notes"
                }),
            )
            .map(|d| match known {
                true => d
                    .child(row("square-pen", "Create a note", Cmd::NewNote))
                    .child(row("search", "Open a note", Cmd::QuickOpen))
                    .child(row("calendar-days", "Today's note", Cmd::DailyNote)),
                false => d
                    .child(row("folder-open", "Open a folder", Cmd::OpenVault))
                    .child(row("folder-input", "Open a recent vault", Cmd::SwitchVault))
                    .child(row("lightbulb", "Create a starter vault", Cmd::StarterVault)),
            })
    }

    fn render_picker(&self, picker: &Picker, cx: &Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        div()
            .id("picker-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .bg(theme.shadow.opacity(0.35))
            .flex()
            .justify_center()
            .items_start()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                this.picker = None;
                this.focus_active(window, cx);
                window.prevent_default();
            }))
            .child(
                div()
                    .id("picker")
                    .occlude()
                    .mt(px(90.))
                    .w(px(600.))
                    .max_h(px(440.))
                    .flex()
                    .flex_col()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.raised)
                    .shadow(vec![popup_shadow(theme)])
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex_none()
                            .px_4()
                            .py_3()
                            .border_b_1()
                            .border_color(theme.border)
                            .text_size(px(16.))
                            .line_height(px(24.))
                            .child(picker.query.clone()),
                    )
                    .child(
                        div()
                            .id("picker-items")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&picker.scroll)
                            .p_2()
                            .text_size(px(14.))
                            .children(picker.items.iter().enumerate().map(|(i, item)| {
                                let cmd = item.cmd.clone();
                                div()
                                    .id(i)
                                    .h(px(34.))
                                    .px_3()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .rounded_md()
                                    .when(i == picker.selected, |d| d.bg(theme.accent_soft))
                                    .hover(|d| d.bg(theme.hover))
                                    .child(div().flex_1().min_w_0().truncate().child(item.label.clone()))
                                    .child(
                                        div()
                                            .max_w(relative(0.6))
                                            .truncate()
                                            .text_size(px(12.))
                                            .text_color(theme.faint)
                                            .child(item.detail.clone()),
                                    )
                                    .on_click(cx.listener(move |this, _, window, cx| this.run(cmd.clone(), window, cx)))
                            })),
                    ),
            )
    }

    fn render_settings(&self, panel: &Panel, cx: &Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let mut sections: Vec<&'static str> = OPTIONS.iter().map(|o| o.section).collect();
        sections.dedup();
        let rows = OPTIONS.iter().enumerate().filter(|(_, o)| o.section == panel.section && (o.shown)(&self.settings));
        div()
            .id("settings-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .bg(theme.shadow.opacity(0.35))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                this.run(Cmd::Dismiss, window, cx);
                window.prevent_default();
            }))
            .child(
                div()
                    .id("settings")
                    .occlude()
                    .w(relative(0.92))
                    .max_w(px(780.))
                    .h(relative(0.85))
                    .max_h(px(560.))
                    .flex()
                    .overflow_hidden()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.raised)
                    .shadow(vec![popup_shadow(theme)])
                    // A click beside a field leaves it.
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                        window.focus(&this.focus, cx);
                        cx.stop_propagation();
                    }))
                    .child(
                        div()
                            .w(px(170.))
                            .flex_none()
                            .p_3()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .bg(theme.panel)
                            .border_r_1()
                            .border_color(theme.border)
                            .child(div().px_2().pb_2().font_weight(FontWeight::SEMIBOLD).child("Settings"))
                            .children(sections.into_iter().map(|section| {
                                let on = section == panel.section;
                                div()
                                    .id(section)
                                    .h(px(32.))
                                    .px_2()
                                    .flex()
                                    .items_center()
                                    .rounded_md()
                                    .text_color(if on { theme.text } else { theme.muted })
                                    .when(on, |d| d.bg(theme.accent_soft))
                                    .hover(|d| d.bg(theme.hover))
                                    .child(section)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(panel) = &mut this.panel {
                                            panel.section = section;
                                            panel.scroll = ScrollHandle::new();
                                        }
                                        cx.notify();
                                    }))
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex_none()
                                    .pl_6()
                                    .pr_3()
                                    .pt_3()
                                    .pb_1()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(panel.section)
                                    .child(self.button("x", "Close", false, Cmd::Dismiss, cx)),
                            )
                            .child(
                                div()
                                    .id("settings-rows")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .track_scroll(&panel.scroll)
                                    .px_6()
                                    .pb_4()
                                    .children(rows.map(|(i, setting)| {
                                        div()
                                            .py_3()
                                            .flex()
                                            .items_center()
                                            .gap_4()
                                            .border_b_1()
                                            .border_color(theme.border)
                                            .child(
                                                div().flex_1().min_w_0().child(setting.title).when(
                                                    !setting.help.is_empty(),
                                                    |d| {
                                                        let help = div().text_size(px(12.5)).text_color(theme.muted);
                                                        d.child(help.child(setting.help))
                                                    },
                                                ),
                                            )
                                            .child(self.render_control(i, panel, cx))
                                    })),
                            ),
                    ),
            )
    }

    fn render_control(&self, option: usize, panel: &Panel, cx: &Context<Self>) -> AnyElement {
        let theme = Theme::get(cx);
        let frame = || {
            div().h(px(30.)).flex_none().flex().items_center().rounded_md().border_1().border_color(theme.border).bg(theme.bg)
        };
        match &OPTIONS[option].control {
            Control::Switch(get, _) => {
                let on = get(&self.settings);
                div()
                    .id(("switch", option))
                    .w(px(38.))
                    .h(px(22.))
                    .flex_none()
                    .p(px(3.))
                    .flex()
                    .when(on, |d| d.justify_end())
                    .rounded_full()
                    .bg(if on { theme.accent } else { theme.faint })
                    .child(div().size(px(16.)).rounded_full().bg(theme.on_accent))
                    .on_click(cx.listener(move |this, _, window, cx| this.run(Cmd::Set(option, !on as usize), window, cx)))
                    .into_any_element()
            }
            Control::Choice(labels, get, _) => {
                let (labels, chosen) = (*labels, get(&self.settings));
                frame()
                    .id(("choice", option))
                    .pl_3()
                    .pr_2()
                    .gap_2()
                    .hover(|d| d.bg(theme.hover))
                    .child(labels[chosen])
                    .child(icon("chevron-down", 14., theme.muted))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        let item = |(i, label): (usize, &&'static str)| {
                            (if i == chosen { "check" } else { "" }, *label, Cmd::Set(option, i))
                        };
                        this.open_menu(event.position(), labels.iter().enumerate().map(item).collect(), cx);
                    }))
                    .into_any_element()
            }
            Control::Number(range, get, _) => {
                let value = get(&self.settings);
                let step = |name: &'static str, to: usize| {
                    let usable = range.contains(&to);
                    div()
                        .id((name, option))
                        .size(px(28.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(!usable, |d| d.opacity(0.3))
                        .hover(|d| d.bg(theme.hover))
                        .child(icon(name, 14., theme.muted))
                        .when(usable, |d| {
                            d.on_click(cx.listener(move |this, _, window, cx| this.run(Cmd::Set(option, to), window, cx)))
                        })
                };
                frame()
                    .child(step("minus", value - 1))
                    .child(div().w(px(32.)).flex().justify_center().child(value.to_string()))
                    .child(step("plus", value + 1))
                    .into_any_element()
            }
            Control::Folder(..) => {
                let Some((_, field, _)) = panel.fields.iter().find(|(i, ..)| *i == option) else {
                    return div().into_any_element();
                };
                let valid = valid_folder(field.read(cx).text().trim().trim_end_matches('/'));
                div()
                    .flex_none()
                    .child(
                        frame()
                            .w(px(230.))
                            .px_2()
                            .when(!valid, |d| d.border_color(theme.danger))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(div().flex_1().min_w_0().child(field.clone())),
                    )
                    .when(!valid, |d| {
                        let note = div().pt_1().text_size(px(12.)).text_color(theme.danger);
                        d.child(note.child("Not a folder name that works"))
                    })
                    .into_any_element()
            }
        }
    }

    fn render_menu(&self, menu: &Menu, cx: &Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        deferred(
            anchored().position(menu.at).snap_to_window_with_margin(px(8.)).child(
                div()
                    .occlude()
                    .min_w(px(190.))
                    .p_1()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.raised)
                    .shadow(vec![popup_shadow(theme)])
                    .text_size(px(13.5))
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.menu = None;
                        cx.notify();
                    }))
                    .children(menu.items.iter().map(|(name, label, cmd)| {
                        let cmd = cmd.clone();
                        let color = if *name == "trash" { theme.danger } else { theme.text };
                        div()
                            .id(*label)
                            .h(px(30.))
                            .px_2()
                            .flex()
                            .items_center()
                            .gap_2()
                            .rounded_md()
                            .text_color(color)
                            .hover(|d| d.bg(theme.hover))
                            .when(name.is_empty(), |d| d.child(div().size(px(15.)).flex_none()))
                            .when(!name.is_empty(), |d| d.child(icon(name, 15., if *name == "trash" { color } else { theme.muted })))
                            .child(*label)
                            .on_click(cx.listener(move |this, _, window, cx| this.run(cmd.clone(), window, cx)))
                    })),
            ),
        )
        .with_priority(2)
    }
}

fn hint(text: &'static str, theme: &Theme) -> Div {
    div().px_2().py_1().text_size(px(13.)).text_color(theme.faint).child(text)
}

/// Re-encodes a pasted image. Animations and drawings, and what cannot be read, stay as they are.
fn convert_image(ext: &str, bytes: &[u8], to: SaveAs) -> Option<(&'static str, Vec<u8>)> {
    let (new, format) = match to {
        SaveAs::AsCopied => return None,
        SaveAs::WebP => ("webp", image::ImageFormat::WebP),
        SaveAs::Jpeg => ("jpg", image::ImageFormat::Jpeg),
    };
    if ext == new || ext == "gif" || ext == "svg" {
        return None;
    }
    let mut picture = image::load_from_memory(bytes).ok()?.to_rgba8();
    let mut out = std::io::Cursor::new(Vec::new());
    if to == SaveAs::Jpeg {
        // JPEG has no transparency; put a white sheet behind it.
        for pixel in picture.pixels_mut() {
            let alpha = pixel[3] as u32;
            for i in 0..3 {
                pixel[i] = ((pixel[i] as u32 * alpha + 255 * (255 - alpha)) / 255) as u8;
            }
        }
        image::DynamicImage::from(picture).to_rgb8().write_to(&mut out, format).ok()?;
    } else {
        picture.write_to(&mut out, format).ok()?;
    }
    Some((new, out.into_inner()))
}

fn write_starter(root: &Path) -> anyhow::Result<()> {
    let notes = [
        ("Welcome.md", include_str!("../sample-vault/Welcome.md")),
        ("Reference/Formatting.md", include_str!("../sample-vault/Reference/Formatting.md")),
        ("Ideas/Garden plan.md", include_str!("../sample-vault/Ideas/Garden plan.md")),
    ];
    std::fs::create_dir_all(root)?;
    let vault = Vault { root: root.to_path_buf(), ..Default::default() };
    for (path, text) in notes {
        if !root.join(path).exists() {
            vault.create_note(Path::new(path), text)?;
        }
    }
    Ok(())
}

/// Invisible strips along the window border for resizing without a system frame.
fn resize_edges() -> impl Iterator<Item = Div> {
    use CursorStyle::*;
    let strip = |edge: ResizeEdge, cursor: CursorStyle| {
        div().absolute().occlude().cursor(cursor).on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
    };
    let (thin, corner) = (px(4.), px(10.));
    [
        strip(ResizeEdge::Top, ResizeUpDown).top_0().left_0().right_0().h(thin),
        strip(ResizeEdge::Bottom, ResizeUpDown).bottom_0().left_0().right_0().h(thin),
        strip(ResizeEdge::Left, ResizeLeftRight).left_0().top_0().bottom_0().w(thin),
        strip(ResizeEdge::Right, ResizeLeftRight).right_0().top_0().bottom_0().w(thin),
        strip(ResizeEdge::TopLeft, ResizeUpLeftDownRight).top_0().left_0().size(corner),
        strip(ResizeEdge::TopRight, ResizeUpRightDownLeft).top_0().right_0().size(corner),
        strip(ResizeEdge::BottomLeft, ResizeUpRightDownLeft).bottom_0().left_0().size(corner),
        strip(ResizeEdge::BottomRight, ResizeUpLeftDownRight).bottom_0().right_0().size(corner),
    ]
    .into_iter()
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx).clone();
        let client = matches!(window.window_decorations(), Decorations::Client { .. });
        let floating = matches!(window.window_decorations(), Decorations::Client { tiling } if !tiling.is_tiled())
            && !window.is_maximized();
        let known = self.has_vault();
        // The note always keeps a readable width, however far the sidebars were dragged.
        let open = |on: bool, width: f32| if on { width } else { 0. };
        let wanted = open(self.left.is_some(), self.settings.left) + open(self.right.is_some(), self.settings.right);
        let split = self.is_split();
        let total = f32::from(window.viewport_size().width) - 44.;
        let room = (total - if split { 2. * NARROWEST } else { 360. }).max(120.);
        let scale = (room / wanted.max(1.)).min(1.);
        self.shown = (self.settings.left * scale, self.settings.right * scale);
        let left = open(self.left.is_some() && known, self.shown.0);
        let width = (total - left - open(self.right.is_some() && known, self.shown.1)).max(1.);
        self.middle = (44. + left, width);
        // Neither side gets too narrow to read.
        let least = (NARROWEST / width).min(0.5);
        let share = self.split.clamp(least, 1. - least);
        let share = (width * share).round();
        let main = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .bg(theme.bg)
            .map(|d| match split {
                false => d.child(self.render_side(false, client, cx).flex_1()),
                true => d
                    .child(self.render_side(false, client, cx).flex_none().w(px(share)))
                    .child(self.render_side(true, client, cx).flex_1().border_l_1().border_color(theme.border))
                    // Last, to be on top of both.
                    .child(
                        div().absolute().top_0().left(px(share)).w(px(1.)).h_full().child(self.edge(DraggedEdge::Middle, cx)),
                    ),
            });
        div()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, Run(cmd): &Run, window, cx| this.run(cmd.clone(), window, cx)))
            .relative()
            .size_full()
            .flex()
            .overflow_hidden()
            .font_family(UI_FONT)
            .text_size(px(14.))
            .text_color(theme.text)
            .bg(theme.bg)
            .when(floating, |d| d.rounded_lg().border_1().border_color(theme.border))
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<DraggedEdge>, window, cx| {
                let x = f32::from(event.event.position.x);
                let width = f32::from(window.viewport_size().width);
                match event.drag(cx) {
                    DraggedEdge::Left => this.settings.left = (x - 44.).clamp(180., 480.),
                    DraggedEdge::Right => this.settings.right = (width - x).clamp(200., 480.),
                    DraggedEdge::Middle => this.split = ((x - this.middle.0) / this.middle.1).clamp(0.1, 0.9),
                }
                cx.notify();
            }))
            .child(self.render_ribbon(cx))
            .children(self.left.filter(|_| known).map(|pane| self.render_left(pane, cx)))
            .child(main)
            .children(self.right.filter(|_| known).map(|pane| self.render_right(pane, client, cx)))
            .when(floating, |d| d.children(resize_edges()))
            .children(self.toast.clone().map(|text| {
                div()
                    .absolute()
                    .top(px(52.))
                    .right(px(16.))
                    .max_w(px(360.))
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.raised)
                    .shadow(vec![popup_shadow(&theme)])
                    .text_size(px(13.))
                    .child(text)
            }))
            .children(self.offer.as_ref().map(|offer| self.render_offer(offer, cx)))
            .children(self.panel.as_ref().map(|panel| self.render_settings(panel, cx)))
            .children(self.picker.as_ref().map(|picker| self.render_picker(picker, cx)))
            .children(self.menu.as_ref().map(|menu| self.render_menu(menu, cx)))
    }
}

/// Everything a window needs before it opens.
pub fn init(cx: &mut App) {
    cx.text_system().add_fonts(crate::assets::fonts()).expect("bundled fonts load");
    crate::editor::bind_keys(cx);
    crate::pdf::bind_keys(cx);
    board::bind_keys(cx);
    bind_keys(cx);
}
