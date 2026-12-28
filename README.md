<img src="assets/logo/rubsidian.png" width="96" alt="">

# Rubsidian

**A fast, simple Markdown vault editor that uses about 60 MB of memory.**
Native, written in Rust on [gpui](https://crates.io/crates/gpui), with no browser inside.
The workflow is the one Obsidian users know (a folder of Markdown files, wikilinks, live preview);
the look, icon and name are its own.

![A tour: typing Markdown, linking notes, formulas, tables, pasting an image, and settings](assets/demo/demo.gif)

    cargo run --release                 # reopens the last vault
    cargo run --release -- ~/my-vault   # opens a folder

PDF files need the PDFium library, which the downloads include. When building yourself, run
`scripts/get-pdfium.sh` once.

On Linux, `./install-linux.sh` adds the program, its icon and a menu entry for your user.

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

## What it does

- File tree with folders, drag to move, right-click menu, inline rename (links follow)
- Tabs with back/forward; sessions are restored
- Live preview: Markdown shows only where the caret is. Reading view with Ctrl+E
- `[[links]]` with completion, tags, tasks, callouts, code, tables, images, properties
- Tables edited in place: Tab and Enter move between cells and add rows, right-click adds or deletes rows and columns
- Images from `![[wikilinks]]` and `![Markdown](links.png)`; Ctrl+V pastes them, saved where the vault's Obsidian settings say, or in `Attachments`
- Pictures open in tabs from the file tree, Ctrl+O, or a note (click when reading, Ctrl+click when editing); renaming one updates the notes that show it
- PDF files open in tabs too: scroll, zoom with Ctrl+wheel or Ctrl+Plus and Minus, select and copy text. `[[paper.pdf#page=3]]` opens a page
- Two sides next to each other with `Ctrl+\`, for two notes, a note and a PDF, or two places in one note. Tabs can be
  dragged from side to side, and F6 switches between them
- Opens every vault the way you left it: tabs, split, scroll position, PDF page and zoom. Ctrl+Shift+O switches
  between vaults
- Settings with Ctrl+, for the theme, default view, text size, daily notes and how images are saved
- LaTeX math: `$inline$`, `$$block$$` (one line or several), also in tables and headings
- Backlinks, outline, search, quick open, command palette, daily note, light and dark

Notes save half a second after you stop typing. Deleted notes go to `.trash` in the vault.
If a note changes on disk while you edit it, the other version is kept as `<name> (conflict).md`.

| Keys | |
| --- | --- |
| Ctrl+O / Ctrl+P | Open a note / run a command |
| Ctrl+N / Ctrl+T / Ctrl+W | New note / new tab / close tab |
| Ctrl+Shift+F | Search all notes |
| Ctrl+E | Edit or read |
| Ctrl+B / Ctrl+I / Ctrl+L | Bold / italic / toggle task |
| Alt+Left / Alt+Right | Back / forward |
| F2 | Rename |

## Code

`vault.rs` files and links, `markdown.rs` line parser, `math.rs` formulas, `pdf.rs` PDF files, `editor.rs` text editing and painting,
`workspace.rs` the window. `cargo test` drives the real UI headlessly; `SHOTS=<dir> cargo test`
also saves screenshots. The tour above is filmed the same way, see `assets/demo/make.py`.

The logo is drawn for Rubsidian. Icons are from [Lucide](https://lucide.dev) (ISC); the font is derived from Inter (OFL).
Math is laid out by [RaTeX](https://github.com/erweixin/RaTeX) (MIT) with the KaTeX fonts (OFL).
PDF files are read by [PDFium](https://pdfium.googlesource.com/pdfium/) (Apache 2.0 and BSD), built by
[pdfium-binaries](https://github.com/bblanchon/pdfium-binaries).
Licenses sit next to the files in `assets/` and `vendor/pdfium/`.
