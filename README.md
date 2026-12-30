<img src="assets/logo/rubsidian.png" width="96" alt="">

# Rubsidian

**A fast, simple Markdown vault editor that uses about 60 MB of memory.**
Native, written in Rust on [gpui](https://crates.io/crates/gpui), with no browser inside.
The workflow is the one Obsidian users know (a folder of Markdown files, wikilinks, live preview);
the look, icon and name are its own.

![A tour: typing Markdown, linking notes, formulas, tables, pasting an image, drawing on a board, copying from a PDF beside a note, switching vaults, and settings](assets/demo/demo.gif)

## Download

| System | File |
| --- | --- |
| Linux (x86_64) | [rubsidian-linux-x86_64.tar.gz](https://github.com/NasriAnis/rubsidian/releases/latest/download/rubsidian-linux-x86_64.tar.gz) |
| Windows (x86_64), experimental | [rubsidian-windows-x86_64-setup.exe](https://github.com/NasriAnis/rubsidian/releases/latest/download/rubsidian-windows-x86_64-setup.exe) |
| Windows without installing, experimental | [rubsidian-windows-x86_64.zip](https://github.com/NasriAnis/rubsidian/releases/latest/download/rubsidian-windows-x86_64.zip) |
| macOS (Apple Silicon), experimental | [rubsidian-macos-arm64.dmg](https://github.com/NasriAnis/rubsidian/releases/latest/download/rubsidian-macos-arm64.dmg) |

- **Linux:** unpack the file and run `./install-linux.sh` in the unpacked folder. It adds the program, its icon and a menu entry for your
  user, without root. The download needs glibc 2.43 or newer (Ubuntu 26.04, current Arch); on an older system,
  [build it yourself](#build-it-yourself).
- **Windows:** open the installer. It adds Rubsidian to the Start menu for your user, without administrator rights. It is
  not signed, so Windows may warn: choose "More info", then "Run anyway". From the zip, open `rubsidian.exe` and keep
  `pdfium.dll` next to it.
- **macOS:** open the file, drag Rubsidian onto Applications, and open it from there. Apple has not checked the app, so macOS blocks it the
  first time: allow it under System Settings, Privacy & Security, "Open Anyway".

Rubsidian is developed on Linux. The Windows and macOS versions are built automatically and have not been tested by
hand yet. If you try one, please [say how it went](https://github.com/NasriAnis/rubsidian/issues), also when it works.

Then open any folder of Markdown files, such as your Obsidian vault.

When there is a new version, Rubsidian tells you and asks. If you say yes, it saves your notes, updates itself and opens
again where you were. Version 1.0.0 cannot do this yet: download the next one yourself.

## Light, fast, simple

Many note apps, Obsidian included, run on Electron, which brings a whole web browser along.
Rubsidian is one native program that draws its own window.

| Same vault of 1,000 notes | Rubsidian | Obsidian 1.16.2 |
| --- | --- | --- |
| Memory | **about 60 MB** | about 410 MB |
| Window appears after | **0.2 s** | 0.5 s |
| Processes | **1** | 7 |

- **Light:** about a seventh of the memory, which leaves more for everything else you have open.
- **Fast:** the window appears in a fraction of a second, with no loading screen.
- **Simple:** the essentials, ready to use. No plugins to pick, no account, and your notes stay plain files.

If you rely on plugins, sync, canvas or a phone app, Obsidian does far more. Both open the same folder,
so you can use either.

<sub>Measured on Linux (Wayland, Core i7-1355U) with default settings, no plugins and no note open. Memory is the
proportional set size of all processes, 16 seconds after start, without graphics memory. Start time is the median
of four warm starts, until the first frame. Your numbers will differ.</sub>

## Private

Everything stays on your computer. Notes are plain files in the folder you choose, and settings are saved on your own
machine. Rubsidian collects no data: there is no account, no tracking and no telemetry.

It goes online for one thing: once a day it asks GitHub, where it is published, whether there is a new version. As with any
download, GitHub sees your internet address; nothing about you or your notes is sent. You can switch this off in the
settings.

## What it does

- File tree with folders, drag to move, right-click menu, inline rename (links follow)
- Tabs with back/forward; sessions are restored
- Live preview: Markdown shows only where the caret is. Reading view with Ctrl+E
- `[[links]]` with completion, tags, tasks, callouts, code, tables, images, properties
- Tables edited in place: Tab and Enter move between cells and add rows, right-click adds or deletes rows and columns
- Insert anything from the command palette (Ctrl+P): headings, lists, code blocks, callouts, formulas, links, pictures and
  more. Type "insert" to see them all
- Images from `![[wikilinks]]` and `![Markdown](links.png)`; Ctrl+V pastes them, saved where the vault's Obsidian settings say, or in `Attachments`
- Pictures open in tabs from the file tree, Ctrl+O, or a note (click when reading, Ctrl+click when editing); renaming one updates the notes that show it
- PDF files open in tabs too: scroll, zoom with Ctrl+wheel or Ctrl+Plus and Minus, select and copy text. `[[paper.pdf#page=3]]` opens a page
- Drawings: sticky notes, shapes, arrows that stay attached, pasted pictures, text, a pen and an eraser on an endless page, sketched or clean. They are
  `.excalidraw` files; `![[plan.excalidraw]]` shows one in a note
- Two sides next to each other with `Ctrl+\`, for two notes, a note and a PDF, or two places in one note. Tabs can be
  dragged from side to side, and F6 switches between them
- Opens every vault the way you left it: tabs, split, scroll position, PDF page and zoom. Ctrl+Shift+O switches
  between vaults
- Find and replace in a note with Ctrl+F and Ctrl+H
- Search all notes by name, by text or by both; Tab switches
- Tags of your own, such as `todo`, `reading` or `project/garden`: give them to a note with Ctrl+Shift+T, or type `#todo`
  in its text. The left sidebar lists all tags with their counts and shows the notes with one, or with several together, and searches in them
- Settings with Ctrl+, for the theme, default view, text size, daily notes, where new notes go (for each vault), drawings and how images are saved
- Vim keys, if you want them: in notes, and to get around the whole window without a mouse
- Every shortcut and Vim key can be changed in the settings
- LaTeX math: `$inline$`, `$$block$$` (one line or several), also in tables and headings
- Backlinks, outline, search, quick open, command palette, daily note, light and dark

Notes save half a second after you stop typing. Deleted notes go to `.trash` in the vault.
If a note changes on disk while you edit it, the other version is kept as `<name> (conflict).md`.

| Keys | |
| --- | --- |
| Ctrl+O / Ctrl+P | Open a note / run a command |
| Ctrl+N / Ctrl+T / Ctrl+W | New note / new tab / close tab |
| Ctrl+F / Ctrl+H | Find / replace in the note |
| Ctrl+Shift+F | Search all notes |
| Ctrl+Shift+T | Tag the note |
| Ctrl+E | Edit or read |
| Ctrl+B / Ctrl+I / Ctrl+L | Bold / italic / toggle task |
| Alt+Left / Alt+Right | Back / forward |
| F2 | Rename |

These are the usual ones. Change them in the settings, under Shortcuts. If a key is already used for something else, Rubsidian asks first.

### Vim keys

Switch them on in the settings, or run "Switch Vim keys on or off" with Ctrl+P. Notes then have normal, insert and visual
mode, with counts, operators, text objects, registers, search and `.` to repeat. The same keys work in the sidebars, PDF files and settings.

| Keys | |
| --- | --- |
| Space f / Space / / Space p | Open a note / search all notes / run a command |
| Space s / Space S | Find / replace in the note |
| Space T / Space # | Tag the note / go to the tags, where v adds a tag to the filter |
| Space e / Space b / Space l | Go to the files / links to this note / outline |
| Ctrl+W h / Ctrl+W l | Go left / right, also into the sidebars |
| Ctrl+W v / Ctrl+W c | Open to the side / close the tab |
| g t / g T | Next / previous tab |
| g d / Ctrl+O | Open the link under the cursor / go back |
| a, r, d d, s in the file list | New note, rename, delete, open to the side |
| `:w` `:q` `:e name` `:12` | Save, close, open a note, go to a line |

Outside insert mode these replace shortcuts with the same keys, such as Ctrl+W and Ctrl+O. Block selection, macros, marks
and `:s` are not there.

## Build it yourself

With a current stable [Rust](https://rustup.rs):

    scripts/get-pdfium.sh               # once, for opening PDF files
    cargo run --release                 # reopens the last vault
    cargo run --release -- ~/my-vault   # opens a folder

On Linux, `./install-linux.sh` installs what `cargo build --release` made. The packages needed for
building on Ubuntu are listed under `LINUX_PACKAGES` in [build.yml](.github/workflows/build.yml).

## Code

`vault.rs` files and links, `markdown.rs` line parser, `math.rs` formulas, `pdf.rs` PDF files, `drawing.rs` and `board.rs` drawings, `editor.rs` text editing and painting,
`insert.rs` inserts, `find.rs` find and replace, `tags.rs` tags, `vim.rs` Vim keys, `keys.rs` all shortcuts, `workspace.rs` the window, `update.rs` new versions. `cargo test` drives the real UI headlessly; `SHOTS=<dir> cargo test`
also saves screenshots. The tour above is filmed the same way, see `assets/demo/make.py`.

## License

Copyright (c) 2026 Nasri Anis. Rubsidian is free software under the [GNU General Public License, version 3](LICENSE):
you may use, change and share it, and if you distribute a changed version, you have to share its source under the same
license. It comes without any warranty.

The logo is drawn for Rubsidian. Icons are from [Lucide](https://lucide.dev) (ISC); the font is derived from Inter (OFL),
and text in drawings is set in Patrick Hand (OFL).
Math is laid out by [RaTeX](https://github.com/erweixin/RaTeX) (MIT) with the KaTeX fonts (OFL).
PDF files are read by [PDFium](https://pdfium.googlesource.com/pdfium/) (Apache 2.0 and BSD), built by
[pdfium-binaries](https://github.com/bblanchon/pdfium-binaries).
Their licenses sit next to the files in `assets/` and `vendor/pdfium/`.
