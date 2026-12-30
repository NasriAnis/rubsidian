# Rubsidian: guide for whoever works on it next

A native Markdown vault editor in Rust on gpui. It has Obsidian's layout and workflow, with its own name,
colors, icon and wording. Repo: https://github.com/NasriAnis/rubsidian

State on 2026-12-29: version 1.2.0, tags `v0.1.0`, `v0.1.1`, `v1.0.0`, `v1.1.0` and `v1.2.0`. `README.md` is for users; this file is for
building it further. When something here stops being true, fix it in the same change.

## What the owner asked for

- Obsidian's UI and base features, all in Rust with gpui. "Dont add a lot of features, make it look good."
- Editing must feel solid: an early version where tables and other text were hard to edit was called
  "really bad and impossible to do". Nothing may jump or reflow under the mouse, and notes must stay
  readable and centered whatever the sidebars do.
- Things that can be configured go in the settings window; more will be added to it over time.
- Works with existing Obsidian vaults, including Markdown-style image links.
- Emphasis for the public: less memory, faster and simpler than Obsidian. Only claim what was measured.
- Keep our own identity. Obsidian's logo, name and icon are its makers' trademarks: do not copy them.
- The license is GPL-3.0 only, chosen by the owner. New dependencies and assets have to be compatible with it.
- The owner commits, pushes and tags; give them the commands unless they ask you to do it.

## Commands

    cargo run --release -- sample-vault         # run on the sample notes; without a folder, reopens the last vault
    cargo test                                  # everything: 41 unit tests and 63 UI tests
    cargo test --lib                            # unit tests only, what GitHub runs
    mkdir -p /tmp/s && SHOTS=/tmp/s cargo test  # also saves screenshots: look at them after UI changes
    NOTES=<dir> SHOTS=<dir> cargo test --test ui renders_given_notes   # screenshots of your own notes
    scripts/get-pdfium.sh                       # once: fetches PDFium into vendor/, for opening PDF files
    cargo build --release && ./install-linux.sh # install for the current user
    scripts/update-key.sh                       # once, by the owner: the key that signs updates
    python3 assets/logo/draw.py                 # redraw the logo and export every icon format

Refilm the README tour: `mkdir /tmp/demo && DEMO=/tmp/demo cargo test --test ui films_the_demo`, then
`python3 assets/demo/make.py /tmp/demo`. It needs PDFium. Look at the frames before using the result.

`SHOTS`, `NOTES` and `DEMO` folders must exist. The UI tests need a GPU, so GitHub does not run them: run them yourself.

## Map

| File | What it holds |
| --- | --- |
| `src/main.rs` | Start: settings file, folder argument, window options |
| `src/workspace.rs` | The window: tabs, sidebars, tree, pickers, menus, settings window, saving. `Cmd` is every command, `run` carries them out |
| `src/keys.rs` | Every command and Vim key with its usual keys, and those chosen in the settings. The palette and the settings window are made from it |
| `src/editor.rs` | Text editor entity: editing (`Op`), undo, mouse, clipboard, layout and painting |
| `src/table.rs` | More `impl Editor`: everything about editing inside tables |
| `src/vim.rs` | More `impl Editor`: Vim keys in notes |
| `src/insert.rs` | More `impl Editor`: the "Insert …" commands |
| `src/find.rs` | More `impl Editor`: finding and replacing in a note |
| `src/tags.rs` | Tags: reading them from a note, and changing those in its properties. No UI |
| `src/markdown.rs` | Line parser: source line to displayed text, styles, links, images, formulas |
| `src/math.rs` | LaTeX formulas through RaTeX, painted as SVG |
| `src/pdf.rs` | PDF files: the thread PDFium runs on, and `PdfView`, the column of pages |
| `src/drawing.rs` | Drawings: the file format, shapes, hit tests, painting, previews in notes |
| `src/board.rs` | `Board`, the view of a drawing: tools, mouse, typing, undo, panels |
| `src/vault.rs` | Files, links, search, backlinks, attachments, renames, trash. No UI |
| `src/settings.rs` | `Settings` (stored) and `OPTIONS` (what the settings window shows) |
| `src/update.rs` | New versions: finding, checking and installing them. No UI |
| `installer-windows.iss` | The Windows installer (Inno Setup) |
| `src/theme.rs` | The "Oxide" colors, dark and light |
| `src/ui.rs` | Small helpers: icons, tooltips, scrollbar, `bind` |
| `src/assets.rs` | Embedded icons, fonts, logo |
| `tests/ui.rs` | Drives the real window headlessly |
| `build.rs` | Embeds the icon in the Windows program |

## How it works

### Vault and files

- `Vault` is a snapshot of the folder with all note texts in memory. A background scan runs every 2 seconds
  and reuses notes whose modified time is unchanged. There is no file watcher.
- All paths in `Vault` and `Cmd` are relative to the vault root. Names starting with `.` are skipped.
- `Workspace.generation` goes up on each of our own file changes, so a scan that raced with one is thrown
  away. After changing files yourself, call `rescan`.
- Text is saved 500 ms after typing stops, through a temporary file (`write_atomic`). Files with CRLF keep it;
  the editor only sees `\n`.
- **Never lose text.** If the file changed on disk meanwhile, the other version is kept as
  `<name> (conflict).md`. If saving fails, the text stays and a message says so. Delete moves to `.trash`.
  Creating, renaming and pasting never overwrite (`free_path`).
- Renaming or moving a note rewrites the `[[wikilinks]]` to it (`relink`); for a picture or other file, `relink_files`
  rewrites wikilinks and Markdown links.
- From `.obsidian/app.json` we read, and never write, `useMarkdownLinks`, `attachmentFolderPath`, `newFileLocation` and
  `newFileFolderPath`.

### Editor

- `Editor` serves two modes: `Document` (notes) and `Field` (titles, search, settings, pickers).
- Offsets are byte offsets in the source. `markdown::Line` maps between source and displayed text with
  `to_source` / `to_shown`, because Markdown syntax is hidden unless the caret or selection touches it.
- `contexts()` finds blocks (code, table, quote, math, front matter) for all lines; `parse()` then handles
  one line. `Editor::layout` turns lines into cached `Row`s, each made of `Visual`s (wrapped screen lines).
  The cache key covers everything that affects a row: if you add an input to `shape`, add it to the hash.
- While the mouse button is down, `frozen` keeps the revealed syntax as it was, so text does not move
  under the pointer. Clicks in the page margin go to the line beside them.
- Links are told apart by `Links` callbacks (`exists`, `image`, `complete`), so the editor knows no vault.
- Typed, pasted and deleted text goes through `Editor::input`, which protects tables. `replace` is the raw edit
  with undo; use it only where the range cannot reach into a table's structure.

### Inserting

- Everything the parser shows has an "Insert …" command in the palette, made from an `Insert`. A new one needs a case in
  `insert_markdown` and `can_insert`, an entry in `COMMANDS`, and maybe `other_words`, which the palette also searches.
- Marks at the start of lines (headings, lists, quotes) go on all selected lines, and off again where all have them. Blocks
  get empty lines around them and never split a quote. In tables only what fits in a cell is possible, in code nothing.

### Finding and replacing

- The bar (`FindBar`, `render_find`) lies over the note, so opening it moves nothing. It belongs to one tab and goes along
  to the note in use (`move_find`). `Editor.finding` has the places; `reparse` looks again after every change.
- The place shown has its Markdown revealed although the bar has the focus, as what was found may be hidden. Capitals
  count only when typed (`vim::matches`, shared with `/`).
- In tables only what is within one cell can be replaced (`can_replace`), through `input`. The rest is left and counted.
  Replacing all is one undo step.

### Searching notes

The search of all notes and that of the notes with a tag each look at names, text or both (`Settings.search_in`, `SEARCH_IN`),
chosen below the field or with Tab. Only notes are found, not pictures, PDFs or drawings.

### Tags

- A note has the tags in its text (`#todo`, not in code or formulas) and those under `tags:` in its properties. `Note.tags`
  is made when a note is read or saved, so make a `Note` with `Note::new`. Capitals do not matter; `a/b` also counts for `a`.
- "Tag this note" and the sidebar change only the properties (`tags::change`), never the text. Lists written in a way we
  do not fully understand are left alone, with a message. An open note is changed through its editor
  (`change_elsewhere`), so it can be undone and nothing scrolls.
- The notes of the chosen tags can be searched (`tag_search`, `tag_hits`), with the same results as the search of all notes.
  In `Pane::Tags`, lines count on from the tags into those notes or hits.
- The line between the tags and their notes can be dragged (`Settings.tag_notes`, a share of the height).
- There is no list of tags apart from the notes: a tag is there as long as a note has it.

### Tables

- The grid always stays visible, also while editing. The caret rests only in cells, never on pipes or the
  rule row (`snap`). The source shows only while the row under the header is being typed.
- Tab and Enter move between cells and add rows. Selections that cover part of a table only clear cell
  text; those running through a whole table remove it. Typed `|` is escaped, newlines become spaces.
- Cells wrap, and `measure_table` / `share_width` share the page width between the columns.
- `random_editing_never_breaks_a_table` does random edits. Keep it passing when you touch this.

### Keys and Vim keys

- `keys.rs` has two lists: `COMMANDS` (palette, shortcut and Vim keys) and `VIM_KEYS` (what only makes sense with Vim keys).
  The settings store only what differs from them, in `Settings.keys` and `Settings.vim_keys`, by `id`: **never change an id**.
- A key can belong to one row only, also as the start of a longer one (`g` and `g g`); `Row::assign` takes it from the
  other. The settings window always asks first (`choose_keys`), also when going back to the usual keys. The group "In the file list" is apart and comes first there. Keys that do not parse are skipped.
- Vim keys are off by default. `Workspace::key` sees every key before the shortcuts do (`intercept_keystrokes`), finds its
  meaning in the `Keymap` and gives it to the note (`Editor::vim_act`), a sidebar, a PDF or a panel. In a note outside
  insert mode, letters without a meaning are swallowed; `vim_typing` also stops text from input methods.
- Outside insert mode Vim keys win from shortcuts: Ctrl+W, O, I, B, E, F, D and U mean what they do in Vim. In insert mode
  only Ctrl+W differs: it deletes a word. Drawings keep their own keys; there only `:` and those with Ctrl work.
- Up and down go by lines on screen, operators by lines of the text. One command is one undo step (`Change.group`).
- Registers and the last search are shared by all notes (`Shared`). Changes to tables go through `input`, or take whole rows.

### Sidebars

Chosen widths are in the settings; `Workspace.shown` is what fits, so the note stays readable in small windows.

### Split

- There are at most two sides. All tabs are in one list, and `Tab.right` says where each is; without a split none is
  on the right. `active` is the tab in use, and its side is the one commands act on. `beside` is the tab in front on
  the other side. `show_active` closes the split when the left side runs empty; use `front`, `side` and `neighbor`.
- One note can be open on both sides. Each has its own `Editor`, and `edited` passes every change on with
  `Editor::mirror`. They share one undo `History`, since its places only fit the one text, and are saved as one:
  `dirty` and `saved` are always the same for both. Anything new that changes a tab's text has to keep that up.
- A click makes its side the one in use (`enter_side`) but leaves the focus to what was clicked. Focusing the text
  before its own mouse handler runs would show Markdown under the pointer.
- `Editor.anchor` keeps the text at the top of the view in place when the width changes or the other side types.

### Sessions

- `Session` (in `settings.rs`) is what was open in a vault: tabs, split, sidebars, open folders and the place in each
  tab. Each vault has its own file in `vaults/` next to `state.json`, so two windows do not overwrite each other. These
  files are also the list of recent vaults (`recent_vaults`).
- `remember` stores it when something changed: every 2 seconds, when switching vaults and at the end. When the desktop
  closes the window, the view is gone before `on_app_quit`, so `on_window_should_close` does it.
- `restore` brings it back. Places are kept as text offsets (`Editor::place`) or fractions of a page (`PdfView::place`),
  never pixels from the top, so they hold in a window of another size. Undo steps are not kept.

### Images

- Supported: `![[name.png]]`, `![[name.png|300]]`, `![alt](path.png)` with percent-encoding.
- Ctrl+V: the editor emits `Event::Attach`; `Workspace::attach` saves the file and inserts the link. Place,
  name, format and link style come from the settings; by default from the vault's Obsidian settings, else
  `Attachments`. Copied image files keep their name and format.

- Pictures (`vault::PICTURES`) open in tabs of their own, drawn by `render_picture`. Such a tab still has an `Editor`,
  empty and never shown. **It must never be saved**: that would overwrite the picture. `save`, `Cmd::Editor` and
  `focus_active` check for this; use `is_note(path)` before touching a tab's text. `Cmd::OpenNote` opens both kinds.
- On a picture in a note, a plain click places the caret when editing and opens it when reading; Ctrl+click opens a tab.

### PDF files

- PDFium is a C++ library loaded while running, from next to the program, `../lib/rubsidian`, `../Frameworks` or
  `vendor/pdfium` (`library()` in `pdf.rs`). Without it everything else works. The owner chose it over the all-Rust
  hayro because it can also read text. Its build number in `scripts/get-pdfium.sh` has to match the version the
  `pdfium-render` crate is made for; the checksums there have to change with it.
- PDFium can do one thing at a time, so one thread owns it and answers `Job`s. Never call it from elsewhere.
- Pages are drawn in strips of 1024 pixels. `fetch` asks for one missing piece at a time, what is on screen first, and
  drops strips that are far away. Hidden tabs keep none (`rest`).
- Text is a list of `Glyph`s with places as fractions of the page, read for pages on screen only.
- Tabs with a PDF are like those with a picture: their `Editor` is empty and must never be saved (`is_shown`).

### Drawings

- `.excalidraw` files, which excalidraw.com opens too. `Element` keeps fields it does not know in `rest`, and kinds it
  cannot draw as `Kind::Other`, so nothing is lost when saving. A file that is not a drawing is `broken`: **never saved**.
- `is_shown` is true for drawings, but unlike pictures and PDFs they are saved: ask `is_edited`. The tab's `Editor` is
  empty; `Tab.drawing` has the content.
- A change goes `begin`, change, `settle` (labels and attached arrows follow), `commit` (tidies references, makes an undo
  step, emits `Changed`). While the mouse drags, `before` is what gets saved, and moves are worked out from it.
- Two sides share one `History`, and `edited` passes the elements on with `Board::mirror`.
- Colors are stored for a light page, as Excalidraw does; `drawing::color` swaps light and dark in the dark theme.
- Sticky notes are rectangles without a line, marked in `customData` (`make_sticky`), as is their text. They keep their
  colors in the dark theme, and `fit_sticky` picks the text size. Tab adds the next one.
- The plus on each side of a shape (`Handle::Grow`): a click adds a connected shape (`grow`), dragging pulls out an arrow.
- Pictures are inside the file (`Scene.files`), as Excalidraw does it, at most 2000 pixels wide or high. Unused ones stay in
  memory for undo and are left out when saving. `Picture` decodes in the background; turned, mirrored and see-through
  ones are painted from a copy (`copy_for`), since gpui paints them upright and solid only.
- `text` has the line breaks from wrapping, `original_text` what was typed. gpui cannot turn glyphs, so text at an angle
  is painted from the outlines of the bundled fonts (`letters`).
- gpui 0.3.0 has no pen pressure on Linux. The pen is thinner where it is fast; pressures in files are used.

### Math

`$inline$`, `$$block$$` on one or several lines, also in tables and headings. An inline formula is a run of
invisible placeholder characters as wide as the formula (`Formula::placeholder`), with the SVG painted over it.

### Settings

Stored in `$XDG_CONFIG_HOME/rubsidian/state.json`, or `~/.config/rubsidian/state.json`.
To add one:

1. Add a field to `Settings` and its default. Old files keep loading (`serde(default)`).
2. Add an entry to `OPTIONS`: section, title, help, control (`Switch`, `Choice`, `Number`, `Folder`), and when it is shown.
3. Use it. If open notes must react at once, do that in `apply_settings`.

A setting that each vault has for itself goes in `VaultSettings` instead (`Settings.here`), and its help says so. It is stored
in the vault's `Session` file, and loaded even when sessions are not restored. Where new notes go is one (`note_folder`): it
counts for new notes and those made from a link or the picker, not for daily notes, "New note here" or names with a folder.

The window draws itself from `OPTIONS`. Changes arrive as `Cmd::Set(index, value)`.

To add a command: a `Cmd` variant, its case in `run`, and if wanted an entry in `COMMANDS` in `keys.rs`, which puts it in the
palette and in the settings. A new Vim key is an `Act`, its case in `vim_act`, and an entry in `VIM_KEYS`.

### Updates

- A release has `update.txt` (version and SHA-256 of each file) and `update.txt.sig`, an Ed25519 signature of it, both
  made by `scripts/sign-release.sh`. `Updater` accepts nothing that does not fit the key in `assets/update.pub`.
- **While `assets/update.pub` is empty, there are no updates**: the program never looks, and releases have no list. The
  owner makes the key once with `scripts/update-key.sh`. It can never be changed for copies already installed, and if the
  private half is lost, they can never be updated again.
- `Place` is how this copy was installed. Linux: only `~/.local/bin/rubsidian`, by running the `install-linux.sh` of the
  new version. macOS: swaps the whole `.app`, from the `.tar.gz` and not the `.dmg`. Windows: runs the new installer with
  `/SILENT /update=1`, which waits for us to end and starts the new version. `Loose` copies get a link to the download
  page; `Foreign` ones (built from source, from a package manager) are only looked after when asked.
- A new version has to answer `--version` before it replaces anything on Linux and macOS, as it may need a newer glibc.
  Keep that option working, and `install-linux.sh` able to run without questions: older versions depend on both.
- It looks 10 seconds after start if the last time was over a day ago. "Not now" is for a week, or until a newer version.
- Tests make their own key and server (`updates_only_when_told_to`). Nothing in them goes online.

## Look

- Dark: background `#1d1a18`, accent copper `#e0784a`. Light: `#fffdfa` and `#b9502a`. Take colors from
  `Theme`, never write them in views. Interface font "Rubsidian Sans" (Inter, renamed); monospace is picked
  from the installed ones.
- Icons are Lucide SVGs in `assets/icons`; a new one must also be listed in `src/assets.rs`.
- The logo is an original faceted gold stone. Edit `assets/logo/draw.py`, not the exported files.
- Interface text is short and plain, in our own words rather than Obsidian's.

## gpui notes

- gpui and gpui_platform 0.3.0 from crates.io. The API differs from Zed's main branch and from most examples:
  read the source in `~/.cargo/registry/src/*/gpui-0.3.0`.
- gpui exports its own `test` macro. In `tests/ui.rs`, `use std::prelude::v1::test` keeps `#[test]` normal.
- Write shortcuts as `secondary-…` (Ctrl, or Cmd on macOS) and bind them with `ui::bind`.
- Dependencies are optimized in dev builds (`Cargo.toml`), since gpui is slow otherwise.
- `embed-fonts` in `ratex-svg` is needed: formulas must not depend on installed fonts.

## Tests

`Ui` in `tests/ui.rs` opens the real `Workspace` on a temporary copy of the notes of `sample-vault` listed in `SAMPLE`:
`ui.run(Cmd::…)`, `ui.keys("ctrl-o down enter")`, `ui.type_text("…")`, `ui.click(x, y, button)`,
`ui.press("ciwnew<esc>")` for Vim keys, `ui.wait(ms)` to pass time (600 for saving, 2100 for a scan), `ui.read("Note.md")`, `ui.shot("name")`.
Add a test for each behavior you add or fix. Never test on someone's real vault.

## Releases

`.github/workflows/build.yml` runs on every push to `main`, on pull requests and on tags. It runs the unit
tests and builds Linux x86_64, macOS arm64 and Windows x86_64. **Pushing a tag `v*` also publishes a GitHub
release with the downloads, which installed copies then offer as an update.** The tag has to match `Cargo.toml`. To release:

1. Change `version` in `Cargo.toml`, run `cargo check` (updates `Cargo.lock`; the build uses `--locked`), commit, push.
2. When that build is green: `git tag -a v0.1.2 -m "Rubsidian 0.1.2" && git push origin v0.1.2`.

The macOS app is for Apple Silicon but built on an Intel machine (`macos-26-intel`), because jobs waiting for GitHub's
Apple Silicon machines were often dropped after 15 minutes ("not acquired by Runner"). If a macOS build is still
missing, the release goes out without it; `gh run rerun <run> --failed` builds it and adds it to the release.

What is in the downloads: Linux has the program, icon, menu entry and `install-linux.sh`; macOS has `Rubsidian.app`
(ad-hoc signed), as a `.dmg` for people and a `.tar.gz` for updates; Windows has an installer, tried out by the
workflow, and a zip. Never rename them: installed copies look for these names. On Wayland the taskbar icon comes from
the installed `rubsidian.desktop`, found through the app id `rubsidian`; keep those names the same.

## Measurements

Release build against Obsidian 1.16.2 on the same generated vault of 1,000 notes, no note open, no plugins,
Wayland, Core i7-1355U:

| | Rubsidian | Obsidian |
| --- | --- | --- |
| Memory (PSS of all processes, 16 s after start, without graphics memory) | 58 to 59 MB | 411 to 412 MB |
| First frame, four warm starts | 0.20, 0.20, 0.21, 0.25 s | 0.48, 0.47, 1.26, 0.45 s |
| Processes | 1 | 7 |

How: both ran in a separate `kwin_wayland --virtual` session with a temporary home. Memory is the sum of `Pss`
in `/proc/<pid>/smaps_rollup` over the process tree. The first frame is the first `wl_surface.attach` in the
`WAYLAND_DEBUG=client` output. Start Obsidian with `--password-store=basic` and use a session bus without
service activation, or it opens a KDE Wallet password prompt on the real desktop. Not measured: typing speed,
very large notes, memory with notes open.

## Known limits

- Images from the web, SVG and AVIF show as links.
- PDFs: no search inside, clickable links, outline, password entry or embedding in notes. A file that changes on
  disk shows its new content when its tab is opened again. PDFium runs in our process: a file that crashes it takes
  the app along.
- The picture view fits the window; it has no zoom.
- Drawings: frames show as a dashed box and are kept. SVG pictures cannot be pasted, and pictures cannot be dropped in. No export, making groups, or search in them. The
  `.excalidraw.md` files of the Obsidian plugin open as notes. Not tried with a real tablet, nor on excalidraw.com.
- `\color` in formulas is ignored.
- Vim keys: no block selection, macros, marks, `:s` or sentences. Links cannot be opened by key in the reading view.
- No plugins, sync, canvas, graph or mobile version.
- Developed on Linux only. The macOS and Windows builds compile on GitHub, but nobody has reported running
  them. Real Ctrl+V from other programs is only covered by simulated clipboard tests.
- Updating was tried for real on Linux only. macOS may refuse to let the app replace itself; it then says so and links to
  the download page.
- The programs are not signed with a paid certificate, so Windows and macOS warn at first start.

## Ideas, none of them started

- More settings, as the owner names them.
