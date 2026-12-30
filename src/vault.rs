//! The vault: a plain folder of Markdown files. All paths here are relative to its root.
use crate::settings::SearchIn;
use crate::{markdown, tags};
use anyhow::{Context as _, Result, bail};
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Clone, PartialEq)]
pub struct Note {
    pub modified: Option<SystemTime>,
    pub text: Arc<str>,
    pub tags: Arc<[String]>,
}

impl Note {
    pub fn new(modified: Option<SystemTime>, text: Arc<str>) -> Note {
        Note { modified, tags: tags::tags(&text).into(), text }
    }
}

/// A tag of the vault.
#[derive(Clone, PartialEq, Debug)]
pub struct Tag {
    pub name: String,
    /// How many notes have it, or one below it.
    pub count: usize,
}

/// A snapshot of the folder. Cheap to rescan: unchanged files keep their cached text.
#[derive(Clone, Default, PartialEq)]
pub struct Vault {
    pub root: PathBuf,
    pub folders: Vec<PathBuf>,
    pub notes: BTreeMap<PathBuf, Note>,
    /// Non-Markdown files, kept for image embeds.
    pub files: Vec<PathBuf>,
    /// When the drawings among them last changed.
    pub drawings: BTreeMap<PathBuf, Option<SystemTime>>,
}

pub struct Mention {
    pub path: PathBuf,
    /// Byte offset of the match in the note.
    pub offset: usize,
    pub snippet: String,
    /// The match inside `snippet`.
    pub hit: Range<usize>,
}

pub fn is_note(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

/// Endings of the image files that can be shown.
pub const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

pub fn is_picture(path: &Path) -> bool {
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    PICTURES.contains(&ext.as_str())
}

pub fn is_pdf(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

pub fn is_drawing(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(DRAWING))
}

pub const DRAWING: &str = "excalidraw";

/// Whether what is in `path` can be edited here, and so has to be saved.
pub fn is_edited(path: &Path) -> bool {
    !is_shown(path) || is_drawing(path)
}

/// Whether `path` is a file other than a note that has a view of its own.
pub fn is_shown(path: &Path) -> bool {
    is_picture(path) || is_pdf(path) || is_drawing(path)
}

/// What a file is called on screen. Notes and drawings go without their ending.
pub fn label(path: &Path) -> String {
    if is_note(path) || is_drawing(path) { stem(path) } else { path.file_name().unwrap_or_default().to_string_lossy().into_owned() }
}

pub fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn hidden(name: &OsStr) -> bool {
    name.to_string_lossy().starts_with('.')
}

/// `path` without its `.md`, with forward slashes: how links spell a note.
fn link_path(path: &Path) -> String {
    let path = if is_note(path) { path.with_extension("") } else { path.to_path_buf() };
    path.to_string_lossy().replace('\\', "/")
}

/// `target` as seen from the folder of `from`, or nothing when it leaves the vault.
fn beside(from: &Path, target: &str) -> Option<PathBuf> {
    let mut path = from.parent().unwrap_or(Path::new("")).to_path_buf();
    if target.starts_with('/') {
        path.clear();
    }
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if !path.pop() {
                    return None;
                }
            }
            part => path.push(part),
        }
    }
    Some(path)
}

/// Undoes percent-encoding. Anything that is not valid stays as it is.
pub fn decode(text: &str) -> String {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let hex = |b: u8| (b as char).to_digit(16);
        if let (b'%', [a, b, ..]) = (first, tail)
            && let (Some(a), Some(b)) = (hex(*a), hex(*b))
        {
            out.push((a * 16 + b) as u8);
            rest = &tail[2..];
        } else {
            out.push(first);
            rest = tail;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// Encodes just what would end or confuse a Markdown link.
fn encode(text: &str) -> String {
    let special = |c: char| c.is_ascii_whitespace() || "%()<>#?\\\"".contains(c);
    text.chars().map(|c| if special(c) { format!("%{:02X}", c as u32) } else { c.to_string() }).collect()
}

impl Vault {
    pub fn scan(root: &Path, previous: Option<&Vault>) -> Vault {
        let mut vault = Vault { root: root.to_path_buf(), ..Default::default() };
        let mut pending = vec![PathBuf::new()];
        while let Some(dir) = pending.pop() {
            let Ok(entries) = fs::read_dir(root.join(&dir)) else { continue };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Ok(kind) = entry.file_type() else { continue };
                if hidden(&name) {
                    continue;
                }
                let rel = dir.join(&name);
                if kind.is_dir() {
                    vault.folders.push(rel.clone());
                    pending.push(rel);
                } else if is_note(&rel) {
                    let modified = fs::metadata(entry.path()).and_then(|m| m.modified()).ok();
                    let cached = previous
                        .and_then(|v| v.notes.get(&rel))
                        .filter(|n| n.modified.is_some() && n.modified == modified);
                    let note = match cached {
                        Some(note) => note.clone(),
                        None => {
                            let bytes = fs::read(entry.path()).unwrap_or_default();
                            Note::new(modified, String::from_utf8_lossy(&bytes).into())
                        }
                    };
                    vault.notes.insert(rel, note);
                } else {
                    if is_drawing(&rel) {
                        let modified = fs::metadata(entry.path()).and_then(|m| m.modified()).ok();
                        vault.drawings.insert(rel.clone(), modified);
                    }
                    vault.files.push(rel);
                }
            }
        }
        vault.folders.sort();
        vault.files.sort();
        vault
    }

    pub fn name(&self) -> String {
        self.root.file_name().unwrap_or(self.root.as_os_str()).to_string_lossy().into_owned()
    }

    /// Finds the note a `[[target]]` points to: exact path first, then the
    /// shallowest note with that name. Headings (`#...`) are ignored.
    pub fn resolve(&self, target: &str) -> Option<PathBuf> {
        let target = target.split('#').next().unwrap_or("").trim().to_lowercase();
        let target = target.strip_suffix(".md").unwrap_or(&target);
        if target.is_empty() {
            return None;
        }
        let tail = format!("/{target}");
        let mut best: Option<(&PathBuf, usize)> = None;
        for path in self.notes.keys() {
            let link = link_path(path).to_lowercase();
            if link == target {
                return Some(path.clone());
            }
            let depth = path.components().count();
            if link.ends_with(&tail) && best.is_none_or(|(_, d)| depth < d) {
                best = Some((path, depth));
            }
        }
        best.map(|(path, _)| path.clone())
    }

    /// Finds the note a link in `from` points to. Paths may be relative, as in Markdown links.
    pub fn resolve_from(&self, from: &Path, target: &str) -> Option<PathBuf> {
        let plain = decode(target);
        let name = plain.split('#').next().unwrap_or("");
        let relative = (name.contains('/') || name.ends_with(".md")).then(|| beside(from, name)).flatten();
        relative.and_then(|path| self.resolve(&link_path(&path))).or_else(|| self.resolve(target)).or_else(|| self.resolve(name))
    }

    /// The pictures, PDFs and drawings in the vault.
    pub fn shown_files(&self) -> impl Iterator<Item = &PathBuf> {
        self.files.iter().filter(|path| is_shown(path))
    }

    /// Whether `path` is a note, picture, PDF or drawing that is there to open.
    pub fn can_open(&self, path: &Path) -> bool {
        self.notes.contains_key(path) || is_shown(path) && self.has_file(path)
    }

    /// The file an address in `from` points to, and what of the address names it: `a.pdf#page=2`
    /// is about `a.pdf`, unless a file is really called that.
    pub fn split_address<'a>(&self, from: &Path, address: &'a str) -> Option<(PathBuf, &'a str)> {
        let whole = self.resolve_file(from, address).map(|file| (file, address));
        whole.or_else(|| {
            let name = address.split_once('#')?.0;
            Some((self.resolve_file(from, name)?, name))
        })
    }

    fn has_file(&self, path: &Path) -> bool {
        self.files.binary_search_by(|f| f.as_path().cmp(path)).is_ok()
    }

    /// Absolute path of the file a link in `from` points to: relative to the note, from
    /// the top of the vault, or just by name wherever it is.
    pub fn resolve_file(&self, from: &Path, target: &str) -> Option<PathBuf> {
        let plain = decode(target);
        let paths = [Some(PathBuf::from(target)), beside(from, &plain), beside(Path::new(""), &plain)];
        let found = paths.into_iter().flatten().find(|path| self.has_file(path)).or_else(|| {
            let name = Path::new(&plain).file_name()?.to_string_lossy().to_lowercase();
            let same = |f: &&PathBuf| f.file_name().is_some_and(|f| f.to_string_lossy().to_lowercase() == name);
            self.files.iter().find(same).cloned()
        })?;
        Some(self.root.join(found))
    }

    /// A setting of the vault's `.obsidian` folder, so both apps agree on where things go.
    fn shared_setting(&self, key: &str) -> Option<serde_json::Value> {
        let text = fs::read_to_string(self.root.join(".obsidian/app.json")).ok()?;
        serde_json::from_str::<serde_json::Value>(&text).ok()?.get(key).cloned()
    }

    /// Whether links to images should be wikilinks, going by the vault.
    pub fn prefers_wikilinks(&self) -> bool {
        self.shared_setting("useMarkdownLinks").and_then(|v| v.as_bool()) != Some(true)
    }

    /// The folder new notes belong in while the note `from` is open, if the vault says so.
    pub fn new_note_folder(&self, from: &Path) -> Option<PathBuf> {
        match self.shared_setting("newFileLocation")?.as_str()? {
            "root" => Some(PathBuf::new()),
            "current" => Some(from.parent()?.to_path_buf()),
            "folder" => beside(Path::new(""), self.shared_setting("newFileFolderPath")?.as_str()?),
            _ => None,
        }
    }

    /// The folder new attachments of the note `from` belong in, going by the vault.
    pub fn attachment_folder(&self, from: &Path) -> PathBuf {
        let setting = self.shared_setting("attachmentFolderPath");
        let folder = setting.as_ref().and_then(|v| v.as_str()).unwrap_or("Attachments");
        let start = if folder.starts_with('.') { from } else { Path::new("") };
        beside(start, folder.trim_start_matches('/')).unwrap_or_default()
    }

    /// Stores a file in `folder` without overwriting any. Returns its path in the vault.
    pub fn add_attachment(&self, folder: &Path, name: &str, ext: &str, bytes: &[u8]) -> Result<PathBuf> {
        let path = self.free_path(folder, name, &format!(".{ext}"));
        self.create_file(&path, bytes)?;
        Ok(path)
    }

    /// What to write in the note `from` to show the image `file`. Call after a rescan.
    pub fn image_link(&self, from: &Path, file: &Path, wikilink: bool) -> String {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        if wikilink {
            let unique = self.files.iter().filter(|f| f.file_name() == file.file_name()).count() < 2;
            return format!("![[{}]]", if unique { name.into_owned() } else { link_path(file) });
        }
        let label = stem(file).replace(['[', ']', '|'], " ");
        format!("![{label}]({})", address(from, file))
    }

    /// Shortest link text that still resolves to `path`.
    pub fn link_text(&self, path: &Path) -> String {
        let name = stem(path);
        if self.resolve(&name).as_deref() == Some(path) { name } else { link_path(path) }
    }

    /// What to write in a wikilink to a file that is not a note: its name, if there is only one like it.
    pub fn file_text(&self, path: &Path) -> String {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let only = self.resolve_file(Path::new(""), &name).is_some_and(|found| found == self.root.join(path));
        if only { name } else { path.to_string_lossy().replace('\\', "/") }
    }

    pub fn backlinks(&self, target: &Path) -> Vec<Mention> {
        let mut found = Vec::new();
        if !is_note(target) {
            let (name, full) = (label(target).to_lowercase(), self.root.join(target));
            for (path, note) in &self.notes {
                for link in markdown::addresses(&note.text) {
                    let address = &note.text[link.address];
                    // Looking a file up takes longer than ruling it out by its name.
                    if !address.contains("://")
                        && decode(address).to_lowercase().contains(&name)
                        && self.split_address(path, address).is_some_and(|(file, _)| file == full)
                    {
                        found.push(mention(path, &note.text, link.link));
                    }
                }
            }
            return found;
        }
        let mut resolved = HashMap::new();
        let target_stem = stem(target).to_lowercase();
        for (path, note) in &self.notes {
            if path == target {
                continue;
            }
            for link in markdown::addresses(&note.text) {
                let raw = &note.text[link.address.clone()];
                if link.wikilink {
                    let hit = resolved
                        .entry(raw.to_lowercase())
                        .or_insert_with(|| self.resolve(raw).as_deref() == Some(target));
                    if *hit {
                        found.push(mention(path, &note.text, link.link));
                    }
                } else {
                    if raw.contains("://") || raw.starts_with("mailto:") || raw.starts_with('#') {
                        continue;
                    }
                    let addr = raw.split('#').next().unwrap_or("");
                    if addr.is_empty() || !decode(addr).to_lowercase().contains(&target_stem) {
                        continue;
                    }
                    if self.resolve_from(path, addr).as_deref() == Some(target) {
                        found.push(mention(path, &note.text, link.link));
                    }
                }
            }
        }
        found
    }

    /// All tags. Those below another, like `project/garden`, come after it, and count for it too.
    pub fn tags(&self) -> Vec<Tag> {
        let mut found: BTreeMap<String, Tag> = BTreeMap::new();
        for note in self.notes.values() {
            let mut seen = Vec::new();
            for tag in note.tags.iter() {
                let ends = tag.match_indices('/').map(|(at, _)| at).chain([tag.len()]);
                for name in ends.map(|end| &tag[..end]) {
                    // Sorts what is below a tag right after it.
                    let key = name.to_lowercase().replace('/', "\0");
                    if !seen.contains(&key) {
                        found.entry(key.clone()).or_insert_with(|| Tag { name: name.into(), count: 0 }).count += 1;
                        seen.push(key);
                    }
                }
            }
        }
        found.into_values().collect()
    }

    /// The notes that have all of these tags, by name.
    pub fn tagged(&self, chosen: &[String]) -> Vec<PathBuf> {
        let has = |note: &Note| chosen.iter().all(|chosen| note.tags.iter().any(|tag| tags::belongs(tag, chosen)));
        let mut found: Vec<_> = self.notes.iter().filter(|(_, note)| has(note)).map(|(path, _)| path.clone()).collect();
        found.sort_by_cached_key(|path| stem(path).to_lowercase());
        found
    }

    /// Case-insensitive search in note names and contents.
    pub fn search(&self, query: &str, limit: usize) -> Vec<Mention> {
        self.search_among(query, SearchIn::Both, limit, |_| true)
    }

    /// The same, in some of the notes only, or only in names or texts.
    pub fn search_among(&self, query: &str, within: SearchIn, limit: usize, among: impl Fn(&Path) -> bool) -> Vec<Mention> {
        let query = query.trim().to_lowercase();
        let mut found = Vec::new();
        if query.is_empty() {
            return found;
        }
        for (path, note) in self.notes.iter().filter(|(path, _)| among(path)) {
            let before = found.len();
            let mut line_start = 0;
            let text = if within == SearchIn::Names { "" } else { &*note.text };
            for line in text.split_inclusive('\n') {
                if let Some(range) = find_ignore_case(line, &query) {
                    let range = line_start + range.start..line_start + range.end;
                    found.push(mention(path, &note.text, range));
                }
                line_start += line.len();
            }
            if within != SearchIn::Text && found.len() == before && stem(path).to_lowercase().contains(&query) {
                found.push(Mention { path: path.clone(), offset: 0, snippet: String::new(), hit: 0..0 });
            }
            if found.len() >= limit {
                break;
            }
        }
        found.truncate(limit);
        found
    }

    /// `name.ext`, `name 1.ext`, ... whichever is free in `folder`.
    pub fn free_path(&self, folder: &Path, name: &str, ext: &str) -> PathBuf {
        (0..)
            .map(|n| match n {
                0 => folder.join(format!("{name}{ext}")),
                n => folder.join(format!("{name} {n}{ext}")),
            })
            .find(|p| !self.root.join(p).exists())
            .unwrap()
    }

    pub fn create_note(&self, path: &Path, text: &str) -> Result<()> {
        self.create_file(path, text.as_bytes())
    }

    fn create_file(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        let full = self.root.join(path);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&full)?;
        std::io::Write::write_all(&mut file, bytes)?;
        Ok(())
    }

    /// Moves or renames; never overwrites.
    pub fn rename(&self, from: &Path, to: &Path) -> Result<()> {
        let (old, new) = (self.root.join(from), self.root.join(to));
        let same_file = from.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase();
        if new.exists() && !same_file {
            bail!("“{}” already exists", stem(to));
        }
        if let Some(parent) = new.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&old, &new).with_context(|| format!("Could not move {}", from.display()))
    }

    /// Deleting is reversible: things move to `.trash` inside the vault.
    pub fn trash(&self, path: &Path) -> Result<PathBuf> {
        let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let to = self.free_path(Path::new(".trash"), &stem(path), &ext);
        self.rename(path, &to)?;
        Ok(to)
    }

    /// Rewrites every link that resolves to `from` so it names `to`. Call before
    /// the file itself is moved. Returns the edited notes with their new text.
    pub fn relink(&self, from: &Path, to: &Path) -> Vec<(PathBuf, String)> {
        self.relink_notes(&|path| if path == from { to.to_path_buf() } else { path.to_path_buf() })
    }

    /// Rewrites wikilinks and Markdown links to notes that `moved` gives a new path, as well as
    /// relative Markdown note links inside moved notes. Call before moving anything.
    pub fn relink_notes(&self, moved: &dyn Fn(&Path) -> PathBuf) -> Vec<(PathBuf, String)> {
        let mut edits = Vec::new();
        for (path, note) in &self.notes {
            let note_to = moved(path);
            let note_moved_dir = note_to.parent() != path.parent();
            let mut out = String::new();
            let mut copied = 0;
            for link in markdown::addresses(&note.text) {
                let raw = &note.text[link.address.clone()];
                if link.wikilink {
                    let Some(target) = self.resolve(raw) else { continue };
                    let to = moved(&target);
                    if to == target {
                        continue;
                    }
                    let new = if raw.contains('/') { link_path(&to) } else { stem(&to) };
                    if !new.eq_ignore_ascii_case(raw) {
                        out.push_str(&note.text[copied..link.address.start]);
                        out.push_str(&new);
                        copied = link.address.start + raw.len();
                    }
                } else {
                    if raw.contains("://") || raw.starts_with("mailto:") || raw.starts_with('#') {
                        continue;
                    }
                    let old = raw.split('#').next().unwrap_or("");
                    if old.is_empty() {
                        continue;
                    }
                    let Some(target) = self.resolve_from(path, old) else { continue };
                    let to = moved(&target);
                    let plain = decode(old);
                    let has_md = plain.len() >= 3 && plain[plain.len() - 3..].eq_ignore_ascii_case(".md");
                    let has_slash = plain.contains('/');
                    if to == target {
                        if !note_moved_dir || (!has_slash && !has_md) {
                            continue;
                        }
                        let beside_ok = beside(path, &plain)
                            .is_some_and(|p| self.resolve(&link_path(&p)).as_deref() == Some(target.as_path()));
                        if !beside_ok {
                            continue;
                        }
                    }
                    let new = if has_md {
                        address(&note_to, &to)
                    } else if has_slash {
                        let full = address(&note_to, &to);
                        full.strip_suffix(".md").unwrap_or(&full).to_string()
                    } else {
                        encode(&stem(&to))
                    };
                    if old != new && decode(old) != decode(&new) {
                        out.push_str(&note.text[copied..link.address.start]);
                        out.push_str(&new);
                        copied = link.address.start + old.len();
                    }
                }
            }
            if copied > 0 {
                out.push_str(&note.text[copied..]);
                edits.push((path.clone(), out));
            }
        }
        edits
    }

    /// Like `relink`, for the pictures and other files that `moved` gives a new path, and
    /// relative Markdown file links inside notes that moved to another folder.
    pub fn relink_files(&self, moved: &dyn Fn(&Path) -> PathBuf) -> Vec<(PathBuf, String)> {
        let mut edits = Vec::new();
        let any_file_moved = self.files.iter().any(|file| moved(file) != *file);
        let any_note_moved_dir = self.notes.keys().any(|note| moved(note).parent() != note.parent());
        if !any_file_moved && !any_note_moved_dir {
            return edits;
        }
        for (path, note) in &self.notes {
            let note_to = moved(path);
            let note_moved_dir = note_to.parent() != path.parent();
            let mut out = String::new();
            let mut copied = 0;
            for link in markdown::addresses(&note.text) {
                let old = &note.text[link.address.clone()];
                if !old.contains('.') || old.contains("://") || self.resolve_from(path, old).is_some() {
                    continue;
                }
                let Some((full, old)) = self.split_address(path, old) else { continue };
                let file = full.strip_prefix(&self.root).unwrap_or(&full);
                let to = moved(file);
                if to == file {
                    if link.wikilink || !note_moved_dir {
                        continue;
                    }
                    let plain = decode(old);
                    let beside_ok = beside(path, &plain).is_some_and(|p| p == file);
                    if !beside_ok {
                        continue;
                    }
                }
                let new = if !link.wikilink {
                    address(&note_to, &to)
                } else {
                    let taken = self.files.iter().any(|f| f != file && f.file_name() == to.file_name());
                    if old.contains('/') || taken { link_path(&to) } else { to.file_name().unwrap_or_default().to_string_lossy().into_owned() }
                };
                if old != new && (link.wikilink || decode(old) != decode(&new)) {
                    out.push_str(&note.text[copied..link.address.start]);
                    out.push_str(&new);
                    copied = link.address.start + old.len();
                }
            }
            if copied > 0 {
                out.push_str(&note.text[copied..]);
                edits.push((path.clone(), out));
            }
        }
        edits
    }
}

/// `file` as a Markdown link in the note `from` spells it.
fn address(from: &Path, file: &Path) -> String {
    let folder: Vec<_> = from.parent().into_iter().flat_map(Path::components).collect();
    let parts: Vec<_> = file.components().collect();
    let shared = folder.iter().zip(&parts).take_while(|(a, b)| a == b).count();
    let down = parts[shared..].iter().map(|part| encode(&part.as_os_str().to_string_lossy()));
    let path: Vec<String> = folder[shared..].iter().map(|_| "..".to_string()).chain(down).collect();
    path.join("/")
}

/// Whether `name` can be a note or folder name that links can also spell.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name == name.trim()
        && !name.starts_with('.')
        && !name.contains(|c: char| c.is_control() || r#"/\:*?"<>|#^[]"#.contains(c))
}

/// Write through a temporary file so a crash never leaves half a note behind.
pub fn write_atomic(path: &Path, text: &str) -> Result<()> {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let name = real.file_name().unwrap_or_default().to_string_lossy();
    let temp = real.with_file_name(format!(".{name}.rubsidian-tmp"));
    fs::write(&temp, text)?;
    if let Ok(meta) = fs::metadata(&real) {
        fs::set_permissions(&temp, meta.permissions()).ok();
    }
    fs::rename(&temp, &real).with_context(|| format!("Could not save {name}"))
}

/// Ranges of the text between `[[` and `]]`.
pub fn wikilinks(text: &str) -> Vec<Range<usize>> {
    let mut links = Vec::new();
    let mut at = 0;
    while let Some(open) = text[at..].find("[[") {
        let start = at + open + 2;
        let Some(len) = text[start..].find("]]") else { break };
        if text[start..start + len].contains(['\n', '[']) {
            at = start;
            continue;
        }
        links.push(start..start + len);
        at = start + len + 2;
    }
    links
}

/// `needle` must already be lowercase.
fn find_ignore_case(hay: &str, needle: &str) -> Option<Range<usize>> {
    hay.char_indices().find_map(|(start, _)| {
        let mut want = needle.chars();
        let mut next = want.next();
        for (i, c) in hay[start..].char_indices() {
            for low in c.to_lowercase() {
                match next {
                    Some(n) if n == low => next = want.next(),
                    Some(_) => return None,
                    None => {}
                }
            }
            if next.is_none() {
                return Some(start..start + i + c.len_utf8());
            }
        }
        None
    })
}

fn mention(path: &Path, text: &str, hit: Range<usize>) -> Mention {
    let line_start = text[..hit.start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[hit.end..].find('\n').map_or(text.len(), |i| hit.end + i);
    let back = text[line_start..hit.start].char_indices().rev().take(30).last();
    let start = line_start + back.map_or(hit.start - line_start, |(i, _)| i);
    let ahead = text[hit.end..line_end].char_indices().nth(90);
    let end = hit.end + ahead.map_or(line_end - hit.end, |(i, _)| i);
    let lead = if start > line_start { "…" } else { "" };
    Mention {
        path: path.to_path_buf(),
        offset: hit.start,
        snippet: format!("{lead}{}", text[start..end].trim_end()),
        hit: lead.len() + hit.start - start..lead.len() + hit.end - start,
    }
}

/// Subsequence match score for pickers; higher is better.
pub fn fuzzy(query: &str, text: &str) -> Option<i32> {
    let text = text.to_lowercase();
    let query = query.trim().to_lowercase();
    if let Some(at) = text.find(&query) {
        return Some(1000 - at.min(400) as i32 - text.len().min(400) as i32);
    }
    let mut chars = text.char_indices();
    let (mut score, mut last) = (0, None);
    for q in query.chars().filter(|c| !c.is_whitespace()) {
        let (i, _) = chars.find(|(_, c)| *c == q)?;
        if last.is_some_and(|l| i == l + 1) {
            score += 5;
        }
        last = Some(i);
    }
    Some(score - text.len().min(400) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let full = dir.path().join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, text).unwrap();
        }
        let vault = Vault::scan(dir.path(), None);
        (dir, vault)
    }

    #[test]
    fn links_resolve_and_follow_renames() {
        let (_dir, v) = vault(&[
            ("a.md", "see [[Beta]] and [[beta|x]], [[sub/Beta#h]] not [[Other]]"),
            ("sub/Beta.md", ""),
            (".hidden/x.md", ""),
        ]);
        assert_eq!(v.notes.len(), 2);
        let beta = PathBuf::from("sub/Beta.md");
        assert_eq!(v.resolve("beta#heading"), Some(beta.clone()));
        assert_eq!(v.resolve("eta"), None);
        assert_eq!(v.backlinks(&beta).len(), 3);
        let edits = v.relink(&beta, Path::new("sub/Gamma.md"));
        assert_eq!(edits[0].1, "see [[Gamma]] and [[Gamma|x]], [[sub/Gamma#h]] not [[Other]]");
    }

    #[test]
    fn markdown_backlinks_and_move_relinking() {
        let (_dir, v) = vault(&[
            ("CPU/a.md", "see [b](b.md#h) [p](../Pics/old.png) [d](../Pics/a.pdf#page=2) [w](https://x.y/b.md) [m](mailto:b@x.y) [s](#b) [[b\\|tbl]]"),
            ("CPU/b.md", "plain"),
            ("root.md", "[a](CPU/a.md) [b](CPU/b.md#top) [[CPU/b]] ![img](Pics/old.png)"),
            ("Pics/old.png", ""),
            ("Pics/a.pdf", ""),
        ]);
        let b = PathBuf::from("CPU/b.md");
        // a.md has [b](b.md#h) and [[b\|tbl]]; root.md has [b](CPU/b.md#top) and [[CPU/b]].
        assert_eq!(v.backlinks(&b).len(), 4);

        // Moving a single note to another folder updates relative note and file links inside it.
        let move_a = |p: &Path| if p == Path::new("CPU/a.md") { "a.md".into() } else { p.to_path_buf() };
        let note_edits = v.relink_notes(&move_a);
        let a_notes = &note_edits.iter().find(|(p, _)| p == Path::new("CPU/a.md")).unwrap().1;
        assert!(a_notes.contains("[b](CPU/b.md#h)"), "{a_notes}");
        assert!(note_edits.iter().find(|(p, _)| p == Path::new("root.md")).unwrap().1.contains("[a](a.md)"));
        let file_edits = v.relink_files(&move_a);
        let a_files = &file_edits.iter().find(|(p, _)| p == Path::new("CPU/a.md")).unwrap().1;
        assert!(a_files.contains("[p](Pics/old.png)"), "{a_files}");
        assert!(a_files.contains("[d](Pics/a.pdf#page=2)"), "{a_files}");
        // root.md did not move and Pics/old.png did not move.
        assert!(!file_edits.iter().any(|(p, _)| p == Path::new("root.md")));

        // Renaming a note inside the same folder updates links to it, not its own file links.
        let rename_a = |p: &Path| if p == Path::new("CPU/a.md") { "CPU/a2.md".into() } else { p.to_path_buf() };
        assert!(v.relink_files(&rename_a).is_empty());
        assert_eq!(v.relink_notes(&rename_a).len(), 1);

        // Moving a folder keeps internal relative links intact and updates external links.
        let move_dir = |p: &Path| p.strip_prefix("CPU").map_or(p.to_path_buf(), |r| Path::new("Arch").join(r));
        let dir_notes = v.relink_notes(&move_dir);
        assert!(!dir_notes.iter().any(|(p, _)| p == Path::new("CPU/a.md")), "{dir_notes:?}");
        let root_after = &dir_notes.iter().find(|(p, _)| p == Path::new("root.md")).unwrap().1;
        assert_eq!(root_after, "[a](Arch/a.md) [b](Arch/b.md#top) [[Arch/b]] ![img](Pics/old.png)");
        assert!(v.relink_files(&move_dir).is_empty());

        // Renaming target note updates escaped wikilinks in tables and Markdown links.
        let rename_b = |p: &Path| if p == Path::new("CPU/b.md") { "CPU/c.md".into() } else { p.to_path_buf() };
        let b_edits = v.relink_notes(&rename_b);
        let a_after = &b_edits.iter().find(|(p, _)| p == Path::new("CPU/a.md")).unwrap().1;
        assert!(a_after.contains("[b](c.md#h)") && a_after.contains("[[c\\|tbl]]"), "{a_after}");
    }

    #[test]
    fn images_resolve_and_link_both_ways() {
        let (dir, mut v) = vault(&[
            ("CPU/x86/a.md", ""),
            ("CPU/b.md", ""),
            ("Files/Attachments/My pic (1).png", ""),
            (".obsidian/app.json", r#"{"attachmentFolderPath":"Files/Attachments","useMarkdownLinks":true}"#),
        ]);
        let (note, pic) = (Path::new("CPU/x86/a.md"), Path::new("Files/Attachments/My pic (1).png"));
        let link = "../../Files/Attachments/My%20pic%20%281%29.png";
        assert_eq!(v.image_link(note, pic, false), format!("![My pic (1)]({link})"));
        assert_eq!(v.image_link(note, pic, true), "![[My pic (1).png]]");
        for target in [link, "My pic (1).png", "Files/Attachments/My pic (1).png", "../moved/my%20pic%20(1).png"] {
            assert_eq!(v.resolve_file(note, target), Some(dir.path().join(pic)), "{target}");
        }
        assert_eq!(v.resolve_file(note, "../../../../etc/passwd"), None);
        assert_eq!(v.resolve_from(note, "../b.md#x"), Some("CPU/b.md".into()));
        assert!(!v.prefers_wikilinks());
        let added = v.add_attachment(&v.attachment_folder(note), "My pic (1)", "png", b"x").unwrap();
        assert_eq!(added, Path::new("Files/Attachments/My pic (1) 1.png"));
        v = Vault::scan(dir.path(), None);
        assert!(v.files.contains(&added));
        assert_eq!(decode("100% %zz %C3%A9"), "100% %zz é");
    }

    #[test]
    fn links_to_pictures_follow_renames() {
        let (_dir, v) = vault(&[
            ("CPU/a.md", "![[old.png|300]] ![x](../Pics/old.png) [l](../Pics/old.png) ![[other.png]] ![w](https://x.y/old.png) é"),
            ("Pics/b.md", "![](old.png) ![[Pics/old.png]] `v1.0` [[a]]"),
            ("Pics/old.png", ""),
            ("Pics/other.png", ""),
            ("Pics/a.pdf", ""),
            ("n.md", "[p](Pics/a.pdf#page=2) [[a.pdf#page=3|x]]"),
        ]);
        let pdf = |p: &Path| if p == Path::new("Pics/a.pdf") { "Pics/b c.pdf".into() } else { p.to_path_buf() };
        assert_eq!(v.relink_files(&pdf)[0].1, "[p](Pics/b%20c.pdf#page=2) [[b c.pdf#page=3|x]]");
        assert_eq!(v.backlinks(Path::new("Pics/a.pdf")).len(), 2);
        let old = Path::new("Pics/old.png");
        assert_eq!(v.backlinks(old).len(), 5);
        let one = |p: &Path| if p == old { "Pics/new (1).png".into() } else { p.to_path_buf() };
        let edits = v.relink_files(&one);
        assert_eq!(edits[0].1, "![[new (1).png|300]] ![x](../Pics/new%20%281%29.png) [l](../Pics/new%20%281%29.png) ![[other.png]] ![w](https://x.y/old.png) é");
        assert_eq!(edits[1].1, "![](new%20%281%29.png) ![[Pics/new (1).png]] `v1.0` [[a]]");
        // A note that moves along with its picture keeps a link that still works.
        let all = |p: &Path| p.strip_prefix("Pics").map_or(p.to_path_buf(), |rest| Path::new("Art").join(rest));
        let edits = v.relink_files(&all);
        assert_eq!(edits[1].1, "![](old.png) ![[Art/old.png]] `v1.0` [[a]]");
        assert!(edits[0].1.starts_with("![[old.png|300]] ![x](../Art/old.png)"));
        assert!(v.relink_files(&|p| p.to_path_buf()).is_empty());
    }

    #[test]
    fn rename_never_overwrites_and_trash_keeps_everything() {
        let (dir, v) = vault(&[("a.md", "A"), ("b.md", "B"), ("sub/a.md", "A2")]);
        assert!(v.rename(Path::new("a.md"), Path::new("b.md")).is_err());
        v.trash(Path::new("a.md")).unwrap();
        v.trash(Path::new("sub/a.md")).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join(".trash/a.md")).unwrap(), "A");
        assert_eq!(fs::read_to_string(dir.path().join(".trash/a 1.md")).unwrap(), "A2");
    }

    #[test]
    fn search_handles_unicode() {
        let (_dir, v) = vault(&[("n.md", "first\nİstanbul Straße ÉCOLE here\n")]);
        let hits = v.search("école", 10);
        assert_eq!(&hits[0].snippet[hits[0].hit.clone()], "ÉCOLE");
        assert!(v.search("zzz", 10).is_empty());
    }
}
