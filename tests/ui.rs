//! Drives the real workspace headlessly. Set `SHOTS=<dir>` to also save screenshots.
use gpui::*;
use std::prelude::v1::test; // gpui exports a `test` macro of its own
use rubsidian::assets::Assets;
use rubsidian::workspace::{self, Cmd, Settings, Workspace};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

struct Ui {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    workspace: Entity<Workspace>,
    dir: tempfile::TempDir,
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() { copy(&entry.path(), &target) } else { fs::copy(entry.path(), target).map(|_| ()).unwrap() }
    }
}

impl Ui {
    fn new(light: bool, with_vault: bool) -> Ui {
        let settings = Settings { light, ..Default::default() };
        Ui::sized(settings, with_vault, 1280.)
    }

    fn sized(settings: Settings, with_vault: bool, width: f32) -> Ui {
        let dir = tempfile::tempdir().unwrap();
        copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("sample-vault"), dir.path());
        let text = Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("Noto Sans"));
        let mut cx =
            HeadlessAppContext::with_platform(text, Arc::new(Assets), gpui_platform::current_headless_renderer);
        cx.update(workspace::init);
        let settings = Settings { vault: with_vault.then(|| dir.path().into()), ..settings };
        let window = cx
            .open_window(size(px(width), px(820.)), |window, cx| cx.new(|cx| Workspace::new(settings, window, cx)))
            .unwrap();
        let workspace = window.entity(&cx).unwrap();
        let mut ui = Ui { cx, window: window.into(), workspace, dir };
        ui.settle();
        ui
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.cx.run_until_parked();
            self.cx.update_window(self.window, |_, window, cx| {
                let arena = window.draw(cx);
                arena.clear(cx)
            }).unwrap();
        }
    }

    fn run(&mut self, cmd: Cmd) {
        let workspace = self.workspace.clone();
        self.cx
            .update_window(self.window, |_, window, cx| workspace.update(cx, |w, cx| w.run(cmd, window, cx)))
            .unwrap();
        self.settle();
    }

    fn keys(&mut self, keys: &'static str) {
        for key in keys.split(' ') {
            let key = Keystroke::parse(key).unwrap();
            self.cx.update_window(self.window, |_, window, cx| window.dispatch_keystroke(key, cx)).unwrap();
            self.settle();
        }
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            let key = Keystroke {
                key: if c == ' ' { "space".into() } else { c.to_lowercase().to_string() },
                key_char: Some(c.to_string()),
                ..Default::default()
            };
            self.cx.update_window(self.window, |_, window, cx| window.dispatch_keystroke(key, cx)).unwrap();
        }
        self.settle();
    }

    fn click(&mut self, x: f32, y: f32, button: MouseButton) {
        let position = point(px(x), px(y));
        for down in [true, false] {
            let event = match down {
                true => PlatformInput::MouseDown(MouseDownEvent { button, position, click_count: 1, ..Default::default() }),
                false => PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 1, ..Default::default() }),
            };
            self.cx.update_window(self.window, |_, window, cx| window.dispatch_event(event, cx)).unwrap();
            self.settle();
        }
    }

    fn wait(&mut self, ms: u64) {
        self.cx.advance_clock(Duration::from_millis(ms));
        self.settle();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.dir.path().join(path)).unwrap()
    }

    fn shot(&mut self, name: &str) {
        let Some(dir) = std::env::var_os("SHOTS") else { return };
        self.settle();
        let image = self.cx.capture_screenshot(self.window).unwrap();
        image.save(PathBuf::from(dir).join(format!("{name}.png"))).unwrap();
    }
}

fn note(path: &str) -> Cmd {
    Cmd::OpenNote(path.into())
}

#[test]
fn looks() {
    for light in [false, true] {
        let mode = if light { "light" } else { "dark" };
        let mut ui = Ui::new(light, true);
        ui.shot(&format!("{mode}-blank"));
        ui.run(note("Welcome.md"));
        ui.shot(&format!("{mode}-welcome"));
        ui.run(Cmd::OpenInNewTab("Reference/Formatting.md".into()));
        ui.run(Cmd::ToggleReading);
        ui.shot(&format!("{mode}-formatting"));
        ui.keys("ctrl-end");
        ui.shot(&format!("{mode}-formatting-end"));
        ui.run(Cmd::OpenInNewTab("Ideas/Garden plan.md".into()));
        ui.keys("ctrl-o");
        ui.type_text("wel");
        ui.shot(&format!("{mode}-picker"));
        ui.keys("escape");
        ui.keys("ctrl-shift-f");
        ui.type_text("welcome");
        ui.shot(&format!("{mode}-search"));
    }
    Ui::new(false, false).shot("dark-no-vault");
}

#[test]
fn typing_continues_lists_and_saves() {
    let mut ui = Ui::new(false, true);
    ui.run(Cmd::CreateNamed("Scratch".into()));
    ui.type_text("- one");
    ui.keys("enter");
    ui.type_text("two");
    ui.keys("enter enter");
    ui.type_text("é done");
    ui.wait(600);
    assert_eq!(ui.read("Scratch.md"), "- one\n- two\né done");
    ui.keys("ctrl-z ctrl-z");
    ui.keys("ctrl-shift-z ctrl-shift-z");
    ui.keys("ctrl-a ctrl-b");
    ui.wait(600);
    assert_eq!(ui.read("Scratch.md"), "**- one\n- two\né done**");
}

#[test]
fn link_completion_inserts_a_link() {
    let mut ui = Ui::new(false, true);
    ui.run(Cmd::CreateNamed("Scratch".into()));
    ui.type_text("see [[Gar");
    ui.shot("dark-complete");
    ui.keys("enter");
    ui.type_text(" ok");
    ui.wait(600);
    assert_eq!(ui.read("Scratch.md"), "see [[Garden plan]] ok");
}

#[test]
fn caret_crosses_every_line_of_a_note() {
    let mut ui = Ui::new(false, true);
    ui.run(note("Reference/Formatting.md"));
    let before = ui.read("Reference/Formatting.md");
    ui.keys("ctrl-home");
    let lines = before.lines().count();
    for _ in 0..lines + 5 {
        ui.keys("down");
    }
    ui.type_text("END");
    ui.wait(600);
    assert_eq!(ui.read("Reference/Formatting.md"), format!("{before}END"));
    for _ in 0..lines + 5 {
        ui.keys("up");
    }
    ui.type_text("TOP");
    ui.wait(600);
    assert_eq!(ui.read("Reference/Formatting.md"), format!("TOP{before}END"));
}

#[test]
fn new_note_title_renames_the_file_and_links_follow() {
    let mut ui = Ui::new(false, true);
    ui.keys("ctrl-n");
    ui.type_text("Compost");
    ui.keys("enter");
    ui.type_text("Turn weekly");
    ui.wait(600);
    assert_eq!(ui.read("Compost.md"), "Turn weekly");
    assert!(!ui.dir.path().join("Untitled.md").exists());

    ui.run(Cmd::Rename("Reference/Formatting.md".into()));
    ui.shot("dark-rename");
    ui.keys("ctrl-a");
    ui.type_text("Syntax");
    ui.keys("enter");
    assert!(ui.read("Welcome.md").contains("[[Syntax]]"));
    assert!(ui.read("Ideas/Garden plan.md").contains("[[Syntax]]"));
    assert!(ui.dir.path().join("Reference/Syntax.md").exists());
}

#[test]
fn outside_changes_are_picked_up_and_never_lost() {
    let mut ui = Ui::new(false, true);
    ui.run(note("Welcome.md"));
    fs::write(ui.dir.path().join("Welcome.md"), "one\r\ntwo\r\n").unwrap();
    ui.wait(2100);
    ui.keys("ctrl-end");
    ui.type_text("mine");
    ui.wait(600);
    assert_eq!(ui.read("Welcome.md"), "one\r\ntwo\r\nmine");

    ui.type_text("!");
    fs::write(ui.dir.path().join("Welcome.md"), "theirs").unwrap();
    ui.wait(600);
    assert_eq!(ui.read("Welcome.md"), "one\r\ntwo\r\nmine!");
    assert_eq!(ui.read("Welcome (conflict).md"), "theirs");
}

#[test]
fn deleting_moves_to_trash_and_closes_the_tab() {
    let mut ui = Ui::new(false, true);
    ui.run(note("Welcome.md"));
    ui.run(Cmd::DeleteCurrent);
    assert!(ui.read(".trash/Welcome.md").contains("small vault"));
    ui.shot("dark-deleted");
}

#[test]
fn mouse_opens_notes_and_menus() {
    let mut ui = Ui::new(false, true);
    // The third row of the file tree is Welcome.
    ui.click(150., 40. + 38. + 28. * 2.5, MouseButton::Left);
    ui.type_text("X");
    ui.wait(600);
    assert!(ui.read("Welcome.md").starts_with('X'));
    ui.click(150., 40. + 38. + 28. * 2.5, MouseButton::Right);
    ui.shot("dark-menu");
}

#[test]
fn long_notes_stay_responsive() {
    let mut ui = Ui::new(false, true);
    let text = "Some **bold** text with a [[Welcome]] link and `code` in it.\n- item\n\n".repeat(2000);
    fs::write(ui.dir.path().join("Long.md"), text).unwrap();
    ui.wait(2100);
    ui.run(note("Long.md"));
    let start = std::time::Instant::now();
    ui.type_text("abcdefghij");
    let each = start.elapsed() / 10;
    println!("per key in a 6000 line note: {each:?}");
    assert!(each < Duration::from_millis(250), "{each:?}");
}

#[test]
fn math_can_be_edited_in_place() {
    let mut ui = Ui::new(false, true);
    ui.run(Cmd::CreateNamed("Math".into()));
    ui.type_text("so $x^2$ ok");
    ui.keys("enter");
    ui.type_text("$$\\frac{1}{2}$$");
    ui.shot("dark-math-active");
    ui.keys("up home");
    // Three characters in, the caret touches the formula and walks through its source.
    ui.keys("right right right right right");
    ui.type_text("y");
    ui.wait(600);
    assert_eq!(ui.read("Math.md"), "so $xy^2$ ok\n$$\\frac{1}{2}$$");
}

/// Clicking a cell must land in that cell, also on its wrapped lines.
#[test]
fn wrapped_table_cells_are_clickable() {
    let mut ui = Ui::new(false, true);
    let long = "word ".repeat(60);
    fs::write(ui.dir.path().join("Table.md"), format!("| A | B |\n|---|---|\n| left | {long}|\n| x | |\n\nend")).unwrap();
    ui.wait(2100);
    ui.run(note("Table.md"));
    ui.keys("ctrl-end");
    ui.shot("dark-table");
    // The third line of the long cell.
    ui.click(700., 262., MouseButton::Left);
    ui.type_text("HERE");
    ui.wait(600);
    let text = ui.read("Table.md");
    let at = text.find("HERE").expect("typed into the note");
    assert!(at > text.find("word").unwrap() + 100 && at < text.find("| x").unwrap(), "{text}");
}

/// `NOTES=<dir> SHOTS=<dir>` renders every note in a folder, a screenful at a time.
#[test]
fn renders_given_notes() {
    let Some(dir) = std::env::var_os("NOTES").map(PathBuf::from) else { return };
    let mut notes: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
    notes.sort();
    for (layout, right, width) in [("open", 270., 1600.), ("closed", 270., 1600.), ("dragged", 480., 1280.), ("small", 480., 700.)] {
        let mut ui = Ui::sized(Settings { right, ..Default::default() }, true, width);
        copy(&dir, &ui.dir.path().join("Given"));
        ui.wait(2100);
        if layout == "closed" {
            ui.run(Cmd::ToggleRight);
        }
        for name in &notes {
            ui.run(Cmd::OpenNote(Path::new("Given").join(name)));
            ui.run(Cmd::ToggleReading);
            for page in 0..2 {
                ui.shot(&format!("given-{layout}-{}-{page}", name.to_string_lossy()));
                ui.keys("pagedown");
            }
            ui.run(Cmd::ToggleReading);
        }
    }
}
