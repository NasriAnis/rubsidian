//! The vault: a plain folder of Markdown files. All paths here are relative to its root.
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
}

/// A snapshot of the folder. Cheap to rescan: unchanged files keep their cached text.
#[derive(Clone, Default, PartialEq)]
pub struct Vault {
    pub root: PathBuf,
    pub folders: Vec<PathBuf>,
    pub notes: BTreeMap<PathBuf, Note>,
    /// Non-Markdown files, kept for image embeds.
    pub files: Vec<PathBuf>,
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
                            Note { modified, text: String::from_utf8_lossy(&bytes).into() }
                        }
                    };
                    vault.notes.insert(rel, note);
                } else {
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

    /// Absolute path of an embedded image, by path or by bare file name.
    pub fn resolve_file(&self, target: &str) -> Option<PathBuf> {
        let target = target.replace("%20", " ");
        let found = self.files.iter().find(|f| **f == *Path::new(&target)).or_else(|| {
            self.files.iter().find(|f| f.file_name() == Some(OsStr::new(&target)))
        })?;
        Some(self.root.join(found))
    }

    /// Shortest link text that still resolves to `path`.
    pub fn link_text(&self, path: &Path) -> String {
        let name = stem(path);
        if self.resolve(&name).as_deref() == Some(path) { name } else { link_path(path) }
    }

    pub fn backlinks(&self, target: &Path) -> Vec<Mention> {
        let mut found = Vec::new();
        let mut resolved = HashMap::new();
        for (path, note) in &self.notes {
            if path == target {
                continue;
            }
            for range in wikilinks(&note.text) {
                let inner = &note.text[range.clone()];
                let name = inner.split('|').next().unwrap_or("");
                let hit = resolved
                    .entry(name.to_lowercase())
                    .or_insert_with(|| self.resolve(name).as_deref() == Some(target));
                if *hit {
                    found.push(mention(path, &note.text, range.start - 2..range.end + 2));
                }
            }
        }
        found
    }

    /// Case-insensitive search in note names and contents.
    pub fn search(&self, query: &str, limit: usize) -> Vec<Mention> {
        let query = query.trim().to_lowercase();
        let mut found = Vec::new();
        if query.is_empty() {
            return found;
        }
        for (path, note) in &self.notes {
            let before = found.len();
            let mut line_start = 0;
            for line in note.text.split_inclusive('\n') {
                if let Some(range) = find_ignore_case(line, &query) {
                    let range = line_start + range.start..line_start + range.end;
                    found.push(mention(path, &note.text, range));
                }
                line_start += line.len();
            }
            if found.len() == before && stem(path).to_lowercase().contains(&query) {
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
        let full = self.root.join(path);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&full)?;
        std::io::Write::write_all(&mut file, text.as_bytes())?;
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
        let mut edits = Vec::new();
        for (path, note) in &self.notes {
            let mut out = String::new();
            let mut copied = 0;
            for range in wikilinks(&note.text) {
                let inner = &note.text[range.clone()];
                let end = inner.find(['|', '#']).unwrap_or(inner.len());
                let name = &inner[..end];
                let new = if name.contains('/') { link_path(to) } else { stem(to) };
                if !new.eq_ignore_ascii_case(name) && self.resolve(name).as_deref() == Some(from) {
                    out.push_str(&note.text[copied..range.start]);
                    out.push_str(&new);
                    copied = range.start + end;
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
