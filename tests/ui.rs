//! Drives the real workspace headlessly. Set `SHOTS=<dir>` to also save screenshots.
use gpui::*;
use std::prelude::v1::test; // gpui exports a `test` macro of its own
use rubsidian::insert::Insert;
use rubsidian::assets::Assets;
use rubsidian::board::{self, Look, Tool};
use rubsidian::editor::{Op, TableOp};
use rubsidian::markdown;
use rubsidian::workspace::{self, Cmd, Session, Settings, Workspace};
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
        // Only folders and notes.
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !entry.path().is_dir() && !name.ends_with(".md") {
            continue;
        }
        let target = to.join(entry.file_name());
        if entry.path().is_dir() { copy(&entry.path(), &target) } else { fs::copy(entry.path(), target).map(|_| ()).unwrap() }
    }
}

/// The notes of the sample, and not what trying out the app left beside them.
const SAMPLE: [&str; 3] = ["Welcome.md", "Ideas/Garden plan.md", "Reference/Formatting.md"];

fn copy_sample(to: &Path) {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("sample-vault");
    for name in SAMPLE {
        fs::create_dir_all(to.join(name).parent().unwrap()).unwrap();
        fs::copy(from.join(name), to.join(name)).unwrap();
    }
}

impl Ui {
    fn new(light: bool, with_vault: bool) -> Ui {
        let settings = Settings { light, ..Default::default() };
        Ui::sized(settings, with_vault, 1280.)
    }

    fn sized(settings: Settings, with_vault: bool, width: f32) -> Ui {
        let dir = tempfile::tempdir().unwrap();
        copy_sample(dir.path());
        Ui::start(settings, with_vault, width, dir)
    }

    fn start(settings: Settings, with_vault: bool, width: f32, dir: tempfile::TempDir) -> Ui {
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

#[test]
fn tables_show_alignment_and_images() {
    let mut ui = Ui::new(false, true);
    image::RgbaImage::from_pixel(160, 80, image::Rgba([90, 140, 200, 255])).save(ui.dir.path().join("pic.png")).unwrap();
    image::RgbaImage::from_pixel(100, 60, image::Rgba([210, 120, 70, 255])).save(ui.dir.path().join("other.png")).unwrap();
    let body = concat!(
        "| Left | Centered | Right |\n",
        "| :--- | :---: | ---: |\n",
        "| ![[pic.png\\|120]] | hi ![alt\\|90](other.png) | 123 |\n",
        "| alpha | middle line | 456789 |\n",
        "\nend\n",
    );
    fs::write(ui.dir.path().join("Aligned.md"), body).unwrap();
    ui.wait(2100);
    ui.run(note("Aligned.md"));
    ui.keys("ctrl-end");
    ui.shot("dark-table-align-img");
    ui.run(Cmd::ToggleTheme);
    ui.shot("light-table-align-img");
    ui.run(Cmd::ToggleTheme);
    // Clicking inside the right-aligned cell lands right in that cell and keeps the table valid.
    ui.click(650., 312., MouseButton::Left);
    ui.type_text("0");
    ui.shot("dark-table-align-edit");
    ui.wait(600);
    let text = ui.read("Aligned.md");
    assert!(text.contains("| 4560789 |"), "{text}");
    assert!(text.contains("| :--- | :---: | ---: |"), "{text}");
}

const REP: &str = "## REP prefixes

| Prefix            | Full name                       | Repeats while...           |
| ----------------- | ------------------------------- | -------------------------- |
| `REP`             | Repeat                          | `ECX != 0`                 |
| `REPE` / `REPZ`   | Repeat while Equal/Zero         | `ECX != 0` **and** `ZF = 1` |
| `REPNE` / `REPNZ` | Repeat while Not Equal/Not Zero | `ECX != 0` **and** `ZF = 0` |

`REPE` and `REPZ` are the same opcode.
";

/// Opens a note called T with `text`; `edited` saves and reads it back.
fn open_text(text: &str) -> Ui {
    let mut ui = Ui::new(false, true);
    fs::write(ui.dir.path().join("T.md"), text).unwrap();
    ui.wait(2100);
    ui.run(note("T.md"));
    ui.keys("ctrl-home");
    ui
}

fn edited(ui: &mut Ui) -> String {
    ui.wait(600);
    ui.read("T.md")
}

fn table(ui: &mut Ui, op: TableOp) {
    ui.run(Cmd::Editor(Op::Table(op)));
}

#[test]
fn tables_are_edited_in_their_cells() {
    let mut ui = open_text(REP);
    ui.keys("down down down tab");
    ui.shot("dark-cell");
    ui.keys("end");
    ui.type_text(" it now|");
    assert_eq!(edited(&mut ui), REP.replace("| Repeat   ", "| Repeat it now\\|   "));
    ui.shot("dark-cell-typed");
    // Backspace stops at the start of the cell.
    for _ in 0..20 {
        ui.keys("backspace");
    }
    ui.type_text("New");
    assert!(edited(&mut ui).contains("| `REP`             | New   "));
    // Tab goes on to the next cell and row, Enter goes down, both add rows at the end.
    ui.keys("tab tab");
    ui.type_text("!");
    assert!(edited(&mut ui).contains("| `REPE` / `REPZ`!  "));
    ui.keys("enter enter");
    ui.type_text("last");
    ui.keys("tab shift-tab tab tab tab");
    ui.type_text("end");
    let text = edited(&mut ui);
    assert_eq!(text.lines().filter(|l| l.starts_with('|')).count(), 7, "{text}");
    assert!(text.contains("\n| last"), "{text}");
    assert!(text.contains("\n| end"), "{text}");
    ui.shot("dark-cell-rows");
}

#[test]
fn tables_survive_selections() {
    let small = "above\n\n| a1 | b1 |\n|---|---|\n| a2 | b2 |\n\nbelow";
    // Across cells only their text goes.
    let mut ui = open_text(small);
    ui.keys("down down right shift-right shift-right shift-right delete");
    assert_eq!(edited(&mut ui), small.replace("a1", "a").replace("b1", "1"));
    ui.keys("ctrl-z");
    assert_eq!(edited(&mut ui), small);
    // From text into a table.
    let mut ui = open_text(small);
    ui.keys("right shift-down shift-down shift-right");
    ui.type_text("X");
    let text = edited(&mut ui);
    assert!(text.starts_with("aX\n|") && text.contains("| b1 |\n|---|---|\n| a2 | b2 |"), "{text}");
    // Next to a table, Backspace and Delete never join lines onto it.
    let mut ui = open_text("x\n| a | b |\n|---|---|\n| c | d |\nbelow");
    ui.keys("end delete down down down home backspace");
    ui.type_text("!");
    assert_eq!(edited(&mut ui), "x\n| a | b |\n|---|---|\n| c | d! |\nbelow");
    // The first Ctrl+A takes the cell, the second everything.
    ui.keys("ctrl-a");
    ui.type_text("D");
    assert!(edited(&mut ui).contains("| c | D |"));
    ui.keys("ctrl-a ctrl-a delete");
    assert_eq!(edited(&mut ui), "");
}

#[test]
fn tables_can_be_built_and_reshaped() {
    let mut ui = Ui::new(false, true);
    ui.run(Cmd::CreateNamed("T".into()));
    // By hand.
    ui.type_text("| a | b |");
    ui.keys("enter");
    ui.type_text("|---|---|");
    ui.keys("enter");
    ui.type_text("1");
    ui.keys("tab");
    ui.type_text("2");
    assert_eq!(edited(&mut ui), "| a | b |\n|---|---|\n| 1  | 2  |");
    // Down leaves a table that ends the note.
    ui.keys("down");
    ui.type_text("after");
    assert_eq!(edited(&mut ui), "| a | b |\n|---|---|\n| 1  | 2  |\nafter");
    ui.keys("up");
    table(&mut ui, TableOp::ColumnLeft);
    ui.type_text("new");
    table(&mut ui, TableOp::RowAbove);
    ui.type_text("up");
    let text = edited(&mut ui);
    let cells = |text: &str| -> Vec<Vec<String>> {
        let rows = text.lines().filter(|l| l.starts_with('|') && !l.contains("--"));
        rows.map(|l| markdown::slots(l).iter().map(|s| l[s.clone()].trim().to_string()).collect()).collect()
    };
    assert_eq!(cells(&text).concat().join(","), ",a,b,up,,,new,1,2", "{text}");
    table(&mut ui, TableOp::DeleteRow);
    table(&mut ui, TableOp::DeleteColumn);
    assert_eq!(cells(&edited(&mut ui)).concat().join(","), "a,b,1,2");
    table(&mut ui, TableOp::Delete);
    assert_eq!(edited(&mut ui), "\nafter");
    // From the menu.
    ui.run(Cmd::Editor(Op::InsertTable));
    ui.type_text("x");
    ui.keys("tab tab");
    ui.type_text("y");
    let text = edited(&mut ui);
    assert_eq!(cells(&text).concat().join(","), "x,,y,", "{text}");
    assert!(text.ends_with("|\n\nafter"), "{text}");
}

#[test]
fn clicking_does_not_move_the_text() {
    let mut ui = open_text(&format!("{REP}\n# A heading\n\nSome **bold** text"));
    ui.shot("dark-before-click");
    let press = |ui: &mut Ui, x: f32, y: f32| ui.click(x, y, MouseButton::Left);
    // The third column of the second body row, see the screenshot.
    press(&mut ui, 850., 350.);
    ui.shot("dark-after-click");
    ui.type_text("Z");
    let text = edited(&mut ui);
    let row = text.lines().find(|l| l.contains('Z') && l.starts_with('|')).unwrap_or_else(|| panic!("{text}"));
    assert_eq!(markdown::slots(row).len(), 3);
    ui.click(850., 350., MouseButton::Right);
    ui.shot("dark-table-menu");
}

#[test]
fn pressing_shows_no_syntax_until_release() {
    let mut ui = open_text("first\n\n## A heading\n\n![[pic.png]]\n\n```rs\nlet a = 1 != 2;\n```\nend");
    image::RgbaImage::from_pixel(200, 80, image::Rgba([90, 140, 200, 255])).save(ui.dir.path().join("pic.png")).unwrap();
    ui.wait(2100);
    ui.shot("dark-press-0");
    let position = point(px(420.), px(228.));
    let down = MouseDownEvent { button: MouseButton::Left, position, click_count: 1, ..Default::default() };
    ui.cx.update_window(ui.window, |_, window, cx| window.dispatch_event(PlatformInput::MouseDown(down), cx)).unwrap();
    ui.settle();
    ui.shot("dark-press-1");
    let up = MouseUpEvent { button: MouseButton::Left, position, click_count: 1, ..Default::default() };
    ui.cx.update_window(ui.window, |_, window, cx| window.dispatch_event(PlatformInput::MouseUp(up), cx)).unwrap();
    ui.settle();
    ui.shot("dark-press-2");
    ui.keys("down down");
    ui.shot("dark-press-3");
    // Below the last line the click goes to the end.
    ui.click(600., 640., MouseButton::Left);
    ui.type_text("!");
    ui.shot("dark-press-4");
    assert!(edited(&mut ui).ends_with("end!"));
    // Beside a line, in the margin, it goes to that line.
    ui.click(320., 175., MouseButton::Left);
    ui.type_text("?");
    assert!(edited(&mut ui).starts_with("?first"));
}

fn picture(w: u32, h: u32, color: [u8; 4]) -> image::RgbaImage {
    image::RgbaImage::from_pixel(w, h, image::Rgba(color))
}

impl Ui {
    fn copy_item(&mut self, item: ClipboardItem) {
        self.cx.update(|cx| cx.write_to_clipboard(item));
    }

    fn pasted(&self, folder: &str) -> Vec<String> {
        let files = fs::read_dir(self.dir.path().join(folder)).into_iter().flatten().flatten();
        let mut names: Vec<_> = files.map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }
}

#[test]
fn relative_image_links_show() {
    let mut ui = Ui::new(false, true);
    let dir = ui.dir.path().to_path_buf();
    fs::create_dir_all(dir.join("CPU/x86")).unwrap();
    fs::create_dir_all(dir.join("Files/Attachments")).unwrap();
    picture(500, 120, [90, 140, 200, 255]).save(dir.join("Files/Attachments/Pasted image 1.png")).unwrap();
    picture(200, 90, [200, 120, 90, 255]).save(dir.join("Files/Attachments/b.jpeg.png")).unwrap();
    let pair = "![](../../Files/Attachments/b.jpeg.png)";
    let text = format!(
        "before\n\n![Pasted image 1](../../Files/Attachments/Pasted%20image%201.png)\n\n- item {pair}{pair}\n\n![small|100](../../Files/Attachments/Pasted%20image%201.png)\nafter ![](gone.png) [n](../note.md)"
    );
    fs::write(dir.join("CPU/x86/T.md"), &text).unwrap();
    fs::write(dir.join("CPU/note.md"), "# Other").unwrap();
    ui.wait(2100);
    ui.run(note("CPU/x86/T.md"));
    ui.shot("dark-images");
    ui.keys("down down");
    ui.shot("dark-images-touched");
    // Still found after the note moves.
    ui.run(Cmd::Rename("CPU/x86".into()));
    ui.keys("ctrl-a");
    ui.type_text("Intel");
    ui.keys("enter");
    ui.shot("dark-images-moved");
}

#[test]
fn images_can_be_pasted() {
    let mut ui = Ui::new(false, true);
    let dir = ui.dir.path().to_path_buf();
    let png = |color| {
        let mut bytes = std::io::Cursor::new(Vec::new());
        picture(320, 140, color).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    };
    let first = png([90, 170, 120, 255]);
    let on_clipboard = |bytes: &Vec<u8>| ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, bytes.clone()));
    fs::create_dir_all(dir.join(".obsidian")).unwrap();
    let config = r#"{"attachmentFolderPath":"Files/Attachments","useMarkdownLinks":true}"#;
    fs::write(dir.join(".obsidian/app.json"), config).unwrap();
    ui.run(Cmd::CreateNamed("CPU/T".into()));
    ui.type_text("see ");

    // The vault opened without that config, so wikilinks are on; the toggle switches.
    ui.copy_item(on_clipboard(&first));
    ui.keys("ctrl-v enter");
    ui.wait(600);
    let names = ui.pasted("Files/Attachments");
    assert_eq!(names.len(), 1);
    assert!(names[0].starts_with("Pasted image 20"), "{names:?}");
    assert_eq!(fs::read(dir.join("Files/Attachments").join(&names[0])).unwrap(), first);
    assert_eq!(ui.read("CPU/T.md"), format!("see ![[{}]]\n", names[0]));
    ui.run(Cmd::ToggleImageLinks);
    ui.shot("dark-toggle");
    ui.keys("ctrl-a ctrl-v");
    ui.wait(600);
    let text = ui.read("CPU/T.md");
    assert!(text.starts_with("![Pasted image 20") && text.contains("](../Files/Attachments/Pasted%20image%2020"), "{text}");
    assert_eq!(ui.pasted("Files/Attachments").len(), 2);

    // Image files copied in a file manager arrive as paths.
    let outside = tempfile::tempdir().unwrap();
    let file = outside.path().join("my chart.png");
    fs::write(&file, &first).unwrap();
    ui.copy_item(ClipboardItem::new_string(format!("file://{}", file.to_string_lossy().replace(' ', "%20"))));
    ui.keys("ctrl-a ctrl-v");
    ui.wait(600);
    assert_eq!(ui.read("CPU/T.md"), "![my chart](../Files/Attachments/my%20chart.png)");
    ui.keys("enter");
    ui.shot("dark-pasted");
    // Undo takes the link out again, and text still pastes as text.
    ui.copy_item(ClipboardItem::new_string("/no/such.png".into()));
    ui.keys("ctrl-a ctrl-v");
    ui.wait(600);
    assert_eq!(ui.read("CPU/T.md"), "/no/such.png");
}

#[test]
fn pictures_open_and_stay_untouched() {
    let mut ui = Ui::new(false, true);
    let dir = ui.dir.path().to_path_buf();
    fs::create_dir_all(dir.join("Pics")).unwrap();
    let pic = dir.join("Pics/chart.png");
    image::RgbaImage::from_fn(1600, 900, |x, y| image::Rgba([(x / 7) as u8, (y / 4) as u8, 160, 255])).save(&pic).unwrap();
    fs::write(dir.join("Pics/broken.png"), "not a picture").unwrap();
    let bytes = fs::read(&pic).unwrap();
    fs::write(dir.join("T.md"), "![[chart.png|400]]\n\n[plain](Pics/chart.png) and [[chart.png]]\n").unwrap();
    ui.wait(2100);
    let title = |ui: &mut Ui| ui.cx.update(|cx| ui.workspace.read(cx).open_file());
    let at = |path: &str| Some(PathBuf::from(path));

    // Nothing that edits text reaches the file.
    ui.run(Cmd::OpenNote("Pics/chart.png".into()));
    ui.shot("dark-picture");
    ui.type_text("abc");
    ui.keys("enter ctrl-v ctrl-e ctrl-s backspace");
    ui.type_text("abc");
    ui.run(Cmd::Editor(Op::InsertTable));
    ui.run(Cmd::Editor(Op::Paste));
    ui.wait(2100);
    ui.run(Cmd::OpenNote("Pics/broken.png".into()));
    ui.shot("dark-picture-broken");
    ui.type_text("x");
    ui.wait(2100);
    assert_eq!(fs::read(&pic).unwrap(), bytes);
    assert_eq!(ui.read("Pics/broken.png"), "not a picture");
    ui.keys("alt-left");
    assert_eq!(title(&mut ui), at("Pics/chart.png"));

    // In a note, a click edits; Ctrl+click opens a tab. When reading, a click opens.
    ui.run(note("T.md"));
    ui.click(450., 260., MouseButton::Left);
    assert_eq!(title(&mut ui), at("T.md"));
    ui.shot("dark-picture-note");
    ui.click(450., 260., MouseButton::Right);
    ui.shot("dark-picture-menu");
    ui.keys("escape");
    for down in [true, false] {
        let (button, position, modifiers) = (MouseButton::Left, point(px(450.), px(260.)), Modifiers::control());
        let event = match down {
            true => PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers, click_count: 1, ..Default::default() }),
            false => PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1, ..Default::default() }),
        };
        ui.cx.update_window(ui.window, |_, window, cx| window.dispatch_event(event, cx)).unwrap();
        ui.settle();
    }
    assert_eq!(title(&mut ui), at("Pics/chart.png"));
    ui.keys("ctrl-w");
    ui.run(note("T.md"));
    ui.run(Cmd::ToggleReading);
    ui.click(450., 260., MouseButton::Left);
    assert_eq!(title(&mut ui), at("Pics/chart.png"));

    // Renaming keeps the ending and the links; deleting closes the tab.
    ui.run(Cmd::RenameCurrent);
    ui.keys("ctrl-a");
    ui.type_text("My graph");
    ui.keys("enter");
    assert_eq!(title(&mut ui), at("Pics/My graph.png"));
    assert_eq!(fs::read(dir.join("Pics/My graph.png")).unwrap(), bytes);
    assert_eq!(ui.read("T.md"), "![[My graph.png|400]]\n\n[plain](Pics/My%20graph.png) and [[My graph.png]]\n");
    ui.keys("ctrl-o");
    ui.type_text("graph");
    ui.shot("dark-picture-picker");
    ui.keys("escape");
    ui.run(Cmd::DeleteCurrent);
    assert_eq!(fs::read(dir.join(".trash/My graph.png")).unwrap(), bytes);
    assert_ne!(title(&mut ui), at("Pics/My graph.png"));
}

/// A PDF with a line of text for each entry, one page each.
fn pdf(pages: &[String]) -> Vec<u8> {
    let page = |text| format!("BT /F 24 Tf 72 700 Td ({text}) Tj 0 -40 Td (second line) Tj ET 1 0 0 rg 72 100 200 100 re f");
    pdf_of((595, 842), &pages.iter().map(page).collect::<Vec<_>>())
}

/// A PDF of what these commands draw on each page. The fonts are F and, in bold, B.
fn pdf_of((width, height): (u32, u32), pages: &[String]) -> Vec<u8> {
    let kids: String = (0..pages.len()).map(|i| format!("{} 0 R ", 4 + 2 * i)).collect();
    let mut objects = vec![
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        format!("<</Type/Pages/Count {}/Kids[{kids}]>>", pages.len()),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_string(),
    ];
    for (i, stream) in pages.iter().enumerate() {
        objects.push(format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 {width} {height}]/Resources<</Font<</F 3 0 R\
             /B<</Type/Font/Subtype/Type1/BaseFont/Helvetica-Bold>>>>>>/Contents {} 0 R>>",
            5 + 2 * i
        ));
        objects.push(format!("<</Length {}>>stream\n{stream}\nendstream", stream.len()));
    }
    let (mut out, mut places) = (String::from("%PDF-1.4\n"), vec![]);
    for (i, object) in objects.iter().enumerate() {
        places.push(out.len());
        out += &format!("{} 0 obj{object}endobj\n", i + 1);
    }
    let start = out.len();
    out += &format!("xref\n0 {}\n0000000000 65535 f \n", places.len() + 1);
    places.iter().for_each(|at| out += &format!("{at:010} 00000 n \n"));
    out += &format!("trailer<</Size {}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF", places.len() + 1);
    out.into_bytes()
}

impl Ui {
    /// Lets the PDF in front finish drawing; it works on a thread of its own.
    fn drawn(&mut self) {
        for _ in 0..1000 {
            self.settle();
            if self.cx.update(|cx| self.workspace.read(cx).open_pdf().unwrap().read(cx).settled()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the PDF never finished");
    }

    /// The same for one on the side that is not in use.
    fn drawn_beside(&mut self) {
        self.run(Cmd::OtherSide);
        self.drawn();
        self.run(Cmd::OtherSide);
    }

    fn page(&mut self) -> (usize, usize) {
        self.cx.update(|cx| {
            let pdf = self.workspace.read(cx).open_pdf().unwrap().read(cx);
            (pdf.current_page() + 1, pdf.page_count())
        })
    }

    fn copied(&mut self) -> String {
        std::thread::sleep(Duration::from_millis(200));
        self.settle();
        self.cx.update(|cx| cx.read_from_clipboard()).and_then(|item| item.text()).unwrap_or_default()
    }
}

#[test]
fn pdfs_open_scroll_and_copy() {
    let library = ["libpdfium.so", "libpdfium.dylib", "pdfium.dll"]
        .iter()
        .any(|name| Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/pdfium").join(name).exists());
    if !library {
        eprintln!("skipped: run scripts/get-pdfium.sh first");
        return;
    }
    let mut ui = Ui::new(false, true);
    let dir = ui.dir.path().to_path_buf();
    let pages: Vec<_> = (1..=300).map(|n| format!("This is page {n}")).collect();
    let bytes = pdf(&pages);
    fs::write(dir.join("Paper.pdf"), &bytes).unwrap();
    fs::write(dir.join("Broken.pdf"), "not a pdf").unwrap();
    fs::write(dir.join("T.md"), "[[Paper.pdf#page=7]] and [x](Paper.pdf) and ![[Paper.pdf]]\n").unwrap();
    ui.wait(2100);
    ui.run(Cmd::OpenNote("Paper.pdf".into()));
    ui.drawn();
    assert_eq!(ui.page(), (1, 300));
    ui.shot("dark-pdf");
    let shot = ui.cx.capture_screenshot(ui.window).unwrap();
    let red = shot.pixels().filter(|pixel| pixel.0 == [255, 0, 0, 255]).count();
    assert!(red > 1000, "the red box should be red: {red}");

    // Typing does nothing to the file.
    ui.type_text("abc");
    ui.run(Cmd::Editor(Op::InsertTable));
    ui.wait(600);
    assert_eq!(fs::read(dir.join("Paper.pdf")).unwrap(), bytes);

    // Double-click takes a word, dragging a stretch, and Ctrl+A everything.
    ui.keys("home");
    ui.drawn();
    let (x, y) = (44. + 270. + 24. + 0.16 * 648., 80. + 14. + 0.162 * 648. * 842. / 595.);
    let mouse = |ui: &mut Ui, x: f32, y: f32, kind: usize, click_count: usize| {
        let (position, button) = (point(px(x), px(y)), MouseButton::Left);
        let event = match kind {
            0 => PlatformInput::MouseDown(MouseDownEvent { button, position, click_count, ..Default::default() }),
            1 => PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: Some(button), ..Default::default() }),
            _ => PlatformInput::MouseUp(MouseUpEvent { button, position, click_count, ..Default::default() }),
        };
        ui.cx.update_window(ui.window, |_, window, cx| window.dispatch_event(event, cx)).unwrap();
        ui.settle();
    };
    mouse(&mut ui, x, y, 0, 2);
    mouse(&mut ui, x, y, 2, 2);
    ui.shot("dark-pdf-word");
    ui.keys("ctrl-c");
    assert_eq!(ui.copied(), "This");
    mouse(&mut ui, x - 60., y, 0, 1);
    mouse(&mut ui, x + 400., y + 45., 1, 1);
    mouse(&mut ui, x + 400., y + 45., 2, 1);
    ui.shot("dark-pdf-selected");
    ui.keys("ctrl-c");
    assert_eq!(ui.copied(), "This is page 1\nsecond line");
    ui.keys("ctrl-a ctrl-c");
    let all = ui.copied();
    assert!(all.starts_with("This is page 1\n") && all.contains("page 300\n"), "{}", all.len());

    // Zooming stays on the page, scrolling and links reach others.
    ui.keys("end");
    ui.drawn();
    assert_eq!(ui.page().0, 300);
    ui.keys("ctrl-= ctrl-= ctrl-=");
    ui.drawn();
    assert_eq!(ui.page().0, 300);
    ui.shot("dark-pdf-zoomed");
    ui.keys("ctrl-0");
    // On both sides, at the same page.
    ui.run(Cmd::Split);
    ui.drawn();
    assert_eq!(ui.page(), (300, 300));
    ui.keys("home");
    ui.drawn();
    ui.shot("dark-pdf-split");
    ui.keys("f6");
    ui.drawn();
    assert_eq!(ui.page(), (300, 300));
    ui.keys("f6 ctrl-w");
    ui.run(note("T.md"));
    ui.shot("dark-pdf-note");
    ui.click(400., 172., MouseButton::Left);
    ui.run(Cmd::ToggleReading);
    ui.click(400., 172., MouseButton::Left);
    ui.drawn();
    assert_eq!(ui.page(), (7, 300));
    ui.shot("dark-pdf-link");

    // One PDF after another in the same tab.
    fs::write(dir.join("Two.pdf"), pdf(&pages[..2])).unwrap();
    ui.wait(2100);
    ui.run(Cmd::OpenNote("Two.pdf".into()));
    ui.drawn();
    assert_eq!(ui.page(), (1, 2));
    assert!(ui.cx.update(|cx| ui.workspace.read(cx).open_pdf().unwrap().read(cx).scale()).is_some());
    ui.run(Cmd::OpenNote("Broken.pdf".into()));
    ui.drawn();
    assert_eq!(ui.page().1, 0);
    ui.shot("dark-pdf-broken");
    ui.run(Cmd::DeleteCurrent);
    ui.run(Cmd::CloseTab);
}

impl Ui {
    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        let at = |(x, y)| point(px(x), px(y));
        let (button, near) = (MouseButton::Left, (from.0 + 8., from.1 + 2.));
        let moved = |to| {
            PlatformInput::MouseMove(MouseMoveEvent { position: at(to), pressed_button: Some(button), ..Default::default() })
        };
        for event in [
            PlatformInput::MouseDown(MouseDownEvent { button, position: at(from), click_count: 1, ..Default::default() }),
            moved(near),
            moved(to),
            moved((to.0 + 1., to.1)),
            PlatformInput::MouseUp(MouseUpEvent { button, position: at(to), click_count: 1, ..Default::default() }),
        ] {
            self.cx.update_window(self.window, |_, window, cx| window.dispatch_event(event, cx)).unwrap();
            self.settle();
            if self.cx.update(|cx| cx.has_active_drag()) {
                self.shot(&format!("dark-split-drag-{}", from.0));
            }
        }
    }

    fn open_now(&mut self) -> String {
        let path = self.cx.update(|cx| self.workspace.read(cx).open_file());
        path.map(|path| path.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

// The window is 1280 wide: notes go from 314 to 1010 and the sides meet in the middle, at 662.
const LEFT: f32 = 400.;
const RIGHT: f32 = 760.;

#[test]
fn one_note_on_both_sides() {
    let mut ui = Ui::new(false, true);
    fs::write(ui.dir.path().join("S.md"), "one\ntwo\nthree").unwrap();
    ui.wait(2100);
    ui.run(note("S.md"));
    ui.keys("ctrl-\\ ctrl-end");
    // Typing on the right shows on the left, also before it is saved.
    ui.type_text(" right");
    ui.keys("f6 ctrl-home");
    ui.type_text("left ");
    ui.shot("dark-split-same");
    ui.wait(600);
    assert_eq!(ui.read("S.md"), "left one\ntwo\nthree right");
    // The caret on the right stayed after what was typed there.
    ui.keys("f6");
    ui.type_text("!");
    ui.wait(600);
    assert_eq!(ui.read("S.md"), "left one\ntwo\nthree right!");
    // Undo takes back the last edit, whichever side made it.
    ui.keys("f6 ctrl-z ctrl-z ctrl-z");
    ui.wait(600);
    assert_eq!(ui.read("S.md"), "one\ntwo\nthree right");
    ui.keys("f6 ctrl-z");
    ui.wait(600);
    assert_eq!(ui.read("S.md"), "one\ntwo\nthree");
    ui.keys("f6 ctrl-shift-z");
    ui.wait(600);
    assert_eq!(ui.read("S.md"), "one\ntwo\nthree right");
    assert!(!ui.dir.path().join("S (conflict).md").exists());

    // Another program's change arrives on both sides, and renaming keeps both.
    fs::write(ui.dir.path().join("S.md"), "changed").unwrap();
    ui.wait(2100);
    ui.keys("ctrl-end");
    ui.type_text(" a");
    ui.keys("f6 ctrl-end");
    ui.type_text("b");
    ui.wait(600);
    assert_eq!(ui.read("S.md"), "changed ab");
    ui.run(Cmd::Rename("S.md".into()));
    ui.keys("ctrl-a");
    ui.type_text("Moved");
    ui.keys("enter f6 ctrl-end");
    ui.type_text("c");
    ui.wait(600);
    assert_eq!(ui.read("Moved.md"), "changed abc");
    assert!(!ui.dir.path().join("S.md").exists());
    ui.run(Cmd::DeleteCurrent);
    assert_eq!(ui.open_now(), "");
}

#[test]
fn edits_on_both_sides_never_mix_up() {
    (1..=4).for_each(edit_on_both_sides);
}

fn edit_on_both_sides(mut seed: u64) {
    let mut ui = Ui::new(false, true);
    let start = "# T\n\n| a | b |\n|---|---|\n| é1 | 2 |\n\n- [ ] x ünd [[Welcome]]\nend";
    fs::write(ui.dir.path().join("R.md"), start).unwrap();
    ui.wait(2100);
    ui.run(note("R.md"));
    ui.run(Cmd::Split);
    let keys = [
        "f6", "enter", "backspace", "delete", "ctrl-z", "ctrl-shift-z", "up", "down", "left", "right", "ctrl-home",
        "ctrl-end", "shift-left", "shift-up", "tab", "end",
    ];
    let mut random = |most: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % most
    };
    for step in 0..250 {
        match random(keys.len() + 6) {
            i if i < keys.len() => ui.keys(keys[i]),
            i => ui.type_text(["a", "é", " ", "|", "*b", "x y"][i - keys.len()]),
        }
        let texts = ui.cx.update(|cx| ui.workspace.read(cx).texts(cx));
        assert!(texts.len() == 2 && texts[0] == texts[1], "step {step}: {texts:?}");
    }
    // All of it can be taken back.
    for _ in 0..250 {
        ui.keys("ctrl-z");
    }
    ui.wait(600);
    assert_eq!(ui.read("R.md"), start);
}

#[test]
fn sides_are_independent() {
    let mut ui = Ui::new(false, true);
    let dir = ui.dir.path().to_path_buf();
    let long: String = (1..=200).map(|n| format!("**line** {n}\n\n")).collect();
    fs::write(dir.join("Long.md"), &long).unwrap();
    fs::write(dir.join("A.md"), "aaa [[B]]").unwrap();
    fs::write(dir.join("B.md"), "bbb").unwrap();
    ui.wait(2100);
    ui.run(note("Long.md"));
    ui.shot("dark-split-none");
    ui.run(Cmd::OpenBeside("A.md".into()));
    assert_eq!(ui.open_now(), "A.md");
    ui.shot("dark-split");
    // What is opened next goes where one works; a click changes that.
    ui.run(note("B.md"));
    ui.keys("alt-left");
    assert_eq!(ui.open_now(), "A.md");
    ui.click(LEFT, 300., MouseButton::Left);
    assert_eq!(ui.open_now(), "Long.md");
    ui.type_text("X");
    ui.wait(600);
    assert!(ui.read("Long.md").contains('X') && ui.read("A.md") == "aaa [[B]]");
    // Also a click beside the text, and typing goes there then.
    ui.click(RIGHT, 60., MouseButton::Left);
    assert_eq!(ui.open_now(), "A.md");
    ui.keys("ctrl-end");
    ui.type_text("Y");
    ui.wait(600);
    assert_eq!(ui.read("A.md"), "aaa [[B]]Y");
    // Tabs stay on their side.
    ui.run(Cmd::OpenInNewTab("B.md".into()));
    ui.keys("ctrl-tab");
    assert_eq!(ui.open_now(), "A.md");
    ui.keys("ctrl-tab");
    assert_eq!(ui.open_now(), "B.md");
    ui.shot("dark-split-tabs");
    ui.keys("ctrl-w");
    assert_eq!(ui.open_now(), "A.md");

    // The last tab of a side closes the split.
    ui.keys("f6");
    assert_eq!(ui.open_now(), "Long.md");
    ui.keys("ctrl-w");
    assert_eq!(ui.open_now(), "A.md");
    ui.shot("dark-split-closed");
    ui.keys("f6");
    assert_eq!(ui.open_now(), "A.md");

    // A tab dragged to the right makes a split, and back takes it away.
    ui.run(Cmd::OpenInNewTab("B.md".into()));
    ui.drag((LEFT + 160., 24.), (900., 500.));
    assert_eq!(ui.open_now(), "B.md");
    ui.keys("f6");
    assert_eq!(ui.open_now(), "A.md");
    ui.drag((RIGHT, 24.), (LEFT, 500.));
    assert_eq!(ui.open_now(), "B.md");
    ui.keys("f6");
    assert_eq!(ui.open_now(), "B.md");
    // Dragging the line between the sides.
    ui.run(Cmd::Split);
    ui.drag((662., 400.), (800., 400.));
    ui.shot("dark-split-uneven");
    ui.click(730., 300., MouseButton::Left);
    ui.type_text("Z");
    ui.shot("dark-split-blank");
}

/// Clicking into the other side must not bring up Markdown there and move the text.
#[test]
fn entering_a_side_moves_nothing() {
    let mut ui = Ui::new(false, true);
    fs::write(ui.dir.path().join("M.md"), "**bold** and `code`\n\nplain\n\nmore").unwrap();
    ui.wait(2100);
    ui.run(note("M.md"));
    ui.run(Cmd::Split);
    let first_line = |ui: &mut Ui| {
        let shot = ui.cx.capture_screenshot(ui.window).unwrap();
        image::imageops::crop_imm(&shot, 2 * 330, 2 * 160, 2 * 200, 2 * 28).to_image()
    };
    let before = first_line(&mut ui);
    let (button, position) = (MouseButton::Left, point(px(LEFT), px(230.)));
    let down = PlatformInput::MouseDown(MouseDownEvent { button, position, click_count: 1, ..Default::default() });
    ui.cx.update_window(ui.window, |_, window, cx| window.dispatch_event(down, cx)).unwrap();
    ui.settle();
    assert!(before == first_line(&mut ui), "the text changed while the button was down");
    ui.click(LEFT, 230., button);
    ui.type_text("Q");
    ui.shot("dark-split-entered");
    ui.keys("ctrl-home");
    assert!(before != first_line(&mut ui), "this looks at the wrong place");
}

/// Making room for the other side, or typing there, must not lose the place one is reading.
#[test]
fn sides_keep_their_place() {
    let mut ui = Ui::new(false, true);
    let long: String = (1..=150).map(|n| format!("Paragraph {n} {}\n\n", "with some more words ".repeat(12))).collect();
    fs::write(ui.dir.path().join("Long.md"), &long).unwrap();
    ui.wait(2100);
    ui.run(note("Long.md"));
    let place = long.find("Paragraph 75 ").unwrap();
    ui.cx.update(|cx| ui.workspace.update(cx, |w, cx| w.jump(place, cx)));
    ui.settle();
    ui.shot("dark-place-0");
    let tops = |ui: &mut Ui| ui.cx.update(|cx| ui.workspace.read(cx).tops(cx));
    let before = tops(&mut ui)[0];
    ui.run(Cmd::Split);
    ui.shot("dark-place-1");
    let after = tops(&mut ui);
    assert!(after.iter().all(|top| top.abs_diff(before) < 100), "{before} {after:?}");
    // Typing at the start of the right one moves nothing on the left.
    ui.keys("ctrl-home enter enter enter");
    let typed = tops(&mut ui);
    assert_eq!(typed[0], after[0] + 3);
    ui.shot("dark-place-2");
}

impl Ui {
    /// Starts with a settings file, for `restart`.
    fn stored(config: &Path) -> Ui {
        Ui::sized(Settings::load(config.join("state.json")), true, 1280.)
    }

    /// Ends without a chance to save, like a crash, and starts again.
    fn restart(self, config: &Path) -> Ui {
        let Ui { cx, window, workspace, dir } = self;
        let _ = window;
        drop(workspace);
        std::mem::forget(cx);
        Ui::start(Settings::load(config.join("state.json")), true, 1280., dir)
    }

    fn session(&mut self) -> Session {
        self.cx.update(|cx| self.workspace.read(cx).session(cx))
    }
}

#[test]
fn everything_is_where_it_was_after_a_restart() {
    let config = tempfile::tempdir().unwrap();
    let mut ui = Ui::stored(config.path());
    let dir = ui.dir.path().to_path_buf();
    let long: String = (1..=150).map(|n| format!("Paragraph {n} {}\n\n", "with some more words ".repeat(12))).collect();
    fs::write(dir.join("Long.md"), &long).unwrap();
    fs::write(dir.join("Gone.md"), "x").unwrap();
    let with_pdf = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/pdfium").exists();
    let pages: Vec<_> = (1..=40).map(|n| format!("This is page {n}")).collect();
    fs::write(dir.join("Paper.pdf"), pdf(&pages)).unwrap();
    ui.wait(2100);
    ui.run(note("Gone.md"));
    ui.run(Cmd::OpenInNewTab("Welcome.md".into()));
    ui.run(Cmd::OpenInNewTab("Long.md".into()));
    ui.cx.update(|cx| ui.workspace.update(cx, |w, cx| w.jump(long.find("Paragraph 75 ").unwrap() + 5, cx)));
    ui.settle();
    ui.run(Cmd::OpenBeside("Paper.pdf".into()));
    if with_pdf {
        ui.drawn();
        ui.keys("pagedown pagedown pagedown ctrl-= ctrl-= down");
        ui.drawn();
    }
    ui.drag((662., 400.), (720., 400.));
    ui.run(Cmd::ToggleRight);
    ui.wait(2100);
    ui.shot("dark-restart-before");
    let before = ui.session();
    assert!(before.tabs.len() == 4 && before.right.is_none() && before.tabs[2].text.top.is_some());
    fs::remove_file(dir.join("Gone.md")).unwrap();

    let mut ui = ui.restart(config.path());
    if with_pdf {
        ui.drawn();
        assert!(ui.page().0 > 1);
    }
    ui.shot("dark-restart-after");
    assert_eq!(ui.open_now(), "Paper.pdf");
    let mut after = ui.session();
    // Only what is gone is missing.
    after.tabs.insert(0, before.tabs[0].clone());
    (after.active, after.beside) = (after.active + 1, after.beside + 1);
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    for (a, b) in before.tabs.iter().zip(&mut after.tabs) {
        if let (Some(a), Some(b)) = (&a.pdf, &mut b.pdf) {
            assert!(near(a.down, b.down) && near(a.across, b.across) && near(a.zoom, b.zoom), "{a:?} {b:?}");
            *b = a.clone();
        }
    }
    assert_eq!(before, after);
    // The caret is where it was, ready to type.
    ui.keys("f6");
    ui.type_text("HERE");
    ui.wait(600);
    assert!(ui.read("Long.md").contains("ParagHEREraph 75 "));

    // Turned off, a vault opens empty.
    ui.run(Cmd::Set(option("Go on where you left off"), 0));
    ui.wait(2100);
    let mut ui = ui.restart(config.path());
    assert_eq!(ui.session().tabs, []);
}

#[test]
fn vaults_switch_back_and_forth() {
    let config = tempfile::tempdir().unwrap();
    let mut ui = Ui::stored(config.path());
    let first = fs::canonicalize(ui.dir.path()).unwrap();
    let other = tempfile::tempdir().unwrap();
    let second = fs::canonicalize(other.path()).unwrap().join("Second project");
    fs::create_dir(&second).unwrap();
    fs::write(second.join("Two.md"), "two").unwrap();
    ui.run(note("Welcome.md"));
    ui.run(Cmd::OpenBeside("Reference/Formatting.md".into()));
    ui.keys("ctrl-end");
    let there = ui.session();
    // Typed right before switching: it has to arrive in the vault it was typed in.
    ui.type_text("last words");
    ui.run(Cmd::GoToVault(second.clone()));
    assert!(fs::read_to_string(first.join("Reference/Formatting.md")).unwrap().ends_with("last words"));
    assert_eq!(ui.session().tabs, []);
    ui.run(note("Two.md"));
    ui.keys("ctrl-end");
    ui.type_text("!");
    ui.keys("ctrl-shift-o");
    ui.shot("dark-vaults");
    ui.keys("enter");
    let back = ui.session();
    assert_eq!((back.vault.clone(), back.tabs.len(), back.active, back.beside), (first.clone(), 2, there.active, there.beside));
    assert!(back.tabs[1].right && ui.open_now() == "Reference/Formatting.md");
    ui.shot("dark-vaults-back");
    ui.keys("ctrl-shift-o enter");
    assert_eq!(ui.open_now(), "Two.md");
    ui.type_text("?");
    ui.wait(600);
    assert_eq!(fs::read_to_string(second.join("Two.md")).unwrap(), "two!?");
    // Typing part of the name finds one; a vault that is gone is not offered.
    fs::remove_dir_all(&second).unwrap();
    ui.run(Cmd::GoToVault(first.clone()));
    assert_eq!(ui.session().vault, first);
    ui.run(Cmd::GoToVault(second));
    assert_eq!(ui.session().vault, first);
}

fn option(title: &str) -> usize {
    rubsidian::settings::OPTIONS.iter().position(|o| o.title == title).unwrap()
}

#[test]
fn settings_change_how_the_app_works() {
    let mut ui = Ui::new(false, true);
    ui.run(note("Reference/Formatting.md"));
    ui.keys("ctrl-,");
    ui.shot("dark-settings");
    // The sections are in the list on the left, see the screenshot.
    ui.click(300., 301., MouseButton::Left);
    ui.shot("dark-settings-images");
    ui.run(Cmd::Set(option("Save pasted images in"), 3));
    ui.run(Cmd::Set(option("Name pasted images"), 1));
    ui.run(Cmd::Set(option("Save pasted images as"), 1));
    ui.run(Cmd::Set(option("Link pasted images as"), 1));
    ui.shot("dark-settings-folder");
    // The folder is the second row now.
    ui.click(900., 264., MouseButton::Left);
    ui.keys("ctrl-a");
    ui.type_text("../x");
    ui.shot("dark-settings-wrong");
    ui.keys("ctrl-a");
    ui.type_text("pics");
    ui.click(900., 203., MouseButton::Left);
    ui.shot("dark-settings-menu");
    ui.keys("escape escape");
    ui.shot("dark-settings-closed");

    let mut bytes = std::io::Cursor::new(Vec::new());
    picture(40, 30, [90, 170, 120, 255]).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    ui.run(Cmd::CreateNamed("Sub/T".into()));
    ui.copy_item(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, bytes.into_inner())));
    ui.keys("ctrl-v");
    ui.wait(600);
    let names = ui.pasted("Sub/pics");
    assert!(names.len() == 1 && names[0].starts_with("T 20") && names[0].ends_with(".webp"), "{names:?}");
    let saved = image::open(ui.dir.path().join("Sub/pics").join(&names[0])).unwrap().to_rgba8();
    assert_eq!((saved.dimensions(), saved.get_pixel(5, 5).0), ((40, 30), [90, 170, 120, 255]));
    assert!(ui.read("Sub/T.md").contains("](pics/T%2020"), "{}", ui.read("Sub/T.md"));

    // Reading view: typing into an opened note does nothing, new notes still take text.
    ui.run(Cmd::Set(option("Open notes in"), 2));
    let before = ui.read("Welcome.md");
    ui.run(note("Welcome.md"));
    ui.type_text("x");
    ui.wait(600);
    assert_eq!(ui.read("Welcome.md"), before);
    ui.run(Cmd::CreateNamed("New".into()));
    ui.type_text("x");
    ui.wait(600);
    assert_eq!(ui.read("New.md"), "x");

    ui.run(Cmd::Set(option("Open notes in"), 1));
    ui.run(Cmd::Set(option("Text size"), 22));
    ui.run(Cmd::Set(option("Limit line length"), 0));
    ui.run(Cmd::Set(option("Theme"), 1));
    ui.run(note("Reference/Formatting.md"));
    ui.keys("pagedown");
    ui.shot("light-big");
}

#[test]
fn backspace_takes_off_list_markers() {
    let mut ui = open_text("- one\n    - two\n- [ ] three");
    ui.keys("down backspace");
    assert_eq!(edited(&mut ui), "- one\n- two\n- [ ] three");
    ui.keys("backspace down backspace");
    assert_eq!(edited(&mut ui), "- one\ntwo\nthree");
}

/// Whatever is pressed, pipes only ever appear in rows of intact tables.
#[test]
fn random_editing_never_breaks_a_table() {
    let text = "ab\n\n| é | b c | [[x\\|y]] |\n|---|:-:|---|\n| $x$ | **d** |  |\n| | | f\n\n- li\n\nz | w\n-|-\n1 | 2\nend";
    const KEYS: &[&str] = &[
        "left", "right", "up", "down", "home", "end", "ctrl-left", "ctrl-right", "shift-left", "shift-right",
        "shift-up", "shift-down", "ctrl-shift-right", "backspace", "delete", "ctrl-backspace", "ctrl-delete",
        "enter", "tab", "shift-tab", "ctrl-x", "ctrl-v", "ctrl-b", "ctrl-z", "ctrl-shift-z", "pageup", "pagedown",
    ];
    for seed in 1..=6u64 {
        let mut ui = open_text(text);
        let mut state = seed.wrapping_mul(0x9E3779B97F4A7C15);
        let mut log = Vec::new();
        for step in 0..160 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let pick = (state % 40) as usize;
            match KEYS.get(pick) {
                Some(key) => {
                    log.push(*key);
                    ui.keys(key);
                }
                None => {
                    let typed = ["q", " ", "é", "*", "`"][pick % 5];
                    log.push(typed);
                    ui.type_text(typed);
                }
            }
            if step % 8 == 7 {
                let now = edited(&mut ui);
                let contexts = markdown::contexts(&now);
                for (line, ctx) in now.split('\n').zip(&contexts) {
                    let table = matches!(ctx.block, markdown::Block::Table { .. });
                    assert!(table || markdown::slots(line).len() < 2, "seed {seed} {log:?}\n{now}");
                    if let markdown::Block::Table { columns } = ctx.block {
                        assert!(markdown::slots(line).len() <= columns, "seed {seed} {log:?}\n{now}");
                    }
                }
            }
        }
    }
}

/// Films the tour in the README: `DEMO=<dir>` gets numbered frames and `frames.txt`, which
/// `assets/demo/make.py` turns into the GIF.
struct Film {
    ui: Ui,
    dir: PathBuf,
    caption: &'static str,
    frames: Vec<String>,
}

impl Film {
    fn hold(&mut self, ms: u32) {
        let image = self.ui.cx.capture_screenshot(self.ui.window).unwrap();
        let name = format!("{:04}.png", self.frames.len());
        let small = image::imageops::thumbnail(&image, 1100, 820);
        small.save(self.dir.join(&name)).unwrap();
        self.frames.push(format!("{name}\t{ms}\t{}", self.caption));
    }

    fn write(&mut self, text: &str) {
        for c in text.chars() {
            self.ui.type_text(&c.to_string());
            self.hold(50);
        }
    }

    fn press(&mut self, key: &'static str, ms: u32) {
        self.ui.keys(key);
        self.hold(ms);
    }

    /// Moves the mouse along these places with the button held.
    fn drag(&mut self, places: &[(f32, f32)]) {
        let button = MouseButton::Left;
        for step in 0..=places.len() {
            let (x, y) = places[step.min(places.len() - 1)];
            let position = point(px(x), px(y));
            let event = if step == 0 {
                PlatformInput::MouseDown(MouseDownEvent { button, position, click_count: 1, ..Default::default() })
            } else if step == places.len() {
                PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 1, ..Default::default() })
            } else {
                PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: Some(button), ..Default::default() })
            };
            self.ui.cx.update_window(self.ui.window, |_, window, cx| window.dispatch_event(event, cx)).unwrap();
            self.ui.settle();
            self.hold(45);
        }
    }

    /// Moves the mouse over the PDF with the button held, `from` the left edge of a line to its right.
    fn select(&mut self, y: f32, from: f32, to: f32) {
        let button = MouseButton::Left;
        for step in 0..=9 {
            let position = point(px(from + (to - from) * step as f32 / 8.), px(y));
            let event = match step {
                0 => PlatformInput::MouseDown(MouseDownEvent { button, position, click_count: 1, ..Default::default() }),
                9 => PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 1, ..Default::default() }),
                _ => PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: Some(button), ..Default::default() }),
            };
            self.ui.cx.update_window(self.ui.window, |_, window, cx| window.dispatch_event(event, cx)).unwrap();
            self.ui.settle();
            self.hold(70);
        }
    }
}

/// A short paper to read in the tour.
fn paper() -> Vec<u8> {
    let text = |lines: &[&str]| lines.iter().map(|line| format!("({line}) Tj 0 -21 Td ")).collect::<String>();
    let ellipse = |x: f32, y: f32, w: f32, h: f32| {
        let (a, b) = (w * 0.5523, h * 0.5523);
        format!(
            "{} {y} m {} {} {} {} {x} {} c {} {} {} {} {} {y} c {} {} {} {} {x} {} c {} {} {} {} {} {y} c ",
            x + w, x + w, y + b, x + a, y + h, y + h, x - a, y + h, x - w, y + b, x - w,
            x - w, y - b, x - a, y - h, y - h, x + a, y - h, x + w, y - b, x + w
        )
    };
    let first = format!(
        "BT 0.11 0.10 0.09 rg /B 27 Tf 36 530 Td (Orbits, briefly) Tj /F 14.5 Tf 0 -40 Td {} ET \
         1.2 w 0.45 G {} S 0.89 0.65 0.21 rg {} f 0.72 0.31 0.16 rg {} f \
         BT 0.45 g /F 11.5 Tf 36 178 Td (Figure 1. The Sun sits at one focus.) Tj ET \
         BT 0.11 0.10 0.09 rg /F 14.5 Tf 36 140 Td {} ET",
        text(&["Planets move in ellipses around the Sun.", "The closer one gets, the faster it goes, so", "equal times sweep out equal areas."]),
        ellipse(210., 300., 150., 88.), ellipse(302., 300., 15., 15.), ellipse(94., 356., 7., 7.),
        text(&["Most of these ellipses are nearly circles.", "That of Mercury is the most stretched."]),
    );
    let second = format!(
        "BT 0.11 0.10 0.09 rg /B 20 Tf 36 530 Td (How long is a year?) Tj /F 14.5 Tf 0 -36 Td {} ET",
        text(&["The square of the period grows with the", "cube of the distance to the Sun.", "", "Mercury      88 days", "Earth          365 days", "Mars           687 days"]),
    );
    pdf_of((420, 594), &[first, second])
}

#[test]
fn films_the_demo() {
    let Some(dir) = std::env::var_os("DEMO").map(PathBuf::from) else { return };
    let config = tempfile::tempdir().unwrap();
    let mut ui = Ui::sized(Settings::load(config.path().join("state.json")), false, 1100.);
    let home = ui.dir.path().to_path_buf();
    // The list of vaults shows where they are. SAFETY: nothing else reads it at this moment.
    unsafe { std::env::set_var("HOME", &home) };
    let (vault, garden) = (home.join("My vault"), home.join("Garden journal"));
    copy_sample(&vault);
    fs::write(vault.join("Orbits.pdf"), paper()).unwrap();
    fs::create_dir(&garden).unwrap();
    fs::write(garden.join("April.md"), "## This week\n\n- [x] Order seeds\n- [x] Mend the fence\n- [ ] Sow basil, see [[Beds]]\n- [ ] Water the tomatoes\n\n> [!tip] Frost\n> Cover the seedlings on cold nights.\n").unwrap();
    fs::write(garden.join("Beds.md"), "| Bed | Now | Next |\n|---|---|---|\n| North | Peas | Kale |\n| South | Tomato | Garlic |\n\nEach bed is **1.2 m** wide.\n").unwrap();
    // This one was used before, with a note on each side.
    ui.run(Cmd::GoToVault(garden));
    ui.run(note("April.md"));
    ui.run(Cmd::OpenBeside("Beds.md".into()));
    ui.run(Cmd::ToggleRight);
    ui.run(Cmd::GoToVault(vault));
    ui.run(Cmd::ToggleRight);
    let mut film = Film { ui, dir, caption: "Rubsidian: a native Markdown vault editor", frames: vec![] };
    film.hold(1500);

    film.caption = "Markdown is styled as you type";
    film.ui.run(Cmd::CreateNamed("Orbit notes".into()));
    film.hold(500);
    film.write("## Getting started");
    film.press("enter", 200);
    film.write("Some **bold** text and `code`, linked to ");
    film.caption = "Link notes with completion";
    film.write("[[Gar");
    film.hold(900);
    film.press("enter", 700);
    film.press("enter", 100);

    film.caption = "LaTeX formulas, with a preview while you write";
    film.write("$$\\int_0^1 x^2\\,dx = \\frac{1}{3}$$");
    film.hold(700);
    film.press("enter", 1200);

    film.caption = "Tables are edited in place";
    film.ui.run(Cmd::Editor(Op::InsertTable));
    film.hold(500);
    for (i, cell) in ["Planet", "Moons", "Mars", "2"].into_iter().enumerate() {
        if i > 0 {
            film.press("tab", 250);
        }
        film.write(cell);
    }
    film.hold(500);
    film.press("down", 900);

    film.caption = "Paste images with Ctrl+V; they are saved in the vault";
    let logo = image::load_from_memory(rubsidian::assets::LOGO).unwrap().thumbnail(130, 130).to_rgba8();
    let mut png = std::io::Cursor::new(Vec::new());
    logo.write_to(&mut png, image::ImageFormat::Png).unwrap();
    film.ui.copy_item(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, png.into_inner())));
    film.press("enter", 300);
    film.press("ctrl-v", 1300);
    film.press("enter", 300);

    film.caption = "Draw on a board: sticky notes come one after another with Tab";
    film.ui.run(Cmd::ToggleRight);
    film.ui.keys("ctrl-t");
    film.ui.run(Cmd::NewDrawingHere);
    film.hold(600);
    film.ui.keys("n");
    film.ui.click(620., 270., MouseButton::Left);
    film.hold(250);
    film.write("Which planet next?");
    film.press("tab", 250);
    film.write("Mars has two moons");
    film.press("escape", 250);
    film.ui.draw(board::Op::Look(Look::Paper(4)));
    film.hold(600);
    film.caption = "The plus adds a connected one";
    film.ui.click(800., 379., MouseButton::Left);
    film.hold(350);
    film.write("Phobos and Deimos");
    film.press("escape", 200);
    film.press("escape", 700);
    film.caption = "Shapes, arrows, and a pen for the rest";
    film.ui.keys("o");
    film.drag(&(0..=10).map(|i| (505. + 18. * i as f32, 440. + 17. * i as f32)).collect::<Vec<_>>());
    film.press("escape", 100);
    film.ui.keys("p");
    film.ui.draw(board::Op::Look(Look::Ink(2)));
    // A sun in one stroke.
    film.drag(&(0..=48).map(|i| {
        let (turn, far) = (i as f32 / 48. * std::f32::consts::TAU, if i % 4 < 2 { 40. } else { 24. });
        (595. + far * turn.cos(), 525. + far * turn.sin())
    }).collect::<Vec<_>>());
    film.hold(500);
    film.caption = "Pictures can be pasted here too";
    film.ui.keys("v");
    film.ui.click(1000., 460., MouseButton::Left);
    film.press("ctrl-v", 300);
    film.press("escape", 1300);
    film.caption = "Show the drawing in a note";
    film.press("ctrl-w", 500);
    film.write("![[Drawing.excalidraw]]");
    film.press("enter", 2200);

    film.caption = "Open a PDF next to your notes";
    film.press("ctrl-\\", 800);
    film.press("ctrl-o", 300);
    film.write("orbits");
    film.hold(500);
    film.ui.keys("enter");
    film.ui.drawn();
    film.hold(1700);
    film.caption = "Copy from one side to the other";
    film.select(176., 757., 1010.);
    film.hold(500);
    film.ui.keys("ctrl-c");
    assert_eq!(film.ui.copied(), "Planets move in ellipses around the Sun.");
    film.press("f6", 500);
    film.write("> ");
    film.press("ctrl-v", 1500);

    film.caption = "Switch between vaults with Ctrl+Shift+O";
    film.press("ctrl-shift-o", 1300);
    film.press("enter", 1900);
    film.caption = "Each one opens the way you left it";
    film.press("ctrl-shift-o", 700);
    film.ui.keys("enter");
    film.ui.drawn_beside();
    film.hold(2200);

    film.caption = "Make it yours in the settings";
    film.press("ctrl-,", 1500);
    let theme = option("Theme");
    film.ui.run(Cmd::Set(theme, 1));
    film.hold(1300);
    film.press("escape", 2200);
    fs::write(film.dir.join("frames.txt"), film.frames.join("\n")).unwrap();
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
                if name.to_string_lossy().ends_with(".pdf") {
                    ui.drawn();
                }
                ui.shot(&format!("given-{layout}-{}-{page}", name.to_string_lossy()));
                ui.keys("pagedown");
            }
            ui.run(Cmd::ToggleReading);
        }
    }
}

/// Answers requests for these files, like the releases on GitHub.
#[cfg(unix)]
fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let lines: Vec<_> = BufReader::new(&stream).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let path = lines[0].split(' ').nth(1).unwrap_or("");
            let (status, body) = match files.iter().find(|(name, _)| *name == path) {
                Some((_, body)) => ("200 OK", body.as_slice()),
                None => ("404 Not Found", &b""[..]),
            };
            let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(body)).ok();
        }
    });
    address
}

#[cfg(unix)]
#[test]
fn updates_only_when_told_to() {
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use rubsidian::update::{Place, Updater, Version};
    use std::process::Command;

    // An installed program, and a release that replaces it.
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join(".local/bin/rubsidian");
    fs::create_dir_all(installed.parent().unwrap()).unwrap();
    fs::write(&installed, "old").unwrap();
    let new = dir.path().join("rubsidian-new");
    fs::create_dir(&new).unwrap();
    fs::write(new.join("rubsidian"), "#!/bin/sh\necho rubsidian 99.1.0\n").unwrap();
    fs::write(new.join("install-linux.sh"), "cp rubsidian \"$HOME/.local/bin/rubsidian\"").unwrap();
    assert!(Command::new("chmod").arg("+x").arg(new.join("rubsidian")).status().unwrap().success());
    let file = dir.path().join("new.tar.gz");
    assert!(Command::new("tar").arg("czf").arg(&file).arg("-C").arg(dir.path()).arg("rubsidian-new").status().unwrap().success());
    let file = fs::read(file).unwrap();
    let hash = |bytes: &[u8]| -> String {
        ring::digest::digest(&ring::digest::SHA256, bytes).as_ref().iter().map(|b| format!("{b:02x}")).collect()
    };
    let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    let release = |hash: String| {
        let list = format!("version 99.1.0\n{hash}  new.tar.gz\n");
        serve(vec![
            ("/latest/download/update.txt.sig", pair.sign(list.as_bytes()).as_ref().to_vec()),
            ("/latest/download/update.txt", list.into_bytes()),
            ("/download/v99.1.0/new.tar.gz", file.clone()),
        ])
    };
    let updater = |releases: String, place: Place| Updater {
        releases,
        key: pair.public_key().as_ref().to_vec(),
        file: "new.tar.gz".into(),
        place,
        version: Version::this(),
        dir: dir.path().join("update"),
    };
    let start = |ui: &mut Ui, updater: Updater| {
        let workspace = ui.workspace.clone();
        ui.cx.update(|cx| workspace.update(cx, |w, cx| w.updates_from(Some(updater), cx)));
    };
    let offered = |ui: &mut Ui| {
        let workspace = ui.workspace.clone();
        ui.cx.update(|cx| workspace.read(cx).offered().map(|version| version.to_string()))
    };
    let script = Place::Script(installed.clone());

    let mut ui = Ui::new(false, true);
    ui.run(note("Welcome.md"));
    start(&mut ui, updater(release(hash(&file)), script.clone()));
    assert_eq!(offered(&mut ui), None);
    ui.wait(11_000);
    assert_eq!(offered(&mut ui).as_deref(), Some("99.1.0"));
    ui.shot("dark-update");
    // Turned down: nothing changes, and it is not brought up again by itself, but it is when asked.
    ui.run(Cmd::UpdateLater);
    ui.wait(2 * 60 * 60 * 1000);
    assert_eq!((offered(&mut ui), fs::read_to_string(&installed).unwrap().as_str()), (None, "old"));
    ui.run(Cmd::CheckForUpdates);
    assert_eq!(offered(&mut ui).as_deref(), Some("99.1.0"));
    // What was just typed is in the file before the program is replaced.
    ui.run(Cmd::CreateNamed("Typed".into()));
    ui.type_text("hello");
    ui.run(Cmd::Update);
    ui.wait(1000);
    assert!(fs::read_to_string(&installed).unwrap().contains("99.1.0"));
    assert_eq!(ui.read("Typed.md"), "hello");

    // A file that is not the signed one is refused.
    fs::write(&installed, "old").unwrap();
    let mut ui = Ui::new(true, true);
    start(&mut ui, updater(release(hash(b"other")), script.clone()));
    ui.run(Cmd::CheckForUpdates);
    ui.shot("light-update");
    ui.run(Cmd::Update);
    ui.wait(1000);
    ui.shot("light-update-failed");
    assert_eq!(fs::read_to_string(&installed).unwrap(), "old");

    // Switched off, it is quiet; so is a copy that a package manager looks after.
    for (updates, place) in [(false, script), (true, Place::Foreign)] {
        let mut ui = Ui::sized(Settings { updates, ..Default::default() }, true, 1280.);
        start(&mut ui, updater(release(hash(&file)), place));
        ui.wait(11_000);
        assert_eq!(offered(&mut ui), None);
        ui.run(Cmd::CheckForUpdates);
        assert_eq!(offered(&mut ui).as_deref(), Some("99.1.0"));
    }
    ui.run(Cmd::Settings);
    ui.shot("light-settings-general");
}

impl Ui {
    /// Presses the mouse, moves it through the places and lets go.
    fn drag_along(&mut self, places: &[(f32, f32)]) {
        let button = MouseButton::Left;
        let at = |(x, y): (f32, f32)| point(px(x), px(y));
        let mut events = vec![PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: at(places[0]),
            click_count: 1,
            ..Default::default()
        })];
        events.extend(places[1..].iter().map(|to| {
            PlatformInput::MouseMove(MouseMoveEvent { position: at(*to), pressed_button: Some(button), ..Default::default() })
        }));
        let position = at(places[places.len() - 1]);
        events.push(PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 1, ..Default::default() }));
        for event in events {
            self.cx.update_window(self.window, |_, window, cx| window.dispatch_event(event, cx)).unwrap();
            self.settle();
        }
    }

    fn double_click(&mut self, x: f32, y: f32) {
        let (button, position) = (MouseButton::Left, point(px(x), px(y)));
        for event in [
            PlatformInput::MouseDown(MouseDownEvent { button, position, click_count: 2, ..Default::default() }),
            PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 2, ..Default::default() }),
        ] {
            self.cx.update_window(self.window, |_, window, cx| window.dispatch_event(event, cx)).unwrap();
            self.settle();
        }
    }

    /// What is in a drawing on disk, once it is saved.
    fn elements(&mut self, path: &str) -> Vec<serde_json::Value> {
        self.wait(600);
        let file: serde_json::Value = serde_json::from_str(&self.read(path)).unwrap();
        file["elements"].as_array().unwrap().clone()
    }

    fn draw(&mut self, op: board::Op) {
        self.run(Cmd::Draw(op));
    }
}

const DRAWING: &str = "Drawing.excalidraw";

#[test]
fn drawings_are_made_with_the_mouse() {
    let mut ui = Ui::new(false, true);
    ui.run(Cmd::NewDrawingHere);
    ui.shot("dark-drawing-empty");
    let number = |value: &serde_json::Value| value.as_f64().unwrap();

    // Two shapes with text, and an arrow that sticks to both.
    ui.keys("r");
    ui.drag_along(&[(560., 250.), (600., 300.), (720., 340.)]);
    ui.keys("enter");
    ui.type_text("Seeds");
    ui.keys("escape");
    ui.draw(board::Op::Tool(Tool::Ellipse));
    ui.drag_along(&[(800., 420.), (850., 450.), (960., 520.)]);
    ui.double_click(880., 470.);
    ui.type_text("Plants");
    ui.keys("escape");
    ui.keys("a");
    ui.drag_along(&[(640., 300.), (700., 350.), (860., 460.)]);
    let all = ui.elements(DRAWING);
    let kinds: Vec<_> = all.iter().map(|e| e["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["rectangle", "text", "ellipse", "text", "arrow"]);
    assert_eq!(all[1]["text"], "Seeds");
    assert_eq!(all[1]["containerId"], all[0]["id"]);
    assert_eq!(all[4]["startBinding"]["elementId"], all[0]["id"]);
    assert_eq!(all[4]["endBinding"]["elementId"], all[2]["id"]);
    assert_eq!(all[0]["boundElements"].as_array().unwrap().len(), 2);

    // Moving a shape takes its text and the arrow along.
    let end = |all: &[serde_json::Value]| number(&all[4]["x"]) + number(&all[4]["points"][1][0]);
    ui.keys("escape");
    ui.drag_along(&[(805., 470.), (850., 450.), (905., 470.)]);
    let moved = ui.elements(DRAWING);
    assert_eq!(number(&moved[2]["x"]) - number(&all[2]["x"]), 100.);
    assert_eq!(number(&moved[3]["x"]) - number(&all[3]["x"]), 100.);
    assert!(end(&moved) > end(&all) + 40.);
    ui.shot("dark-drawing-arrow");

    // The pen, text of its own, and looks.
    ui.keys("escape p");
    let wave: Vec<_> = (0..60).map(|i| (560. + i as f32 * 4., 620. + (i as f32 / 6.).sin() * 30.)).collect();
    ui.drag_along(&wave);
    ui.keys("t");
    ui.click(560., 440., MouseButton::Left);
    ui.type_text("one");
    ui.keys("enter");
    ui.type_text("two");
    ui.keys("escape");
    let all = ui.elements(DRAWING);
    assert_eq!(all[5]["type"], "freedraw");
    assert!(all[5]["points"].as_array().unwrap().len() > 50);
    assert_eq!(all[6]["text"], "one\ntwo");
    ui.keys("escape");
    ui.click(560., 300., MouseButton::Left);
    ui.draw(board::Op::Look(Look::Fill(1)));
    ui.draw(board::Op::Look(Look::Ink(1)));
    ui.shot("dark-drawing-looks");
    assert_eq!(ui.elements(DRAWING)[0]["backgroundColor"], "#f6d5c5");

    // Escape closes a menu. A save in the middle of a drag stores nothing half done.
    let done = ui.elements(DRAWING);
    ui.click(640., 300., MouseButton::Right);
    ui.shot("dark-drawing-menu");
    ui.keys("escape");
    ui.shot("dark-drawing-menu-closed");
    ui.keys("t");
    ui.click(560., 540., MouseButton::Left);
    ui.type_text("x");
    ui.keys("escape r");
    let down = MouseDownEvent { button: MouseButton::Left, position: point(px(700.), px(560.)), click_count: 1, ..Default::default() };
    ui.cx.update_window(ui.window, |_, window, cx| window.dispatch_event(PlatformInput::MouseDown(down), cx)).unwrap();
    assert_eq!(ui.elements(DRAWING).len(), done.len() + 1);
    ui.click(700., 560., MouseButton::Left);
    ui.keys("escape ctrl-z");
    assert_eq!(ui.elements(DRAWING), done);

    // Undo goes back through all of it, and redo forward again.
    let done = ui.elements(DRAWING);
    for _ in 0..12 {
        ui.keys("ctrl-z");
    }
    assert!(ui.elements(DRAWING).is_empty());
    // One less than there are, as the last one was undone before.
    for _ in 0..10 {
        ui.keys("ctrl-shift-z");
    }
    assert_eq!(ui.elements(DRAWING), done);

    // The eraser takes a shape with its text; the arrow lets go.
    ui.keys("e");
    ui.drag_along(&[(540., 280.), (580., 280.)]);
    let left = ui.elements(DRAWING);
    assert_eq!(left.len(), done.len() - 2);
    assert!(left.iter().find(|e| e["type"] == "arrow").unwrap()["startBinding"].is_null());
    ui.run(Cmd::ToggleTheme);
    ui.shot("light-drawing");
}

#[test]
fn drawings_are_resized_turned_and_copied() {
    let mut ui = Ui::new(false, true);
    ui.run(Cmd::NewDrawingHere);
    let number = |value: &serde_json::Value| value.as_f64().unwrap();
    ui.keys("d");
    ui.drag_along(&[(600., 300.), (700., 400.), (760., 420.)]);
    ui.keys("enter");
    ui.type_text("turned about");
    ui.keys("escape");
    let old = ui.elements(DRAWING);
    // The corner handle sits just outside.
    ui.drag_along(&[(765., 425.), (800., 450.), (825., 485.)]);
    let new = ui.elements(DRAWING);
    assert_eq!(new[0]["x"], old[0]["x"]);
    assert_eq!(number(&new[0]["width"]), 225.);
    assert_eq!(number(&new[0]["height"]), 185.);
    // The handle at the bottom left turns it.
    ui.drag_along(&[(577., 508.), (570., 400.), (605., 300.)]);
    let new = ui.elements(DRAWING);
    assert!((number(&new[0]["angle"]) - 1.42).abs() < 0.05, "{}", new[0]["angle"]);
    assert_eq!(new[1]["angle"], new[0]["angle"]);
    ui.shot("dark-drawing-turned");

    ui.keys("ctrl-a ctrl-c ctrl-v ctrl-d");
    let all = ui.elements(DRAWING);
    assert_eq!(all.len(), 6);
    assert_eq!(all[5]["containerId"], all[4]["id"]);
    ui.keys("delete ctrl-a delete");
    assert!(ui.elements(DRAWING).is_empty());
}

#[test]
fn drawings_show_in_notes_and_come_back() {
    let mut ui = Ui::new(false, true);
    ui.run(Cmd::NewDrawingHere);
    ui.keys("r");
    ui.drag_along(&[(560., 250.), (600., 300.), (760., 400.)]);
    ui.keys("enter");
    ui.type_text("shown in a note, also when it is long");
    ui.keys("escape");
    ui.wait(600);
    fs::write(ui.dir.path().join("Note.md"), "above\n\n![[Drawing.excalidraw]]\n\nbelow\n").unwrap();
    ui.wait(2100);
    ui.run(Cmd::OpenBeside("Note.md".into()));
    ui.shot("dark-drawing-embed");

    // The same drawing on both sides stays the same.
    ui.run(Cmd::OpenBeside(DRAWING.into()));
    ui.run(Cmd::OtherSide);
    ui.run(note(DRAWING));
    ui.keys("ctrl-a delete");
    assert!(ui.elements(DRAWING).is_empty());
    ui.run(Cmd::OtherSide);
    ui.keys("ctrl-z");
    assert_eq!(ui.elements(DRAWING).len(), 2);
    ui.shot("dark-drawing-split");
    let texts = ui.read(DRAWING);

    // Renaming keeps the link.
    ui.run(Cmd::Rename(DRAWING.into()));
    ui.keys("ctrl-a");
    ui.type_text("Plan");
    ui.keys("enter");
    assert_eq!(ui.read("Plan.excalidraw"), texts);
    assert!(ui.read("Note.md").contains("![[Plan.excalidraw]]"));
}

#[test]
fn drawings_are_never_lost() {
    let mut ui = Ui::new(false, true);
    let path = ui.dir.path().join("Broken.excalidraw");
    fs::write(&path, "{ not a drawing").unwrap();
    ui.wait(2100);
    ui.run(note("Broken.excalidraw"));
    ui.shot("dark-drawing-broken");
    ui.keys("r");
    ui.drag_along(&[(560., 250.), (700., 400.)]);
    ui.type_text("abc");
    ui.keys("ctrl-v delete ctrl-s");
    ui.wait(2100);
    assert_eq!(ui.read("Broken.excalidraw"), "{ not a drawing");

    // Another program writes while something here is not saved yet.
    ui.run(Cmd::NewDrawingHere);
    ui.keys("r");
    ui.drag_along(&[(560., 250.), (600., 300.), (760., 400.)]);
    let theirs = r#"{"type":"excalidraw","elements":[]}"#;
    fs::write(ui.dir.path().join(DRAWING), theirs).unwrap();
    assert_eq!(ui.elements(DRAWING).len(), 1);
    assert_eq!(ui.read("Drawing (conflict).excalidraw"), theirs);
    // And while nothing is.
    fs::write(ui.dir.path().join(DRAWING), theirs).unwrap();
    ui.wait(2100);
    ui.keys("o");
    ui.drag_along(&[(560., 250.), (600., 300.), (760., 400.)]);
    let all = ui.elements(DRAWING);
    assert_eq!((all.len(), all[0]["type"].as_str()), (1, Some("ellipse")));
}

#[test]
fn big_drawings_stay_responsive() {
    let mut ui = Ui::new(false, true);
    let mut elements = vec![];
    for i in 0..600 {
        let (x, y) = (i % 30 * 60, i / 30 * 50);
        let kind = ["rectangle", "ellipse", "diamond"][i % 3];
        elements.push(serde_json::json!({ "id": format!("e{i}"), "type": kind, "x": x, "y": y, "width": 45, "height": 35, "seed": i }));
    }
    let points: Vec<_> = (0..2000).map(|i| [i as f64, (i as f64 / 20.).sin() * 200. + 500.]).collect();
    elements.push(serde_json::json!({ "id": "pen", "type": "freedraw", "x": 0, "y": 0, "points": points }));
    let file = serde_json::json!({ "type": "excalidraw", "elements": elements });
    fs::write(ui.dir.path().join("Big.excalidraw"), file.to_string()).unwrap();
    ui.wait(2100);
    ui.run(note("Big.excalidraw"));
    ui.shot("dark-drawing-big");
    let start = std::time::Instant::now();
    for _ in 0..10 {
        ui.cx.update_window(ui.window, |_, window, cx| {
            window.refresh();
            let arena = window.draw(cx);
            arena.clear(cx)
        }).unwrap();
    }
    let each = start.elapsed() / 10;
    println!("per frame with 600 shapes: {each:?}");
    assert!(each < Duration::from_millis(250), "{each:?}");
}

#[test]
fn drawings_keep_their_place_after_a_restart() {
    let config = tempfile::tempdir().unwrap();
    let mut ui = Ui::stored(config.path());
    ui.run(Cmd::NewDrawingHere);
    ui.keys("o");
    ui.drag_along(&[(560., 250.), (600., 300.), (760., 400.)]);
    ui.draw(board::Op::ZoomIn);
    ui.keys("h");
    ui.drag_along(&[(560., 250.), (600., 300.), (760., 400.)]);
    ui.wait(2100);
    let before = ui.session();
    assert!(before.tabs[0].drawing.as_ref().unwrap().zoom > 1.2);
    let mut ui = ui.restart(config.path());
    assert_eq!(ui.session(), before);
}

#[test]
fn sticky_notes_grow_and_connect() {
    let mut ui = Ui::new(false, true);
    ui.run(Cmd::NewDrawingHere);
    let number = |value: &serde_json::Value| value.as_f64().unwrap();
    let size = |all: &[serde_json::Value], text: &str| {
        number(&all.iter().find(|e| e["originalText"] == text).unwrap()["fontSize"])
    };
    ui.keys("n");
    ui.click(640., 300., MouseButton::Left);
    ui.type_text("Buy");
    let short = ui.elements(DRAWING);
    assert_eq!(short.iter().map(|e| e["type"].as_str().unwrap()).collect::<Vec<_>>(), ["rectangle", "text"]);
    assert_eq!(short[1]["text"], "Buy");
    let long = " seeds for the raised beds, and ask about compost for the tomatoes in spring";
    ui.type_text(long);
    let all = ui.elements(DRAWING);
    // The text gets smaller, the paper stays as it is.
    assert!(size(&all, &format!("Buy{long}")) < size(&short, "Buy"));
    assert_eq!((number(&all[0]["width"]), number(&all[0]["height"])), (160., 160.));
    assert!(number(&all[1]["height"]) <= 160.);

    // Tab goes on with the next one.
    ui.keys("tab");
    ui.type_text("Water");
    ui.keys("escape");
    let all = ui.elements(DRAWING);
    assert_eq!(all.len(), 4);
    assert_eq!(number(&all[2]["x"]) - number(&all[0]["x"]), 180.);
    ui.draw(board::Op::Look(Look::Paper(4)));
    assert_eq!(ui.elements(DRAWING)[2]["backgroundColor"], "#a8d5e2");
    assert_eq!(ui.elements(DRAWING)[2]["strokeColor"], "transparent");

    // The plus below adds a connected one, as one step.
    ui.shot("dark-sticky-selected");
    ui.click(820., 409., MouseButton::Left);
    ui.type_text("Weekly");
    ui.keys("escape");
    let all = ui.elements(DRAWING);
    assert_eq!(all.len(), 7);
    let arrow = all.iter().find(|e| e["type"] == "arrow").unwrap();
    assert_eq!(arrow["startBinding"]["elementId"], all[2]["id"]);
    let new = all.iter().find(|e| e["originalText"] == "Weekly").unwrap();
    assert_eq!(arrow["endBinding"]["elementId"], new["containerId"]);
    ui.keys("escape");
    ui.shot("dark-sticky");
    ui.keys("ctrl-z");
    assert_eq!(ui.elements(DRAWING).len(), 4);

    // Pulled out, it is an arrow to whatever is there.
    ui.click(640., 300., MouseButton::Left);
    ui.drag_along(&[(640., 409.), (640., 450.), (640., 500.)]);
    let all = ui.elements(DRAWING);
    assert_eq!(all.len(), 5);
    assert_eq!(all[4]["startBinding"]["elementId"], all[0]["id"]);
    assert!(all[4]["endBinding"].is_null());
    ui.run(Cmd::ToggleTheme);
    ui.keys("escape");
    ui.shot("light-sticky");
}

#[test]
fn drawings_hold_pictures() {
    let mut ui = Ui::new(false, true);
    let dir = ui.dir.path().to_path_buf();
    let file = |ui: &mut Ui, name: &str| -> serde_json::Value {
        ui.wait(600);
        serde_json::from_str(&ui.read(name)).unwrap()
    };
    let near = |value: &serde_json::Value, to: f64| (value.as_f64().unwrap() - to).abs() < 0.5;
    // Something with a clear top left, so that turning shows.
    let mut chart = picture(320, 200, [250, 244, 230, 255]);
    for (x, y, pixel) in chart.enumerate_pixels_mut() {
        if x < 60 && y < 60 {
            *pixel = image::Rgba([40, 90, 200, 255]);
        } else if y > 190 - x / 2 {
            *pixel = image::Rgba([200, 80, 50, 255]);
        }
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    chart.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    let bytes = bytes.into_inner();
    let copied = ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, bytes.clone()));

    ui.run(Cmd::NewDrawingHere);
    ui.copy_item(copied.clone());
    ui.keys("ctrl-v");
    let all = file(&mut ui, DRAWING);
    let first = all["elements"][0].clone();
    assert_eq!((first["type"].as_str(), first["status"].as_str()), (Some("image"), Some("saved")));
    assert!(near(&first["width"], 320.) && near(&first["height"], 200.));
    // The picture is in the file just as it was copied.
    let stored = &all["files"][first["fileId"].as_str().unwrap()];
    assert_eq!(stored["mimeType"], "image/png");
    use base64::prelude::{BASE64_STANDARD, Engine};
    let data = stored["dataURL"].as_str().unwrap().strip_prefix("data:image/png;base64,").unwrap();
    assert_eq!(BASE64_STANDARD.decode(data).unwrap(), bytes);
    ui.shot("dark-picture");

    // Undone, it is gone from the file too; redone, it is back.
    ui.keys("ctrl-z");
    let none = file(&mut ui, DRAWING);
    assert!(none["elements"].as_array().unwrap().is_empty() && none["files"].as_object().unwrap().is_empty());
    ui.keys("ctrl-shift-z");
    assert_eq!(file(&mut ui, DRAWING)["files"].as_object().unwrap().len(), 1);

    // Copies share it, also while text is being typed.
    ui.keys("ctrl-a ctrl-d ctrl-z t");
    ui.click(500., 700., MouseButton::Left);
    ui.type_text("Chart");
    ui.copy_item(copied);
    ui.keys("ctrl-v");
    let all = file(&mut ui, DRAWING);
    let kinds: Vec<_> = all["elements"].as_array().unwrap().iter().map(|e| e["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["image", "text", "image"]);
    assert_eq!(all["files"].as_object().unwrap().len(), 1);
    ui.draw(board::Op::Look(Look::Opacity(2)));
    ui.shot("dark-picture-faded");
    ui.keys("ctrl-a ctrl-c");

    // Into another drawing they take the picture along.
    ui.run(Cmd::NewDrawingHere);
    ui.keys("ctrl-v");
    let other = file(&mut ui, "Drawing 1.excalidraw");
    assert_eq!(other["elements"].as_array().unwrap().len(), 3);
    assert_eq!(other["files"], all["files"]);

    // Large ones are made smaller, and picture files can be pasted as well.
    let outside = tempfile::tempdir().unwrap();
    let path = outside.path().join("photo.jpg");
    image::DynamicImage::from(picture(4000, 1000, [90, 170, 120, 255])).to_rgb8().save(&path).unwrap();
    ui.copy_item(ClipboardItem::new_string(format!("file://{}", path.to_string_lossy())));
    ui.keys("ctrl-a delete ctrl-v");
    let other = file(&mut ui, "Drawing 1.excalidraw");
    let photo = &other["elements"][0];
    assert!((photo["width"].as_f64().unwrap() / photo["height"].as_f64().unwrap() - 4.).abs() < 0.01);
    let files: Vec<_> = other["files"].as_object().unwrap().values().collect();
    assert_eq!((files.len(), files[0]["mimeType"].as_str()), (1, Some("image/jpeg")));
    let data = files[0]["dataURL"].as_str().unwrap().split_once(',').unwrap().1;
    let small = image::load_from_memory(&BASE64_STANDARD.decode(data).unwrap()).unwrap();
    assert_eq!((small.width(), small.height()), (2000, 500));

    // Turned, mirrored and cut ones, as Excalidraw makes them, read from a file and in a note.
    let mut made = all.clone();
    let id = first["fileId"].clone();
    let one = |x: f64, w: f64, more: serde_json::Value| {
        let mut e = serde_json::json!({ "id": format!("e{x}"), "type": "image", "x": x, "y": 0, "width": w, "height": 200, "fileId": id });
        e.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        e
    };
    made["elements"] = serde_json::json!([
        one(0., 320., serde_json::json!({ "angle": 0.5 })),
        one(400., 320., serde_json::json!({ "scale": [-1, 1] })),
        one(780., 160., serde_json::json!({ "crop": { "x": 0, "y": 0, "width": 160, "height": 200, "naturalWidth": 320, "naturalHeight": 200 } })),
        one(1000., 100., serde_json::json!({ "fileId": "missing" })),
    ]);
    fs::write(dir.join("Made.excalidraw"), made.to_string()).unwrap();
    fs::write(dir.join("Shown.md"), "Pictures:\n\n![[Made.excalidraw]]\n").unwrap();
    ui.wait(2100);
    ui.run(Cmd::OpenNote("Made.excalidraw".into()));
    ui.wait(100);
    ui.shot("dark-pictures-turned");
    ui.run(Cmd::OpenNote("Shown.md".into()));
    ui.wait(100);
    ui.shot("dark-pictures-note");
}

impl Ui {
    fn vim() -> Ui {
        // Without the clipboard, which tests running side by side may share.
        Ui::sized(Settings { vim: true, vim_clipboard: false, ..Default::default() }, true, 1280.)
    }

    /// Presses keys as Vim writes them: `dw`, `<c-r>`, `<esc>`.
    fn press(&mut self, keys: &str) {
        let mut rest = keys;
        while let Some(c) = rest.chars().next() {
            let named = rest.strip_prefix('<').and_then(|r| r.split_once('>')).filter(|(name, _)| name.len() > 1);
            let Some((name, after)) = named else {
                self.type_text(&c.to_string());
                rest = &rest[c.len_utf8()..];
                continue;
            };
            let name = match name {
                "esc" => "escape".to_string(),
                "cr" => "enter".to_string(),
                name => name.replace("c-", "ctrl-"),
            };
            self.keys(Box::leak(name.into_boxed_str()));
            rest = after;
        }
    }

    /// Tries keys on a text. The dot in `after` is where the cursor ends up. Returns what is wrong.
    fn vim_case(&mut self, n: usize, before: &str, keys: &str, after: &str) -> Option<String> {
        let name = format!("Case {n}");
        fs::write(self.dir.path().join(format!("{name}.md")), before).unwrap();
        self.wait(2100);
        self.run(Cmd::OpenNote(format!("{name}.md").into()));
        self.press("<esc>gg0");
        self.press(keys);
        self.press("<esc>i•<esc>");
        self.wait(600);
        let now = self.read(&format!("{name}.md"));
        (now != after).then(|| format!("{keys} in {before:?}\n  gave {now:?}\n  not  {after:?}"))
    }

    fn vim_cases(cases: &[(&str, &str, &str)]) {
        let mut ui = Ui::vim();
        let cases = cases.iter().enumerate();
        let wrong: Vec<_> = cases.filter_map(|(n, (before, keys, after))| ui.vim_case(n, before, keys, after)).collect();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    fn found(&mut self) -> (usize, usize) {
        self.cx.update(|cx| self.workspace.read(cx).found(cx))
    }

    fn tagged(&mut self) -> Vec<String> {
        self.cx.update(|cx| self.workspace.read(cx).tagged().iter().map(|path| path.to_string_lossy().into_owned()).collect())
    }

    fn results(&mut self) -> Vec<String> {
        self.cx.update(|cx| self.workspace.read(cx).results().iter().map(|hit| hit.path.to_string_lossy().into_owned()).collect())
    }

    fn tag_hits(&mut self) -> Vec<String> {
        self.cx.update(|cx| self.workspace.read(cx).tag_hits().iter().map(|hit| hit.path.to_string_lossy().into_owned()).collect())
    }

    fn setting<T>(&mut self, get: impl Fn(&Settings) -> T) -> T {
        self.cx.update(|cx| get(self.workspace.read(cx).settings()))
    }
}

#[test]
fn vim_moves() {
    Ui::vim_cases(&[
        ("one two\nthree", "w", "one •two\nthree"),
        ("one two\nthree", "2w", "one two\n•three"),
        ("one two\nthree", "e", "on•e two\nthree"),
        ("one two\nthree", "$", "one tw•o\nthree"),
        ("one two\nthree", "$ll", "one tw•o\nthree"),
        ("one two\nthree", "$j", "one two\nthre•e"),
        ("one two\nthree", "Gb", "one •two\nthree"),
        ("one two\nthree", "jjj", "one two\n•three"),
        ("one two\nthree", "2G", "one two\n•three"),
        ("one two\nthree", "ft", "one •two\nthree"),
        ("one two\nthree", "tw", "one •two\nthree"),
        ("a,b,c,d", "f,;", "a,b•,c,d"),
        ("a,b,c,d", "2t,;", "a,b,•c,d"),
        ("a,b,c,d", "$F,,", "a,b,c•,d"),
        ("a\nb\n\nc\nd", "}", "a\nb\n•\nc\nd"),
        ("a\nb\n\nc\nd", "G{", "a\nb\n•\nc\nd"),
        ("f(a[1], b)", "%", "f(a[1], b•)"),
        ("- [ ] task", "$^", "- [ ] •task"),
        ("x foo\nfoo bar\nfoo", "/foo<cr>n", "x foo\n•foo bar\nfoo"),
        ("x foo\nfoo bar\nfoo", "/foo<cr>nnn", "x •foo\nfoo bar\nfoo"),
        ("x foo\nfoo bar\nfoo", "?bar<cr>", "x foo\nfoo •bar\nfoo"),
        ("foo food\nfoo", "*", "foo food\n•foo"),
        ("one\ntwo\nthree", ":3<cr>", "one\ntwo\n•three"),
    ]);
}

#[test]
fn vim_changes() {
    Ui::vim_cases(&[
        ("one two three", "dw", "•two three"),
        ("one two three", "d2w", "•three"),
        ("one two\nthree", "wdw", "one• \nthree"),
        ("one two three", "wcwX<esc>", "one •X three"),
        ("one two three", "wdiw", "one • three"),
        ("one two three", "wdaw", "one •three"),
        ("one two three", "wD", "one• "),
        ("one\ntwo\nthree", "jdd", "one\n•three"),
        ("one\ntwo\nthree", "Gdd", "one\n•two"),
        ("one\ntwo\nthree", "dj", "•three"),
        ("one\ntwo\nthree", "dG", "•"),
        ("one\ntwo\nthree", "ddp", "two\n•one\nthree"),
        ("one\ntwo", "yyP", "•one\none\ntwo"),
        ("one\ntwo", "yy2p", "one\n•one\none\ntwo"),
        ("one two", "ywP", "one• one two"),
        ("abc", "xp", "b•ac"),
        ("abc", "2x", "•c"),
        ("abc", "rx", "•xbc"),
        ("abc", "3~", "AB•C"),
        ("one two", "gUiw", "•ONE two"),
        ("ONE", "guu", "•one"),
        ("one\n  two", "J", "one• two"),
        ("a\nb", ">>", "    •a\nb"),
        ("x (a b) y", "fadi(", "x (•) y"),
        ("x `a b` y", "ci`c<esc>", "x `•c` y"),
        ("one\n\ntwo\nmore\n\nend", "Gkkdap", "one\n\n•end"),
        ("one two three", "wviwd", "one • three"),
        ("one two three", "veU", "•ONE two three"),
        ("one\ntwo\nthree", "Vjd", "•three"),
        ("one\ntwo", "vjy$p", "one•one\nt\ntwo"),
        ("one two", "viwywviwp", "one on•e"),
        ("one two", "\"ayw\"_dw\"ap", "tone• wo"),
        // Writing, with a number and again.
        ("x", "3iab<esc>", "ababa•bx"),
        ("a\nb", "Afoo<esc>j.", "afoo\nbfo•o"),
        ("a b c d", "dw..", "•d"),
        ("one one", "cwtwo<esc>w.", "two tw•o"),
        ("- one", "otwo<esc>", "- one\n- tw•o"),
        ("1. one", "Ozero<esc>", "1. zer•o\n1. one"),
        ("a", "Ob<esc>jox<esc>k.", "b\na\n•x\nx"),
        // A whole command is undone at once.
        ("one two", "cwa b c<esc>u", "•one two"),
        ("one two", "dwu<c-r>", "•two"),
        ("one two three", "dwdwuu", "•one two three"),
        ("a b", "ihello <c-w>x<esc>", "•xa b"),
        // What makes no sense does nothing.
        ("abc", "dfz", "•abc"),
        ("abc", "zqQ", "•abc"),
        ("", "xddjkwbJ~", "•"),
    ]);
}

#[test]
fn vim_keeps_tables_whole() {
    let table = "top\n\n| a b | c |\n| --- | --- |\n| d | e |\n| f | g |\n\nend";
    Ui::vim_cases(&[
        (table, "/d<cr>w", &table.replace("| e |", "| •e |")),
        (table, "/d<cr>l", &table.replace("| e |", "| •e |")),
        (table, "/d<cr>dw", &table.replace("| d |", "|• |").replace("|• |", "| • |")),
        (table, "/d<cr>dd", &table.replace("| d | e |\n", "").replace("| f |", "| •f |")),
        (table, "/d<cr>yyp", &table.replace("| d | e |\n", "| d | e |\n| •d | e |\n")),
        (table, "/d<cr>Dix|y<esc>", &table.replace("| d |", "| x\\|•y |")),
        (table, "/top<cr>yy/d<cr>p", &table.replace("| g |\n", "| g |\n•top\n")),
    ]);
    // Whatever is pressed, pipes stay in their rows.
    let keys: Vec<&str> = "h j k l w b e 0 $ gg G } { x X D C dd cc yy p P o O J ~ u <c-r> . v V d y c <esc> <esc> i a A I dw db diw cw r. f* ; <c-d> <c-u> >> << gUU * n ci* dap 2dd 3p U < q"
        .split(' ')
        .collect();
    for seed in 1..=4u64 {
        let mut ui = Ui::vim();
        fs::write(ui.dir.path().join("T.md"), "ab\n\n| é | b c |\n|---|:-:|\n| $x$ | **d** |\n| | f\n\n- li\n\nz | w\n-|-\n1 | 2\nend").unwrap();
        ui.wait(2100);
        ui.run(note("T.md"));
        let mut state = seed.wrapping_mul(0x9E3779B97F4A7C15);
        let mut log = String::new();
        for step in 0..150 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let key = keys[(state % keys.len() as u64) as usize];
            log += key;
            log.push(' ');
            ui.press(key);
            if step % 6 == 5 {
                let now = edited(&mut ui);
                for (line, ctx) in now.split('\n').zip(&markdown::contexts(&now)) {
                    match ctx.block {
                        markdown::Block::Table { columns } => {
                            assert!(markdown::slots(line).len() <= columns, "seed {seed} {log}\n{now}")
                        }
                        _ => assert!(markdown::slots(line).len() < 2, "seed {seed} {log}\n{now}"),
                    }
                }
            }
        }
    }
}

#[test]
fn vim_gets_around_the_window() {
    let mut ui = Ui::vim();
    ui.run(note("Welcome.md"));
    ui.shot("dark-vim-normal");
    // Typing does nothing but move, and shortcuts work.
    let before = ui.read("Welcome.md");
    ui.press("jjjwwl<space>q");
    ui.wait(600);
    assert_eq!(ui.read("Welcome.md"), before);
    ui.press("Vjj2");
    ui.shot("dark-vim-visual");
    ui.press("<esc><esc>/the");
    ui.shot("dark-vim-search");
    ui.press("<cr>i");
    ui.shot("light-vim-insert");
    ui.press("<esc><esc>");

    // The file list: over the folders to a note, and back.
    ui.press("<space>e");
    ui.shot("dark-vim-files");
    ui.press("gg");
    ui.press("l");
    assert_eq!(ui.open_now(), "Welcome.md");
    ui.press("jl");
    assert_eq!(ui.open_now(), "Ideas/Garden plan.md");
    ui.press("<c-w>h");
    ui.press("ggahello<cr>text<esc>");
    ui.wait(600);
    assert_eq!(ui.read("Ideas/hello.md"), "text");
    ui.press("<c-w>hrbye<cr>");
    assert!(ui.dir.path().join("Ideas/bye.md").exists() || ui.dir.path().join("Ideas/hellobye.md").exists());
    ui.press("<space>edd");
    assert!(ui.dir.path().join(".trash").exists());
    ui.press("<esc>");

    // Sides, tabs, going back.
    ui.press(":e Welcome<cr>");
    assert_eq!(ui.open_now(), "Welcome.md");
    ui.press("<c-w>v");
    assert!(ui.session().tabs.iter().any(|tab| tab.right));
    ui.press(":e Formatting<cr>");
    ui.press("<c-w>h");
    assert_eq!(ui.open_now(), "Welcome.md");
    ui.press("<c-w>l");
    assert_eq!(ui.open_now(), "Reference/Formatting.md");
    ui.press("<c-w>l");
    ui.shot("dark-vim-links");
    ui.press("<cr>");
    assert_ne!(ui.open_now(), "Reference/Formatting.md");
    ui.press("<c-o>");
    assert_eq!(ui.open_now(), "Reference/Formatting.md");
    ui.press(":q<cr>");
    assert_eq!(ui.session().tabs.iter().filter(|tab| tab.right).count(), 0);
    // The link under the cursor.
    ui.press("gg/[[<cr>");
    ui.press("gd");
    assert_ne!(ui.open_now(), "Welcome.md");
    // Outline, picker, search.
    ui.press(":e Formatting<cr><space>ljjj<cr>");
    ui.press("<space>f<c-j><c-k>welc<cr>");
    assert_eq!(ui.open_now(), "Welcome.md");
    ui.press("<space>/garden<down>jk<cr>");
    assert_eq!(ui.open_now(), "Ideas/Garden plan.md");
    // Reading: scrolls, and i goes on writing.
    ui.press(":e Formatting<cr><space>r<c-d>jjG");
    ui.shot("dark-vim-reading");
    ui.press("ix<esc>");
    ui.press("<space>q:nonsense<cr>");
    ui.shot("dark-vim-toast");
}

#[test]
fn vim_works_in_drawings_and_pdfs() {
    let mut ui = Ui::vim();
    let pages: Vec<_> = (1..=9).map(|n| format!("This is page {n}")).collect();
    fs::write(ui.dir.path().join("Paper.pdf"), pdf(&pages)).unwrap();
    ui.wait(2100);
    ui.run(Cmd::NewDrawing("".into()));
    assert_eq!(ui.open_now(), "Drawing.excalidraw");
    ui.press("r");
    ui.press(":e Welcome<cr>");
    assert_eq!(ui.open_now(), "Welcome.md");
    ui.press("<c-o><c-w>h");
    ui.press("<esc>");
    ui.press("<c-w>c");
    if Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/pdfium").exists() {
        ui.run(note("Paper.pdf"));
        ui.drawn();
        ui.press("5G");
        ui.drawn();
        assert_eq!(ui.page().0, 5);
        ui.press("gg");
        ui.drawn();
        assert_eq!(ui.page().0, 1);
        ui.press("jj<c-d>");
        ui.press("<space>fwelcome<cr>");
        assert_eq!(ui.open_now(), "Welcome.md");
    }
}

#[test]
fn insert_mode_ends_with_two_letters() {
    let settings = Settings { vim: true, vim_clipboard: false, vim_escape: "jk".into(), ..Default::default() };
    let mut ui = Ui::sized(settings, true, 1280.);
    ui.run(Cmd::CreateNamed("T".into()));
    // New notes are for writing.
    ui.type_text("ajar jkx");
    assert_eq!(edited(&mut ui), "ajar");
}

#[test]
fn keys_are_chosen_in_the_settings() {
    let config = tempfile::tempdir().unwrap();
    let mut ui = Ui::stored(config.path());
    let row = |id: &str| rubsidian::keys::shortcuts().find(|row| row.id() == id).unwrap();
    let vim = |id: &str| rubsidian::keys::vim_rows().find(|row| row.id() == id).unwrap();
    ui.run(note("Welcome.md"));
    ui.run(Cmd::Settings);
    ui.keys("shift-tab shift-tab");
    ui.shot("dark-settings-shortcuts");
    // Bold gets the key of the palette, which then has none.
    ui.run(Cmd::Record(row("bold")));
    ui.shot("dark-settings-recording");
    ui.keys("ctrl-c b");
    ui.keys("ctrl-p");
    // Only after a yes: other keys do nothing, and Escape leaves all as it was.
    ui.shot("dark-settings-taken");
    ui.keys("ctrl-p x space");
    assert!(ui.setting(|s| s.keys.is_empty()));
    ui.keys("escape");
    assert!(ui.setting(|s| s.keys.is_empty()));
    ui.run(Cmd::Record(row("bold")));
    ui.keys("ctrl-p");
    ui.run(Cmd::KeepKeys);
    assert!(ui.setting(|s| s.keys.is_empty()));
    // A key nobody has, or its own, needs no question.
    ui.run(Cmd::Record(row("bold")));
    ui.keys("ctrl-b");
    assert!(ui.setting(|s| s.keys.is_empty()));
    ui.run(Cmd::Record(row("bold")));
    ui.keys("ctrl-alt-b");
    assert_eq!(ui.setting(|s| s.keys["bold"].clone()), ["ctrl-alt-b"]);
    // Low in the list, the question comes into view.
    ui.run(Cmd::Record(row("task")));
    ui.keys("ctrl-n");
    ui.shot("dark-settings-taken-low");
    ui.keys("escape");
    ui.run(Cmd::Record(row("bold")));
    ui.keys("ctrl-p enter");
    // Going back to the usual key asks too, as Bold has it now.
    ui.run(Cmd::ResetKeys(row("commands")));
    assert_eq!(ui.setting(|s| s.keys["commands"].clone()), [""; 0]);
    ui.keys("escape");
    assert_eq!(ui.setting(|s| s.keys["bold"].clone()), ["ctrl-p"]);
    assert_eq!(ui.setting(|s| s.keys["commands"].clone()), [""; 0]);
    ui.run(Cmd::Record(row("open-note")));
    ui.keys("backspace");
    ui.keys("escape");
    ui.run(Cmd::CreateNamed("T".into()));
    ui.type_text("x");
    ui.keys("ctrl-a ctrl-p ctrl-b ctrl-o");
    assert_eq!(edited(&mut ui), "**x**");

    // Vim keys, several in a row. Without them, letters are letters.
    ui.run(Cmd::ToggleVim);
    ui.run(Cmd::Settings);
    ui.keys("shift-tab");
    ui.shot("dark-settings-vim");
    ui.keys("/");
    ui.type_text("palette");
    ui.shot("dark-settings-vim-none");
    ui.keys("ctrl-a");
    ui.type_text("command");
    ui.shot("dark-settings-vim-found");
    ui.keys("enter j");
    ui.run(Cmd::Record(vim("commands")));
    ui.keys("space space");
    ui.wait(1000);
    assert_eq!(ui.setting(|s| s.vim_keys["commands"].clone()), ["space space"]);
    ui.keys("/ ctrl-a backspace escape");
    ui.run(Cmd::Settings);
    ui.keys("shift-tab");
    ui.run(Cmd::Record(vim("down")));
    ui.keys("n");
    ui.wait(1000);
    assert!(ui.setting(|s| !s.vim_keys.contains_key("found-next") && !s.vim_keys.contains_key("down")));
    ui.shot("light-settings-vim-taken");
    ui.keys("enter");
    assert_eq!(ui.setting(|s| s.vim_keys["found-next"].clone()), [""; 0]);
    ui.keys("escape");
    let dir = ui.dir.path().to_path_buf();
    fs::write(dir.join("T.md"), "a\nb").unwrap();
    ui.wait(2100);

    // All of it is there the next time.
    let mut ui = ui.restart(config.path());
    ui.run(note("T.md"));
    ui.press("ggnx");
    assert_eq!(edited(&mut ui), "a\n");
    ui.press("<space><space>");
    ui.type_text("daily");
    ui.shot("dark-palette-vim");
    ui.keys("escape");
    ui.run(Cmd::Settings);
    ui.run(Cmd::ResetKeys(vim("down")));
    ui.keys("shift-tab shift-tab");
    ui.run(Cmd::ResetAllKeys);
    assert!(ui.setting(|s| s.keys.is_empty() && !s.vim_keys.contains_key("down")));
    // The settings with the keyboard alone.
    ui.keys("tab tab");
    let light = ui.setting(|s| s.light);
    ui.keys("j enter");
    assert_ne!(ui.setting(|s| s.light), light);
    ui.shot("light-settings-chosen");
}

/// The file list works with the arrows also without Vim keys.
#[test]
fn arrows_move_in_the_file_list() {
    let mut ui = Ui::new(false, true);
    ui.run(note("Welcome.md"));
    ui.keys("ctrl-shift-e up up right down enter");
    assert_ne!(ui.open_now(), "Welcome.md");
    ui.type_text("X");
    let now = ui.open_now();
    ui.wait(600);
    assert!(ui.read(&now).contains('X'));
    // A key from a damaged settings file is left out.
    let keys = [("bold".to_string(), vec!["ctrl-".to_string(), "what-ever-x".to_string()])].into();
    Ui::sized(Settings { keys, ..Default::default() }, true, 1280.).keys("ctrl-n");
}

#[test]
fn markdown_is_inserted_by_command() {
    use Insert::*;
    let table = "| a | b |\n| --- | --- |\n| c | d |";
    // Text, keys to get to a place, what is inserted, and what is there after typing a dot.
    let cases: &[(&str, &str, Insert, &str)] = &[
        ("", "", Heading(1), "# •"),
        ("text", "end", Heading(2), "## text•"),
        ("## text", "end", Heading(2), "text•"),
        ("### a\nb", "", Heading(1), "# •a\nb"),
        ("a\n\nb", "ctrl-a", Numbers, "•"),
        ("- a", "end", Tasks, "- [ ] a•"),
        ("a\nb", "down", Bullets, "a\n- •b"),
        ("a", "end", Quote, "> a•"),
        ("> [!tip] a", "end", Heading(1), "> [!tip] a•"),
        ("", "", CodeBlock, "```\n•\n```\n"),
        ("a\nb", "end", CodeBlock, "a\n\n```\n•\n```\n\nb"),
        ("a\n\nb", "down", CodeBlock, "a\n\n```\n•\n```\n\nb"),
        ("a\n```\nb", "shift-end", CodeBlock, "```\na•\n```\n\n```\nb"),
        ("a", "end", MathBlock, "a\n\n$$\n•\n$$\n"),
        ("> a\n> b\nc", "", CodeBlock, "> a\n> b\n\n```\n•\n```\n\nc"),
        ("a", "end", Callout("tip"), "a\n\n> [!tip]\n> •\n"),
        ("a\nb", "ctrl-a", Callout("note"), "> [!note]\n> a\n> b•\n"),
        ("a", "end", Divider, "a\n\n---\n•"),
        ("a\n\nb", "", Divider, "a\n\n---\n•\nb"),
        ("", "", Divider, "***\n•"),
        ("a", "end", Properties, "---\ntags: •\n---\na"),
        ("---\nx: 1\n---\na", "ctrl-end", Properties, "---\nx: 1•\n---\na"),
        ("a", "end", Link, "a[[•]]"),
        ("a", "end", WebLink, "a[•]()"),
        ("a", "ctrl-a", WebLink, "[a](•)"),
        ("https://a.b", "ctrl-a", WebLink, "[•](https://a.b)"),
        ("a", "end", Picture, "a![[•]]"),
        ("a", "end", Tag, "a #•"),
        ("a", "ctrl-a", Wrap("=="), "==•=="),
        ("a", "end", Wrap("$"), "a$•$"),
        // Tables stay whole, and code is left alone.
        (table, "", Heading(1), "| •a | b |\n| --- | --- |\n| c | d |"),
        (table, "", Link, "| [[•]]a | b |\n| --- | --- |\n| c | d |"),
        ("```\na\n```", "down end", CodeBlock, "```\na•\n```"),
        ("```\na\n```", "down end", Link, "```\na•\n```"),
    ];
    let mut ui = Ui::new(false, true);
    for (n, (before, ..)) in cases.iter().enumerate() {
        fs::write(ui.dir.path().join(format!("I{n}.md")), before).unwrap();
    }
    ui.wait(2100);
    let mut wrong = vec![];
    for (n, (before, keys, what, after)) in cases.iter().enumerate() {
        let name = format!("I{n}.md");
        ui.run(note(&name));
        ui.keys("ctrl-home");
        ui.keys(keys);
        ui.run(Cmd::Editor(Op::Insert(*what)));
        ui.type_text("•");
        ui.wait(600);
        let now = ui.read(&name);
        if now != *after {
            wrong.push(format!("{what:?} in {before:?}\n  gave {now:?}\n  not  {after:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // One step to undo, and several lines at once.
    let mut ui = open_text("a\n\n- [x] b\n# c");
    ui.keys("ctrl-a");
    ui.run(Cmd::Editor(Op::Insert(Numbers)));
    assert_eq!(edited(&mut ui), "1. a\n\n2. b\n3. c");
    ui.run(Cmd::Editor(Op::Insert(Numbers)));
    assert_eq!(edited(&mut ui), "a\n\nb\nc");
    ui.keys("ctrl-z ctrl-z");
    assert_eq!(edited(&mut ui), "a\n\n- [x] b\n# c");
}

#[test]
fn inserts_are_in_the_palette() {
    let mut ui = open_text("");
    image::RgbImage::new(40, 20).save(ui.dir.path().join("Roof.png")).unwrap();
    ui.wait(2100);
    ui.keys("ctrl-p");
    ui.type_text("insert");
    ui.shot("dark-palette-insert");
    ui.keys("escape");
    for (query, text) in [("header 2", "Two"), ("code block", "let x = 1;"), ("callout: warn", "Careful"), ("equation", "x^2"), ("todo", "Buy seeds")] {
        ui.keys("ctrl-p");
        ui.type_text(query);
        ui.keys("enter");
        ui.type_text(text);
        ui.keys("ctrl-end");
        if query == "header 2" {
            ui.keys("enter enter");
        }
    }
    ui.keys("enter enter");
    ui.keys("ctrl-p");
    ui.type_text("picture");
    ui.keys("enter");
    ui.type_text("ro");
    ui.shot("dark-insert-picture");
    ui.keys("enter");
    ui.shot("dark-inserted");
    let text = edited(&mut ui);
    assert!(text.starts_with("## Two\n\n```\nlet x = 1;\n```\n"), "{text}");
    assert!(text.contains("> [!warning]\n> Careful\n") && text.contains("- [ ] Buy seeds\n") && text.ends_with("![[Roof.png]]"), "{text}");
    // Not where it makes no sense.
    ui.run(Cmd::ToggleReading);
    ui.run(Cmd::Editor(Op::Insert(Insert::CodeBlock)));
    assert_eq!(edited(&mut ui), text);

    // With Vim keys, what is written next goes inside.
    let mut ui = Ui::vim();
    fs::write(ui.dir.path().join("T.md"), "ab").unwrap();
    ui.wait(2100);
    ui.run(note("T.md"));
    ui.press("$<space>pwikilink<cr>c<esc><space>pheader 1<cr>jx");
    assert_eq!(edited(&mut ui), "# ab[[]]");
}

#[test]
fn each_vault_says_where_new_notes_go() {
    let config = tempfile::tempdir().unwrap();
    let mut ui = Ui::stored(config.path());
    let first = fs::canonicalize(ui.dir.path()).unwrap();
    let other = tempfile::tempdir().unwrap();
    let second = fs::canonicalize(other.path()).unwrap();
    fs::create_dir(second.join(".obsidian")).unwrap();
    fs::write(second.join(".obsidian/app.json"), r#"{"newFileLocation":"folder","newFileFolderPath":"Inbox"}"#).unwrap();
    let place = option("Save new notes in");

    // Nothing chosen: beside the open note, and at the top when it is given a name.
    ui.run(note("Ideas/Garden plan.md"));
    ui.run(Cmd::NewNote);
    assert_eq!(ui.open_now(), "Ideas/Untitled.md");
    ui.run(Cmd::CreateNamed("Zero".into()));
    assert_eq!(ui.open_now(), "Zero.md");

    ui.run(Cmd::Settings);
    ui.keys("tab");
    ui.run(Cmd::Set(place, 3));
    ui.shot("dark-settings-new-notes");
    // Below the choice, see the screenshot.
    ui.click(900., 399., MouseButton::Left);
    ui.type_text("Notes/New");
    ui.shot("dark-settings-new-notes-folder");
    assert_eq!(ui.setting(|s| s.here.note_folder.clone()), "Notes/New");
    ui.keys("escape");
    ui.run(Cmd::NewNote);
    assert_eq!(ui.open_now(), "Notes/New/Untitled.md");
    ui.run(Cmd::CreateNamed("One".into()));
    assert_eq!(ui.open_now(), "Notes/New/One.md");
    // Those that say where they go themselves, and daily ones, are left alone.
    ui.run(Cmd::CreateNamed("Ideas/Two".into()));
    assert_eq!(ui.open_now(), "Ideas/Two.md");
    ui.run(Cmd::NewNoteIn("Reference".into()));
    assert_eq!(ui.open_now(), "Reference/Untitled.md");
    ui.run(Cmd::DailyNote);
    assert!(!ui.open_now().contains('/'));
    // A link to a note that is not there yet.
    ui.run(Cmd::ToggleVim);
    ui.run(note("Welcome.md"));
    ui.press("<esc>/Something<cr>gd");
    assert_eq!(ui.open_now(), "Notes/New/Something new.md");

    // Another vault has its own, by default from Obsidian.
    ui.run(Cmd::GoToVault(second.clone()));
    assert_eq!(ui.setting(|s| s.here.note_folder.clone()), "");
    ui.run(Cmd::NewNote);
    assert_eq!(ui.open_now(), "Inbox/Untitled.md");
    ui.run(Cmd::Set(place, 1));
    ui.run(Cmd::NewNote);
    assert_eq!(ui.open_now(), "Untitled.md");
    ui.run(Cmd::CreateNamed("Deep/Er".into()));
    ui.run(Cmd::Set(place, 2));
    ui.run(Cmd::CreateNamed("Beside".into()));
    assert_eq!(ui.open_now(), "Deep/Beside.md");

    // Both are kept, also when vaults do not open where one left off.
    ui.run(Cmd::Set(option("Go on where you left off"), 0));
    ui.run(Cmd::GoToVault(first));
    assert_eq!(ui.setting(|s| s.here.note_folder.clone()), "Notes/New");
    let mut ui = ui.restart(config.path());
    ui.run(Cmd::NewNote);
    assert_eq!(ui.open_now(), "Notes/New/Untitled 1.md");
    ui.run(Cmd::GoToVault(second));
    assert_eq!(ui.setting(|s| s.here.note_place), rubsidian::settings::NotePlace::BesideNote);
}

#[test]
fn find_and_replace_in_a_note() {
    let text = "One fish, two FISH.\n\n| fish | b |\n| --- | --- |\n| a fish | fish |\n\nred fish\n";
    let mut ui = open_text(text);
    ui.keys("ctrl-f");
    ui.type_text("fish");
    assert_eq!(ui.found(), (1, 6));
    ui.keys("enter enter");
    assert_eq!(ui.found(), (3, 6));
    ui.keys("shift-enter shift-enter shift-enter");
    assert_eq!(ui.found(), (6, 6));
    ui.shot("dark-find");
    // Escape selects what was found, so typing goes on there.
    ui.keys("escape");
    ui.type_text("herring");
    assert_eq!(edited(&mut ui), text.replace("red fish", "red herring"));
    assert_eq!(ui.found(), (0, 0));

    // One by one, and with a pipe, which must not end the cell.
    ui.keys("ctrl-home ctrl-h");
    ui.keys("ctrl-a");
    ui.type_text("fish");
    ui.keys("enter tab");
    ui.type_text("a|b");
    ui.shot("dark-replace");
    ui.keys("enter enter");
    let one = "One fish, two a|b.\n\n| a\\|b | b |\n| --- | --- |\n| a fish | fish |\n\nred herring\n";
    assert_eq!(edited(&mut ui), one);
    // All at once is one step to undo.
    ui.keys("ctrl-enter");
    let all = "One a|b, two a|b.\n\n| a\\|b | b |\n| --- | --- |\n| a a\\|b | a\\|b |\n\nred herring\n";
    assert_eq!(edited(&mut ui), all);
    ui.keys("escape ctrl-z");
    assert_eq!(edited(&mut ui), one);
    // Capitals count once there are some.
    ui.keys("ctrl-f");
    ui.type_text("One");
    assert_eq!(ui.found(), (1, 1));
    ui.keys("ctrl-a");
    ui.type_text("ONE");
    assert_eq!(ui.found(), (0, 0));
    ui.shot("dark-find-nothing");
    ui.keys("escape");
    // Closing it from the note leaves the caret where it is.
    ui.keys("ctrl-home ctrl-f");
    ui.type_text("herring");
    ui.click(800., 700., MouseButton::Left);
    ui.type_text("!");
    assert_eq!(ui.found(), (1, 1));
    ui.keys("escape");
    assert_eq!(ui.found(), (0, 0));
    ui.type_text("?");
    assert_eq!(edited(&mut ui), format!("{one}!?"));
}

#[test]
fn replacing_keeps_tables_whole() {
    let mut ui = open_text("a - b\n\n| x-y | b |\n| --- | --- |\n| 1 | - |\n");
    ui.keys("ctrl-h");
    ui.type_text("-");
    ui.keys("tab ctrl-enter");
    // The line under the header is left alone.
    assert_eq!(edited(&mut ui), "a  b\n\n| xy | b |\n| --- | --- |\n| 1 |  |\n");
    ui.keys("ctrl-a");
    ui.type_text("|");
    ui.keys("ctrl-enter");
    assert_eq!(edited(&mut ui), "a  b\n\n| xy | b |\n| --- | --- |\n| 1 |  |\n");
}

#[test]
fn finding_goes_along_with_tabs_and_views() {
    let mut ui = open_text("fish\n\nmore fish\n");
    fs::write(ui.dir.path().join("U.md"), "a fish\n").unwrap();
    ui.wait(2100);
    ui.keys("ctrl-f");
    ui.type_text("fish");
    assert_eq!(ui.found(), (1, 2));
    ui.run(Cmd::OpenBeside("U.md".into()));
    assert_eq!(ui.found(), (1, 1));
    ui.shot("dark-find-split");
    ui.run(Cmd::OtherSide);
    assert_eq!(ui.found(), (1, 2));
    // Both sides of one note change together.
    ui.run(Cmd::OpenBeside("T.md".into()));
    ui.keys("ctrl-h tab");
    ui.type_text("cat");
    ui.shot("dark-replace-split");
    ui.keys("ctrl-enter");
    assert_eq!(edited(&mut ui), "cat\n\nmore cat\n");
    // Reading: finding works, replacing does not.
    ui.keys("escape");
    ui.run(Cmd::ToggleReading);
    ui.keys("ctrl-h");
    ui.type_text("cat");
    assert_eq!(ui.found().1, 2);
    ui.shot("dark-find-reading");
    ui.keys("enter tab enter");
    assert_eq!(edited(&mut ui), "cat\n\nmore cat\n");
}

#[test]
fn vim_finds_with_the_bar_too() {
    let mut ui = Ui::vim();
    fs::write(ui.dir.path().join("T.md"), "one\ntwo three\n").unwrap();
    ui.wait(2100);
    ui.run(note("T.md"));
    ui.press("<esc><space>s");
    ui.type_text("three");
    assert_eq!(ui.found(), (1, 1));
    ui.keys("escape");
    ui.press("x");
    assert_eq!(edited(&mut ui), "one\ntwo hree\n");
}

#[test]
fn notes_are_tagged_and_found_by_tag() {
    let mut ui = Ui::new(false, true);
    // Texts of its own, as the sample notes may be in use.
    let before = "---\nstatus: draft\nseason: spring\n---\n\nBeds #garden\n".to_string();
    fs::write(ui.dir.path().join("Ideas/Garden plan.md"), &before).unwrap();
    fs::write(ui.dir.path().join("Welcome.md"), "Hello\n").unwrap();
    ui.wait(2100);
    ui.run(note("Ideas/Garden plan.md"));
    ui.keys("ctrl-shift-t");
    ui.type_text("todo");
    ui.keys("enter");
    // The list stays for the next one.
    ui.type_text("Home/In spring");
    ui.shot("dark-tag-picker");
    ui.keys("enter escape");
    ui.wait(600);
    assert_eq!(ui.read("Ideas/Garden plan.md"), before.replacen("spring\n---", "spring\ntags: [todo, Home/In-spring]\n---", 1));

    // One that is not open.
    ui.run(Cmd::TagNote("Welcome.md".into()));
    ui.type_text("todo");
    ui.shot("dark-tag-picker-known");
    ui.keys("enter escape");
    assert!(ui.read("Welcome.md").starts_with("---\ntags: [todo]\n---\n"));

    ui.run(Cmd::GoToTags);
    ui.run(Cmd::ChooseTag("TODO".into(), false));
    assert_eq!(ui.tagged(), ["Ideas/Garden plan.md", "Welcome.md"]);
    ui.shot("dark-tags");
    // Those that have both, also through the tag above.
    ui.run(Cmd::ChooseTag("home".into(), true));
    assert_eq!(ui.tagged(), ["Ideas/Garden plan.md"]);
    ui.shot("dark-tags-both");
    ui.run(Cmd::ToggleTheme);
    ui.shot("light-tags-both");

    // Taking a tag away can be undone, and without tags there are no properties left.
    ui.run(Cmd::ToggleTag("Ideas/Garden plan.md".into(), "todo".into()));
    assert!(ui.tagged().is_empty());
    ui.run(Cmd::ToggleTag("Ideas/Garden plan.md".into(), "home/in-spring".into()));
    assert_eq!(ui.read("Ideas/Garden plan.md"), before);
    ui.keys("escape");
    ui.click(900., 700., MouseButton::Left);
    ui.keys("ctrl-z");
    ui.wait(600);
    assert!(ui.read("Ideas/Garden plan.md").contains("tags: [Home/In-spring]"));
}

#[test]
fn tags_in_the_text_are_completed_and_kept() {
    let mut ui = open_text("a #reading\n");
    ui.keys("ctrl-end");
    ui.type_text("b #rea");
    ui.shot("dark-tag-completion");
    ui.keys("enter");
    ui.type_text(" c");
    assert_eq!(edited(&mut ui), "a #reading\nb #reading c");
    // What is written in the text is not taken out behind one's back.
    ui.run(Cmd::ToggleTag("T.md".into(), "reading".into()));
    assert_eq!(edited(&mut ui), "a #reading\nb #reading c");
    // Clicking one shows its notes.
    ui.run(Cmd::ToggleReading);
    ui.run(Cmd::ToggleTag("Welcome.md".into(), "reading".into()));
    ui.shot("dark-tag-in-text");
    ui.click(397., 177., MouseButton::Left);
    assert_eq!(ui.tagged(), ["T.md", "Welcome.md"]);
}

#[test]
fn vim_walks_through_the_tags() {
    let mut ui = Ui::vim();
    for (name, tags) in [("A", "-x, -y"), ("B", "-x"), ("C", "-y")] {
        fs::write(ui.dir.path().join(format!("{name}.md")), format!("---\ntags: [{tags}]\n---\n")).unwrap();
    }
    ui.wait(2100);
    ui.run(note("Welcome.md"));
    // These come before the tags of the sample notes.
    ui.press("<esc><space>#");
    ui.press("<cr>");
    assert_eq!(ui.tagged(), ["A.md", "B.md"]);
    ui.press("jv");
    assert_eq!(ui.tagged(), ["A.md"]);
    ui.press("v");
    ui.shot("dark-vim-tags");
    ui.press("klj<cr>");
    assert_eq!(ui.open_now(), "B.md");
}

#[test]
fn notes_with_a_tag_are_searched() {
    let mut ui = Ui::vim();
    let notes = [
        ("Apple", "#fruit\n\nSweet, for the pie.\n"),
        ("Lemon", "#fruit #sour\n\nNot sweet.\n\nAlso for a pie, sweet or not.\n"),
        ("Pie chart", "#fruit\n"),
        ("Sugar", "#sour\n\nSweet, but no fruit in a pie.\n"),
    ];
    for (name, text) in notes {
        fs::write(ui.dir.path().join(format!("{name}.md")), text).unwrap();
    }
    ui.wait(2100);
    ui.run(note("Welcome.md"));
    ui.press("<esc><space>#");
    ui.run(Cmd::ChooseTag("fruit".into(), false));
    ui.shot("dark-tag-search-empty");
    // The keys for searching search here once a tag is chosen.
    ui.press("/");
    ui.type_text("pie");
    // In the text and in names, but only of notes with the tag.
    assert_eq!(ui.tag_hits(), ["Apple.md", "Lemon.md", "Pie chart.md"]);
    ui.shot("dark-tag-search");
    // Narrowing down keeps the search, another tag starts anew.
    ui.run(Cmd::ChooseTag("sour".into(), true));
    assert_eq!(ui.tag_hits(), ["Lemon.md"]);
    ui.run(Cmd::ChooseTag("sour".into(), true));
    ui.press("<down>j<cr>");
    assert_eq!(ui.open_now(), "Lemon.md");
    ui.press("x");
    ui.wait(600);
    assert!(ui.read("Lemon.md").contains("Also for a ie,"));
    ui.run(Cmd::ChooseTag("sour".into(), false));
    assert!(ui.tag_hits().is_empty());
    assert_eq!(ui.tagged(), ["Lemon.md", "Sugar.md"]);
    // By mouse, and Enter opens the first.
    ui.click(150., 523., MouseButton::Left);
    ui.type_text("zzz");
    ui.shot("dark-tag-search-nothing");
    ui.keys("ctrl-a");
    ui.type_text("no fruit");
    ui.keys("enter");
    assert_eq!(ui.open_now(), "Sugar.md");
}

#[test]
fn searches_look_at_names_or_text() {
    let mut ui = Ui::new(false, true);
    for (name, text) in [("Quince", "#fruit\n"), ("Jam", "#fruit\n\nMade of quince.\n"), ("Tree", "A quince.\n")] {
        fs::write(ui.dir.path().join(format!("{name}.md")), text).unwrap();
    }
    ui.wait(2100);
    ui.run(note("Welcome.md"));
    ui.keys("ctrl-shift-f");
    ui.type_text("quince");
    assert_eq!(ui.results(), ["Jam.md", "Quince.md", "Tree.md"]);
    ui.shot("dark-search-both");
    ui.keys("tab");
    assert_eq!(ui.results(), ["Quince.md"]);
    ui.shot("dark-search-names");
    ui.keys("tab");
    assert_eq!(ui.results(), ["Jam.md", "Tree.md"]);
    // By mouse, which leaves the caret in the field.
    ui.click(200., 94., MouseButton::Left);
    assert_eq!(ui.results(), ["Quince.md"]);
    ui.type_text("x");
    assert!(ui.results().is_empty());

    // The search within a tag has a choice of its own.
    ui.run(Cmd::ChooseTag("fruit".into(), false));
    ui.run(Cmd::GoToTags);
    ui.click(150., 523., MouseButton::Left);
    ui.type_text("quince");
    assert_eq!(ui.tag_hits(), ["Jam.md", "Quince.md"]);
    ui.keys("shift-tab");
    assert_eq!(ui.tag_hits(), ["Jam.md"]);
    ui.shot("dark-tag-search-text");
    ui.run(Cmd::ToggleTheme);
    ui.shot("light-tag-search-text");
    ui.keys("shift-tab");
    assert_eq!(ui.tag_hits(), ["Quince.md"]);
    use rubsidian::settings::SearchIn::Names;
    assert_eq!(ui.setting(|s| s.search_in), [Names, Names]);
}

#[test]
fn the_notes_of_a_tag_can_be_made_higher() {
    let config = tempfile::tempdir().unwrap();
    let mut ui = Ui::stored(config.path());
    ui.run(note("Welcome.md"));
    ui.run(Cmd::GoToTags);
    ui.run(Cmd::ChooseTag("getting-started".into(), false));
    ui.shot("dark-tag-notes");
    // The line between them, see the screenshot.
    ui.drag((150., 469.), (150., 300.));
    let high = ui.setting(|s| s.tag_notes);
    assert!((high - 520. / 780.).abs() < 0.01, "{high}");
    ui.shot("dark-tag-notes-high");
    // It is where it was let go of, and both parts always stay in view.
    ui.drag((150., 300.), (150., 815.));
    assert_eq!(ui.setting(|s| s.tag_notes), 0.1);
    ui.shot("dark-tag-notes-low");
    ui.drag((150., 680.), (150., 5.));
    assert_eq!(ui.setting(|s| s.tag_notes), 0.9);
    ui.shot("dark-tag-notes-highest");
    ui.wait(2100);
    let mut ui = ui.restart(config.path());
    assert_eq!(ui.setting(|s| s.tag_notes), 0.9);
}
