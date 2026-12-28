<img src="assets/logo/rubsidian.png" width="96" alt="">

# Rubsidian

A small, native Markdown vault editor written in Rust on [gpui](https://crates.io/crates/gpui).
The workflow is the one Obsidian users know (a folder of Markdown files, wikilinks, live preview);
the look, icon and name are its own.

    cargo run --release                 # reopens the last vault
    cargo run --release -- ~/my-vault   # opens a folder

On Linux, `./install-linux.sh` adds the program, its icon and a menu entry for your user.

## What it does

- File tree with folders, drag to move, right-click menu, inline rename (links follow)
- Tabs with back/forward; sessions are restored
- Live preview: Markdown shows only where the caret is. Reading view with Ctrl+E
- `[[links]]` with completion, tags, tasks, callouts, code, tables, images, properties
- Tables edited in place: Tab and Enter move between cells and add rows, right-click adds or deletes rows and columns
- Images from `![[wikilinks]]` and `![Markdown](links.png)`; Ctrl+V pastes them, saved where the vault's Obsidian settings say, or in `Attachments`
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

`vault.rs` files and links, `markdown.rs` line parser, `math.rs` formulas, `editor.rs` text editing and painting,
`workspace.rs` the window. `cargo test` drives the real UI headlessly; `SHOTS=<dir> cargo test`
also saves screenshots.

The logo is drawn for Rubsidian. Icons are from [Lucide](https://lucide.dev) (ISC); the font is derived from Inter (OFL).
Math is laid out by [RaTeX](https://github.com/erweixin/RaTeX) (MIT) with the KaTeX fonts (OFL).
Licenses sit next to the files in `assets/`.
