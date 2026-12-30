//! Line-oriented Markdown: turns one source line into what is displayed, plus the
//! mapping between source and displayed byte offsets that editing needs.
use crate::math::Formula;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

/// Text style bits, one set per displayed byte.
pub mod flag {
    pub const BOLD: u32 = 1;
    pub const ITALIC: u32 = 1 << 1;
    pub const STRIKE: u32 = 1 << 2;
    pub const CODE: u32 = 1 << 3;
    pub const MARK: u32 = 1 << 4;
    pub const LINK: u32 = 1 << 5;
    pub const MISSING: u32 = 1 << 6;
    pub const TAG: u32 = 1 << 7;
    pub const SYNTAX: u32 = 1 << 8;
    pub const MONO: u32 = 1 << 9;
    pub const KEYWORD: u32 = 1 << 10;
    pub const STRING: u32 = 1 << 11;
    pub const COMMENT: u32 = 1 << 12;
    pub const NUMBER: u32 = 1 << 13;
    pub const MUTED: u32 = 1 << 14;
    /// Invisible text reserving room for a formula.
    pub const MATH: u32 = 1 << 15;
    pub const ERROR: u32 = 1 << 16;
}
use flag::*;

#[derive(Clone, Debug, PartialEq, Hash)]
pub enum Block {
    Normal,
    Front,
    Code { lang: Rc<str> },
    Table { columns: usize },
    Quote { callout: Option<Rc<str>> },
    /// A `$$ ... $$` formula standing on its own.
    Math { tex: Rc<str> },
}

/// What the lines around a line say about it.
#[derive(Clone, Debug, PartialEq, Hash)]
pub struct Context {
    pub block: Block,
    /// Lines of the enclosing block.
    pub group: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Marker {
    Bullet,
    Number(String),
    /// Whether it is ticked, and the source offset of the character between the brackets.
    Task(bool, usize),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text,
    Heading(usize),
    Rule,
    Code,
    Fence,
    Front,
    TableRow { header: bool },
    TableRule,
    Math,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Note(String),
    Url(String),
    Tag(String),
    /// A file of the vault, by its full path.
    File(PathBuf),
}

#[derive(Debug)]
pub struct Link {
    pub shown: Range<usize>,
    pub target: Target,
    /// The Markdown around it is visible, so a plain click should place the caret.
    pub revealed: bool,
}

/// Horizontal alignment of a table column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// An embedded image file.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub target: String,
    /// Width, and maybe height, when the link sets them: `|300` or `|300x200`.
    pub size: Option<(f32, Option<f32>)>,
    /// Column showing this picture when it sits inside a table cell.
    pub column: Option<usize>,
}

#[derive(Debug)]
pub struct Line {
    pub kind: Kind,
    pub quote: usize,
    pub level: usize,
    pub marker: Option<Marker>,
    pub text: String,
    /// `(byte length, flags)` covering `text`.
    pub runs: Vec<(usize, u32)>,
    pub links: Vec<Link>,
    /// Formulas within the text: the placeholder each one covers, and its style.
    pub maths: Vec<(Range<usize>, Rc<Formula>, u32)>,
    /// The part of `text` in each column of a table row.
    pub cells: Vec<Range<usize>>,
    /// Images shown under the text.
    pub pictures: Vec<Picture>,
    /// A block formula shown under the line.
    pub display: Option<Rc<Formula>>,
    to_source: Vec<usize>,
    to_shown: Vec<usize>,
}

impl Line {
    pub fn to_source(&self, shown: usize) -> usize {
        self.to_source[shown.min(self.to_source.len() - 1)]
    }

    pub fn to_shown(&self, source: usize) -> usize {
        self.to_shown[source.min(self.to_shown.len() - 1)]
    }

    /// First source offset that is part of the displayed text.
    pub fn content_start(&self) -> usize {
        self.to_source[0]
    }
}

pub fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect()
}

fn fence(line: &str) -> Option<(char, usize)> {
    let line = line.trim_start();
    let c = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let n = line.chars().take_while(|x| *x == c).count();
    (n >= 3 && !(c == '`' && line[n..].contains('`'))).then_some((c, n))
}

fn is_table_rule(line: &str) -> bool {
    line.contains('-') && line.contains('|') && line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

/// Column alignments read from a table's separator row.
pub fn alignments(rule: &str) -> Vec<Align> {
    slots(rule)
        .into_iter()
        .map(|slot| {
            let cell = rule[slot].trim();
            match (cell.starts_with(':'), cell.len() > 1 && cell.ends_with(':')) {
                (true, true) => Align::Center,
                (false, true) => Align::Right,
                _ => Align::Left,
            }
        })
        .collect()
}

/// Source ranges between the pipes of a table row, one per cell, padding included.
pub fn slots(line: &str) -> Vec<Range<usize>> {
    let mut edges = Vec::new();
    let (mut escaped, mut link) = (false, false);
    for (i, b) in line.bytes().enumerate() {
        match b {
            b'\\' if !escaped => {
                escaped = true;
                continue;
            }
            b'[' if line[i..].starts_with("[[") => link = line[i..].contains("]]"),
            b']' => link = false,
            b'|' if !escaped && !link => edges.push(i),
            _ => {}
        }
        escaped = false;
    }
    let mut start = 0;
    let mut out = Vec::new();
    for edge in edges.into_iter().chain([line.len()]) {
        let outer = (start == 0 || edge == line.len()) && line[start..edge].trim().is_empty();
        if !outer {
            out.push(start..edge);
        }
        start = edge + 1;
    }
    out
}

/// The text of a cell without its padding. In an empty cell, where text would go.
pub fn trim_cell(line: &str, slot: &Range<usize>) -> Range<usize> {
    let raw = &line[slot.clone()];
    if raw.trim().is_empty() {
        let at = (slot.start + raw.starts_with(' ') as usize).min(slot.end);
        return at..at;
    }
    let start = slot.start + raw.len() - raw.trim_start().len();
    start..start + raw.trim().len()
}

pub fn contexts(text: &str) -> Vec<Context> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<Context> = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let mut end = i + 1;
        let block = if i == 0
            && line == "---"
            && let Some(close) = lines[1..].iter().position(|l| *l == "---")
        {
            end = close + 2;
            Block::Front
        } else if let Some((tex, last)) = math_block(&lines, i) {
            end = last + 1;
            Block::Math { tex: tex.into() }
        } else if let Some((c, n)) = fence(line) {
            while end < lines.len() {
                end += 1;
                let l = lines[end - 1].trim();
                if l.len() >= n && l.chars().all(|x| x == c) {
                    break;
                }
            }
            let lang = line.trim_start().trim_start_matches(c).split_whitespace().next();
            Block::Code { lang: lang.unwrap_or("").into() }
        } else if lines.get(i + 1).is_some_and(|l| is_table_rule(l)) && line.contains('|') && !slots(line).is_empty() {
            while end < lines.len() && lines[end].contains('|') {
                end += 1;
            }
            Block::Table { columns: slots(line).len() }
        } else if line.trim_start().starts_with('>') {
            while end < lines.len() && lines[end].trim_start().starts_with('>') {
                end += 1;
            }
            Block::Quote { callout: callout(line).map(|(kind, _)| kind.to_lowercase().into()) }
        } else {
            Block::Normal
        };
        for _ in i..end {
            out.push(Context { block: block.clone(), group: i..end });
        }
        i = end;
    }
    out
}

/// The formula of a `$$` block starting at line `i`, and its last line.
fn math_block(lines: &[&str], i: usize) -> Option<(String, usize)> {
    let first = lines[i].trim().strip_prefix("$$")?;
    if let Some(at) = first.find("$$") {
        return (at + 2 == first.len() && at > 0).then(|| (first[..at].to_string(), i));
    }
    let mut tex = first.to_string();
    for (n, line) in lines.iter().enumerate().skip(i + 1).take(200) {
        tex.push('\n');
        if let Some(at) = line.find("$$") {
            tex.push_str(&line[..at]);
            return line[at + 2..].trim().is_empty().then_some((tex, n));
        }
        tex.push_str(line);
    }
    None
}

/// `> [!kind] Title` gives the kind and where the title starts.
fn callout(line: &str) -> Option<(&str, usize)> {
    let at = line.find('>')? + 1;
    let at = at + line[at..].len() - line[at..].trim_start().len();
    let rest = line[at..].strip_prefix("[!")?;
    let len = rest.find(']')?;
    let after = &rest[len + 1..];
    let title = after.trim_start_matches(['+', '-']).trim_start();
    Some((&rest[..len], line.len() - title.len()))
}

/// Outline entries: `(line, level, title)`.
pub fn headings(text: &str) -> Vec<(usize, usize, String)> {
    text.split('\n')
        .zip(contexts(text))
        .enumerate()
        .filter(|(_, (_, c))| c.block == Block::Normal)
        .filter_map(|(i, (line, _))| {
            let level = heading(line)?;
            let mut b = Builder::new(line, None);
            b.raw_math = true;
            b.inline(level + 1..line.trim_end().len().max(level + 1), 0, &|_| true);
            Some((i, level, b.text.trim().to_string()))
        })
        .collect()
}

/// The tags in a line of text, without their `#`.
pub(crate) fn line_tags(line: &str) -> Vec<String> {
    let mut b = Builder::new(line, None);
    b.raw_math = true;
    b.inline(0..line.len(), 0, &|_| true);
    let tags = b.links.into_iter().filter_map(|link| match link.target {
        Target::Tag(tag) => Some(tag.trim_start_matches('#').to_string()),
        _ => None,
    });
    tags.collect()
}

pub(crate) fn heading(line: &str) -> Option<usize> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    ((1..=6).contains(&level) && line.as_bytes().get(level) == Some(&b' ')).then_some(level)
}

/// Length of a list marker (with its trailing space) at the start of `s`.
pub(crate) fn list_marker(s: &str) -> Option<(Marker, usize)> {
    let b = s.as_bytes();
    if matches!(b.first(), Some(b'-' | b'*' | b'+')) && b.get(1) == Some(&b' ') {
        if b.get(2) == Some(&b'[') && b.get(4) == Some(&b']') && b.get(5) == Some(&b' ') {
            return Some((Marker::Task(b[3] != b' ', 3), 6));
        }
        return Some((Marker::Bullet, 2));
    }
    let n = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if (1..=9).contains(&n) && matches!(b.get(n), Some(b'.' | b')')) && b.get(n + 1) == Some(&b' ') {
        return Some((Marker::Number(s[..n + 1].to_string()), n + 2));
    }
    None
}

/// What pressing Enter at the end of `line` should repeat: the prefix for the new
/// line, and whether the current item is empty (Enter then ends the list).
pub fn continuation(line: &str) -> Option<(String, bool)> {
    let indent = line.len() - line.trim_start().len();
    let rest = &line[indent..];
    if let Some((marker, len)) = list_marker(rest) {
        let next = match marker {
            Marker::Bullet => rest[..2].to_string(),
            Marker::Task(..) => format!("{} [ ] ", &rest[..1]),
            Marker::Number(n) => {
                let (num, dot) = n.split_at(n.len() - 1);
                format!("{}{dot} ", num.parse::<u32>().unwrap_or(0) + 1)
            }
        };
        return Some((format!("{}{next}", &line[..indent]), rest[len..].trim().is_empty()));
    }
    let quote = rest.starts_with('>').then(|| rest.trim_start_matches(['>', ' ']))?;
    Some((line[..line.len() - quote.len()].to_string(), quote.is_empty()))
}

/// Whether a link target is an image or drawing of the vault.
fn is_picture(target: &str) -> bool {
    let ext = target.rsplit('.').next().unwrap_or("").to_lowercase();
    !target.contains("://") && (crate::vault::PICTURES.contains(&ext.as_str()) || ext == crate::vault::DRAWING)
}

/// An `![[embed]]` or `![label](address)`.
struct Embed {
    len: usize,
    label: Range<usize>,
    target: String,
    /// The target as it is written.
    address: Range<usize>,
    size: Option<(f32, Option<f32>)>,
}

/// A link in a text: all of it, just its address, and whether it is a wikilink.
pub struct Address {
    pub link: Range<usize>,
    pub address: Range<usize>,
    pub wikilink: bool,
}

/// Every `[[link]]` and `[label](address)`, embedded or not.
pub fn addresses(text: &str) -> Vec<Address> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(open) = text[at..].find('[') {
        let start = at + open;
        let line = text[start..].split('\n').next().unwrap_or("");
        match bracket(line) {
            Some(link) => {
                let embedded = text[..start].ends_with('!');
                found.push(Address {
                    link: start - embedded as usize..start + link.len,
                    address: start + link.address.start..start + link.address.end,
                    wikilink: line.starts_with("[["),
                });
                at = start + link.len;
            }
            None => at = start + 1,
        }
    }
    found
}

/// The embed that `s` starts with.
fn embed(s: &str) -> Option<Embed> {
    let link = bracket(s.strip_prefix('!')?)?;
    let after = |range: Range<usize>| range.start + 1..range.end + 1;
    Some(Embed { len: link.len + 1, label: after(link.label), address: after(link.address), ..link })
}

/// The link that `s` starts with.
fn bracket(s: &str) -> Option<Embed> {
    let within = |part: &str| {
        let start = part.as_ptr() as usize - s.as_ptr() as usize;
        start..start + part.len()
    };
    let size = |label: &str| {
        let label = label.trim();
        let (w, h) = label.split_once('x').map_or((label, None), |(w, h)| (w, Some(h)));
        let number = |n: &str| n.parse::<u16>().ok().filter(|n| *n > 0).map(f32::from);
        Some((number(w)?, h.and_then(number)))
    };
    if let Some(inner) = s.strip_prefix("[[") {
        let len = inner.find("]]").filter(|len| *len > 0)?;
        let mut parts = inner[..len].split('|');
        let target = parts.next()?.split('#').next()?.trim();
        let target = target.strip_suffix('\\').unwrap_or(target);
        if target.is_empty() {
            return None;
        }
        return Some(Embed {
            len: len + 4,
            label: 2..2 + len,
            target: target.to_string(),
            address: within(target),
            size: parts.next_back().and_then(size),
        });
    }
    let mid = s.strip_prefix('[')?.find("](")? + 1;
    let label = &s[1..mid];
    if label.contains('[') {
        return None;
    }
    let start = mid + 2;
    let rest = &s[start..];
    let mut depth = 0;
    let end = rest.char_indices().find_map(|(i, c)| {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(i),
            ')' => depth -= 1,
            _ => {}
        }
        None
    });
    // Brackets that do not pair up belong to the text around the link.
    let end = end.or_else(|| rest.find(')')).filter(|end| *end > 0)?;
    let address = rest[..end].split(" \"").next()?.trim();
    let address = address.strip_prefix('<').and_then(|a| a.strip_suffix('>')).unwrap_or(address);
    Some(Embed {
        len: start + end + 1,
        label: if label.is_empty() { start..start + end } else { 1..mid },
        target: address.to_string(),
        address: within(address),
        size: label.rsplit_once('|').and_then(|(_, label)| size(label)),
    })
}

/// `selection` is the caret or selection in line offsets; Markdown it touches is shown
/// raw. `group_active` says whether it is anywhere in the enclosing block.
pub fn parse(
    src: &str,
    index: usize,
    ctx: &Context,
    selection: Option<Range<usize>>,
    group_active: bool,
    exists: &dyn Fn(&str) -> bool,
) -> Line {
    let mut b = Builder::new(src, selection.clone());
    let mut line_kind = Kind::Text;
    let (mut quote, mut level, mut marker) = (0, 0, None);
    let end = src.len();
    match &ctx.block {
        Block::Front => {
            line_kind = Kind::Front;
            let edge = index == ctx.group.start || index + 1 == ctx.group.end;
            if edge {
                line_kind = Kind::Fence;
                if group_active {
                    b.emit(0..end, SYNTAX | MONO);
                }
            } else if let Some(colon) = src.find(':').filter(|_| !src.starts_with([' ', '-'])) {
                b.emit(0..colon + 1, MUTED);
                b.emit(colon + 1..end, 0);
            } else {
                b.emit(0..end, 0);
            }
        }
        Block::Code { lang } => {
            let closes = index + 1 == ctx.group.end && index > ctx.group.start && fence(src).is_some();
            if index == ctx.group.start || closes {
                line_kind = Kind::Fence;
                if group_active {
                    b.emit(0..end, SYNTAX | MONO);
                }
            } else {
                line_kind = Kind::Code;
                b.code(lang);
            }
        }
        Block::Math { tex } => {
            line_kind = Kind::Math;
            let formula = Formula::new(tex, true);
            if group_active || formula.is_none() {
                b.emit(0..end, if formula.is_none() { MONO | ERROR } else { MONO });
            }
            let home = if group_active { ctx.group.end - 1 } else { ctx.group.start };
            b.display = formula.filter(|_| index == home);
        }
        Block::Table { .. } if group_active => {
            b.inline(0..end, MONO, exists);
        }
        Block::Table { columns } => {
            let row = index - ctx.group.start;
            if row == 1 {
                line_kind = Kind::TableRule;
            } else {
                line_kind = Kind::TableRow { header: row == 0 };
                b.show_pictures = true;
                let slots = slots(src);
                let caret = selection.as_ref().filter(|s| s.is_empty()).map(|s| s.start);
                for column in 0..*columns {
                    b.current_column = Some(column);
                    let mut cell = slots.get(column).map_or(end..end, |slot| trim_cell(src, slot));
                    // Show the spaces being typed at the end of a cell.
                    if let (Some(slot), Some(caret)) = (slots.get(column), caret)
                        && slot.start <= caret
                        && caret <= slot.end
                    {
                        cell.end = cell.end.max(caret);
                    }
                    let start = b.text.len();
                    b.inline(cell.clone(), if row == 0 { BOLD } else { 0 }, exists);
                    b.cells.push(start..b.text.len());
                    // Keeps neighbouring cells from being shaped as one word.
                    b.insert(" ", cell.end, 0);
                }
                b.current_column = None;
            }
        }
        Block::Normal | Block::Quote { .. } => {
            b.show_pictures = true;
            let mut at = 0;
            while let Some(gt) = src[at..].find('>').filter(|i| src[at..at + i].trim().is_empty()) {
                at += gt + 1;
                quote += 1;
            }
            if quote > 0 {
                at += src[at..].starts_with(' ') as usize;
            }
            // Raw prefixes only show while the caret is inside them.
            let inside = |r: &Range<usize>| {
                selection.as_ref().is_some_and(|s| s.start < r.end && s.end >= r.start)
            };
            if quote > 0 && inside(&(0..at)) {
                b.emit(0..at, SYNTAX);
            }
            let title = (quote > 0 && index == ctx.group.start).then(|| callout(src)).flatten();
            let body = &src[at..];
            let indent = body.len() - body.trim_start().len();
            if let Some((kind, start)) = title {
                if inside(&(0..start)) || selection.as_ref().is_some_and(|s| s.start == start && start == end) {
                    b.emit(at..start, SYNTAX);
                } else if start == end {
                    let mut name = kind.to_lowercase();
                    if let Some(first) = name.get_mut(0..1) {
                        first.make_ascii_uppercase();
                    }
                    b.insert(&name, end, BOLD);
                }
                b.inline(start..end, BOLD, exists);
            } else if let Some(depth) = heading(body) {
                line_kind = Kind::Heading(depth);
                let start = at + depth + 1;
                if selection.as_ref().is_some_and(|s| s.end >= at) {
                    b.emit(at..start, SYNTAX | BOLD);
                }
                b.inline(start..end, BOLD, exists);
            } else if quote == 0 && {
                let bare: String = src.split_whitespace().collect();
                bare.len() >= 3 && ["-", "*", "_"].iter().any(|c| bare.trim_matches(|x| c.contains(x)).is_empty())
            } {
                if selection.is_some() {
                    b.emit(0..end, SYNTAX);
                } else {
                    line_kind = Kind::Rule;
                }
            } else if let Some((mut m, len)) = list_marker(&body[indent..]) {
                let start = at + indent + len;
                let columns: usize = body[..indent].chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
                level = columns.div_ceil(4).max(columns / 2 * (columns < 4) as usize);
                let mut done = false;
                if let Marker::Task(ticked, offset) = &mut m {
                    *offset += at + indent;
                    done = *ticked;
                }
                if inside(&(at..start)) {
                    b.emit(at..start, SYNTAX);
                } else {
                    marker = Some(m);
                }
                b.inline(start..end, if done { STRIKE | MUTED } else { 0 }, exists);
            } else {
                b.inline(at..end, 0, exists);
            }
        }
    }
    b.finish(line_kind, quote, level, marker)
}

/// Unstyled text, for single-line fields.
pub fn plain(src: &str) -> Line {
    let mut b = Builder::new(src, None);
    b.emit(0..src.len(), 0);
    b.finish(Kind::Text, 0, 0, None)
}

struct Builder<'a> {
    src: &'a str,
    selection: Option<Range<usize>>,
    text: String,
    flags: Vec<u32>,
    to_source: Vec<usize>,
    links: Vec<Link>,
    maths: Vec<(Range<usize>, Rc<Formula>, u32)>,
    cells: Vec<Range<usize>>,
    pictures: Vec<Picture>,
    /// Images can be shown; otherwise they are links.
    show_pictures: bool,
    /// Table column currently being parsed.
    current_column: Option<usize>,
    display: Option<Rc<Formula>>,
    /// Show formulas as their LaTeX, where nothing can draw them.
    raw_math: bool,
}

impl<'a> Builder<'a> {
    fn new(src: &'a str, selection: Option<Range<usize>>) -> Self {
        Builder {
            src,
            selection,
            text: String::new(),
            flags: vec![],
            to_source: vec![],
            links: vec![],
            maths: vec![],
            cells: vec![],
            pictures: vec![],
            show_pictures: false,
            current_column: None,
            display: None,
            raw_math: false,
        }
    }

    fn emit(&mut self, range: Range<usize>, flags: u32) {
        for (i, c) in self.src[range.clone()].char_indices() {
            let i = range.start + i;
            if c == '\t' {
                self.insert("    ", i, flags);
            } else {
                self.text.push(c);
                for n in 0..c.len_utf8() {
                    self.flags.push(flags);
                    self.to_source.push(if n == 0 { i } else { i + c.len_utf8() });
                }
            }
        }
    }

    /// Displayed text that is not in the source; clicks on it land at `at`.
    fn insert(&mut self, text: &str, at: usize, flags: u32) {
        self.text.push_str(text);
        self.flags.extend(text.bytes().map(|_| flags));
        self.to_source.extend(text.bytes().map(|_| at));
    }

    fn touched(&self, token: &Range<usize>) -> bool {
        self.selection.as_ref().is_some_and(|s| s.start <= token.end && s.end >= token.start)
    }

    /// `open` + `inner` + `close`, with the delimiters hidden unless touched.
    fn wrapped(&mut self, inner: Range<usize>, width: usize, flags: u32, add: u32, exists: &dyn Fn(&str) -> bool) {
        let token = inner.start - width..inner.end + width;
        let shown = self.touched(&token);
        if shown {
            self.emit(token.start..inner.start, flags | SYNTAX);
        }
        if add == CODE {
            self.emit(inner.clone(), flags | CODE);
        } else {
            self.inline(inner.clone(), flags | add, exists);
        }
        if shown {
            self.emit(inner.end..token.end, flags | SYNTAX);
        }
    }

    fn link(&mut self, token: Range<usize>, label: Range<usize>, flags: u32, target: Target) {
        let revealed = self.touched(&token);
        if revealed {
            self.emit(token.start..label.start, flags | SYNTAX);
        }
        let start = self.text.len();
        self.emit(label.clone(), flags);
        let shown = start..self.text.len();
        if revealed {
            self.emit(label.end..token.end, flags | SYNTAX);
        }
        self.links.push(Link { shown, target, revealed });
    }

    /// `$tex$`, or `$$tex$$` when `width` is 2.
    fn math(&mut self, inner: Range<usize>, width: usize, flags: u32) {
        let token = inner.start - width..inner.end + width;
        let formula = Formula::new(&self.src[inner.clone()], width == 2);
        if self.raw_math {
            self.emit(inner, flags);
        } else if self.touched(&token) || formula.is_none() {
            let look = if formula.is_none() { ERROR } else { 0 };
            self.emit(token.start..inner.start, flags | MONO | SYNTAX);
            self.emit(inner.clone(), flags | MONO | look);
            self.emit(inner.end..token.end, flags | MONO | SYNTAX);
        } else if let Some(formula) = formula {
            let start = self.text.len();
            self.insert(&formula.placeholder(flags & MONO != 0), token.start, flags & MONO | MATH);
            self.maths.push((start..self.text.len(), formula, flags));
        }
    }

    fn inline(&mut self, range: Range<usize>, flags: u32, exists: &dyn Fn(&str) -> bool) {
        let src = self.src;
        let end = range.end;
        let mut at = range.start;
        let mut plain = at;
        while at < end {
            let rest = &src[at..end];
            let previous = src[..at].chars().next_back();
            let c = rest.chars().next().unwrap();
            // Each arm yields the end of the token it consumed.
            let token: Option<usize> = match c {
                '\\' if rest[1..].starts_with(|c: char| c.is_ascii_punctuation()) => {
                    self.emit(plain..at, flags);
                    if self.touched(&(at..at + 2)) {
                        self.emit(at..at + 1, flags | SYNTAX);
                    }
                    self.emit(at + 1..at + 2, flags);
                    Some(at + 2)
                }
                '`' => {
                    let n = rest.bytes().take_while(|b| *b == b'`').count();
                    rest[n..].find(&rest[..n]).filter(|len| *len > 0).map(|len| {
                        self.emit(plain..at, flags);
                        self.wrapped(at + n..at + n + len, n, flags, CODE, exists);
                        at + n + len + n
                    })
                }
                '!' if let Some(found) = embed(rest)
                    && (!rest.starts_with("![[") || self.show_pictures && is_picture(&found.target)) =>
                {
                    self.emit(plain..at, flags);
                    let token = at..at + found.len;
                    if self.show_pictures && is_picture(&found.target) {
                        if self.touched(&token) {
                            self.emit(token.clone(), flags | SYNTAX);
                        }
                        self.pictures.push(Picture {
                            target: found.target,
                            size: found.size,
                            column: self.current_column,
                        });
                    } else {
                        let label = at + found.label.start..at + found.label.end;
                        let web = found.target.contains("://");
                        let target = if web { Target::Url(found.target) } else { Target::Note(found.target) };
                        self.link(token.clone(), label, flags | LINK, target);
                    }
                    Some(token.end)
                }
                '!' | '[' if rest.trim_start_matches('!').starts_with("[[") && !rest.starts_with("!!") => {
                    let open = at + rest.find("[[").unwrap() + 2;
                    src[open..end].find("]]").filter(|len| *len > 0).map(|len| {
                        self.emit(plain..at, flags);
                        let inner = &src[open..open + len];
                        let (name, label) = match inner.split_once('|') {
                            Some((name, label)) if !label.is_empty() => {
                                (name, open + len - label.len()..open + len)
                            }
                            _ => (inner, open..open + len),
                        };
                        // Within tables the pipe of a link is escaped.
                        let name = name.strip_suffix('\\').unwrap_or(name);
                        let found = name.starts_with('#') || exists(name);
                        let look = LINK | if found { 0 } else { MISSING };
                        let done = open + len + 2;
                        self.link(at..done, label, flags | look, Target::Note(name.to_string()));
                        done
                    })
                }
                '[' => rest.find("](").and_then(|mid| {
                    let url = at + mid + 2;
                    let len = src[url..end].find(')').filter(|_| mid > 1 && !rest[1..mid].contains('['))?;
                    self.emit(plain..at, flags);
                    let address = &src[url..url + len];
                    let target = if address.contains("://") || address.starts_with("mailto:") {
                        Target::Url(address.to_string())
                    } else {
                        Target::Note(address.replace("%20", " "))
                    };
                    self.link(at..url + len + 1, at + 1..at + mid, flags | LINK, target);
                    Some(url + len + 1)
                }),
                '*' | '_' | '~' | '=' => {
                    let double = rest[1..].starts_with(c);
                    let width = 1 + double as usize;
                    let add = match (c, double) {
                        ('*' | '_', true) => BOLD,
                        ('*' | '_', false) => ITALIC,
                        ('~', true) => STRIKE,
                        ('=', true) => MARK,
                        _ => 0,
                    };
                    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                    let opens = add != 0
                        && !(c == '_' && word(previous))
                        && rest[width..].starts_with(|c: char| !c.is_whitespace());
                    let close = opens.then(|| closing(&rest[width..], c, width)).flatten();
                    close.filter(|len| !(c == '_' && word(rest[width + len + width..].chars().next()))).map(|len| {
                        self.emit(plain..at, flags);
                        self.wrapped(at + width..at + width + len, width, flags, add, exists);
                        at + width + len + width
                    })
                }
                '$' => {
                    let width = 1 + rest[1..].starts_with('$') as usize;
                    math_end(&rest[width..], width).map(|len| {
                        self.emit(plain..at, flags);
                        self.math(at + width..at + width + len, width, flags);
                        at + width + len + width
                    })
                }
                '#' if previous.is_none_or(char::is_whitespace) => {
                    let ok = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '/');
                    let len = rest[1..].find(|c| !ok(c)).unwrap_or(rest.len() - 1);
                    let name = &rest[1..1 + len];
                    name.contains(|c: char| !c.is_ascii_digit()).then(|| {
                        self.emit(plain..at, flags);
                        let shown = self.text.len();
                        self.emit(at..at + 1 + len, flags | TAG);
                        let revealed = self.touched(&(at..at + 1 + len));
                        let shown = shown..self.text.len();
                        self.links.push(Link { shown, target: Target::Tag(format!("#{name}")), revealed });
                        at + 1 + len
                    })
                }
                'h' if (rest.starts_with("https://") || rest.starts_with("http://"))
                    && !previous.is_some_and(char::is_alphanumeric) =>
                {
                    let len = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | ')' | '"'));
                    let url = rest[..len.unwrap_or(rest.len())].trim_end_matches(['.', ',', ';', ':']);
                    self.emit(plain..at, flags);
                    let token = at..at + url.len();
                    self.link(token.clone(), token.clone(), flags | LINK, Target::Url(url.to_string()));
                    Some(token.end)
                }
                _ => None,
            };
            match token {
                Some(next) => {
                    at = next;
                    plain = next;
                }
                None => at += c.len_utf8(),
            }
        }
        self.emit(plain.min(end)..end, flags);
    }

    /// A deliberately small highlighter: comments, strings, numbers, common keywords.
    fn code(&mut self, lang: &str) {
        const KEYWORDS: &[&str] = &[
            "as", "async", "await", "break", "case", "class", "const", "continue", "def", "do", "elif", "else",
            "enum", "export", "extends", "false", "False", "fn", "for", "from", "func", "function", "if", "impl",
            "import", "in", "interface", "let", "loop", "match", "mod", "mut", "new", "nil", "None", "not", "null",
            "package", "pub", "return", "self", "static", "struct", "super", "switch", "this", "throw", "trait",
            "true", "True", "try", "type", "use", "var", "where", "while", "with", "yield",
        ];
        let src = self.src;
        let plain = matches!(lang, "" | "text" | "txt" | "md" | "markdown");
        let comment = match lang {
            "py" | "python" | "sh" | "bash" | "zsh" | "toml" | "yaml" | "yml" | "rb" | "ruby" => "#",
            "sql" | "lua" | "hs" | "haskell" => "--",
            _ => "//",
        };
        let mut at = 0;
        while at < src.len() {
            let rest = &src[at..];
            let c = rest.chars().next().unwrap();
            let word = |c: char| c.is_alphanumeric() || c == '_';
            let (len, look) = if plain {
                (rest.len(), 0)
            } else if rest.starts_with(comment) {
                (rest.len(), COMMENT)
            } else if matches!(c, '"' | '`') {
                let close = rest[1..].match_indices(c).find(|(i, _)| !rest[1..1 + i].ends_with('\\'));
                (close.map_or(rest.len(), |(i, _)| i + 2), STRING)
            } else if word(c) {
                let len = rest.find(|c| !word(c)).unwrap_or(rest.len());
                let look = if c.is_ascii_digit() {
                    NUMBER
                } else if KEYWORDS.contains(&&rest[..len]) {
                    KEYWORD
                } else {
                    0
                };
                (len, look)
            } else {
                (c.len_utf8(), 0)
            };
            self.emit(at..at + len, MONO | look);
            at += len;
        }
    }

    fn finish(mut self, kind: Kind, quote: usize, level: usize, marker: Option<Marker>) -> Line {
        self.to_source.push(self.src.len());
        // Hidden source offsets map to the next visible position.
        let mut to_shown = vec![usize::MAX; self.src.len() + 1];
        for (shown, source) in self.to_source.iter().enumerate().rev() {
            if self.text.is_char_boundary(shown) {
                to_shown[*source] = shown;
            }
        }
        for i in (0..self.src.len()).rev() {
            if to_shown[i] == usize::MAX {
                to_shown[i] = to_shown[i + 1];
            }
        }
        let mut runs: Vec<(usize, u32)> = Vec::new();
        for flags in &self.flags {
            match runs.last_mut() {
                Some((len, f)) if f == flags => *len += 1,
                _ => runs.push((1, *flags)),
            }
        }
        Line {
            kind,
            quote,
            level,
            marker,
            text: self.text,
            runs,
            links: self.links,
            maths: self.maths,
            cells: self.cells,
            pictures: self.pictures,
            display: self.display,
            to_source: self.to_source,
            to_shown,
        }
    }
}

/// Length of the formula that `s` starts with. A single `$` only counts when it hugs
/// its content, so prices like "$5 and $10" stay text.
fn math_end(s: &str, width: usize) -> Option<usize> {
    if width == 2 {
        return s.find("$$").filter(|len| !s[..*len].trim().is_empty());
    }
    if s.starts_with(char::is_whitespace) {
        return None;
    }
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        match c {
            '$' if !escaped => {
                let fits = i > 0
                    && !s[..i].ends_with(char::is_whitespace)
                    && !s[i + 1..].starts_with(|c: char| c.is_ascii_digit());
                return fits.then_some(i);
            }
            _ => escaped = c == '\\' && !escaped,
        }
    }
    None
}

/// Offset in `s` of the delimiter that closes an emphasis run.
fn closing(s: &str, c: char, width: usize) -> Option<usize> {
    let mut at = 0;
    while let Some(i) = s[at..].find(c) {
        let i = at + i;
        let run = s[i..].chars().take_while(|x| *x == c).count();
        let spaced = i == 0 || s[..i].ends_with(char::is_whitespace);
        if !spaced && !s[..i].ends_with('\\') {
            if run == width {
                return Some(i);
            }
            if run > width {
                return Some(i + run - width);
            }
        }
        at = i + run;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_found() {
        let text = "a [[x.png|300]] ![[y z.png]]\n[l](<a b.png>) [o [n](c.png \"t\") ![](d(1).png) [[]] [";
        let found: Vec<_> = addresses(text).into_iter().map(|a| (&text[a.link], &text[a.address], a.wikilink)).collect();
        assert_eq!(found, [
            ("[[x.png|300]]", "x.png", true),
            ("![[y z.png]]", "y z.png", true),
            ("[l](<a b.png>)", "a b.png", false),
            ("[n](c.png \"t\")", "c.png", false),
            ("![](d(1).png)", "d(1).png", false),
        ]);
    }

    fn show(src: &str, selection: Option<Range<usize>>) -> Line {
        let ctx = contexts(src).remove(0);
        parse(src, 0, &ctx, selection, false, &|name| name != "Nope")
    }

    #[test]
    fn hides_syntax_until_touched() {
        let line = show("a **b** [[Note|label]] `x`", None);
        assert_eq!(line.text, "a b label x");
        assert_eq!(line.links[0].target, Target::Note("Note".into()));
        assert_eq!(show("a **b** c", Some(3..3)).text, "a **b** c");
        assert_eq!(show("a **b** c", Some(9..9)).text, "a b c");
        assert_eq!(show("## Hi", None).text, "Hi");
        assert_eq!(show("## Hi", Some(5..5)).text, "## Hi");
        assert_eq!(show("snake_case_name 2 * 3 * 4", None).text, "snake_case_name 2 * 3 * 4");
        assert_eq!(show("***both***", None).text, "both");
    }

    #[test]
    fn offsets_round_trip() {
        for src in ["é **ünï** ==x== [l](http://a.b)", "- [x] done *it*", "\ta\tb", "> [!note] Hey", "# "] {
            for selection in [None, Some(0..0), Some(src.len()..src.len())] {
                let line = show(src, selection);
                assert_eq!(line.runs.iter().map(|r| r.0).sum::<usize>(), line.text.len());
                for (i, _) in src.char_indices() {
                    let shown = line.to_shown(i);
                    assert!(line.text.is_char_boundary(shown), "{src} {i}");
                    assert!(src.is_char_boundary(line.to_source(shown)));
                }
            }
        }
    }

    #[test]
    fn table_cells_are_found() {
        let cells = |src: &str| slots(src).iter().map(|s| src[trim_cell(src, s)].to_string()).collect::<Vec<_>>();
        assert_eq!(cells(r"| a \| b | [[x|y]] |  |"), [r"a \| b", "[[x|y]]", ""]);
        assert_eq!(cells("a | b"), ["a", "b"]);
        assert_eq!(cells("| [[a | b |"), ["[[a", "b"]);
        assert_eq!(trim_cell("|    |", &(1..5)), 2..2);
        assert_eq!(trim_cell("||", &(1..1)), 1..1);
        assert_eq!(contexts("|\n|-")[0].block, Block::Normal);
    }

    #[test]
    fn table_alignment_and_cell_images() {
        assert_eq!(
            alignments("| --- | :--- | :---: | ---: | : |"),
            [Align::Left, Align::Left, Align::Center, Align::Right, Align::Left]
        );
        let text = "| Img | Both | Right |\n| :--- | :---: | ---: |\n| ![[pic.png\\|120]] | hi ![alt\\|80x60](sub/a.png) | 42 |";
        let ctx = contexts(text);
        let line_src = text.lines().nth(2).unwrap();
        let line = parse(line_src, 2, &ctx[2], None, false, &|_| true);
        assert_eq!(line.pictures.len(), 2);
        assert_eq!(line.pictures[0].target, "pic.png");
        assert_eq!(line.pictures[0].size, Some((120., None)));
        assert_eq!(line.pictures[0].column, Some(0));
        assert_eq!(line.pictures[1].target, "sub/a.png");
        assert_eq!(line.pictures[1].size, Some((80., Some(60.))));
        assert_eq!(line.pictures[1].column, Some(1));
        assert_eq!(&line.text[line.cells[0].clone()], "");
        assert_eq!(&line.text[line.cells[2].clone()], "42");
    }

    #[test]
    fn images_are_found() {
        let line = show("![Pasted 1|293](../../Files/My%20pic(1).png)![[b.JPG|30x20]] ![](<c d.webp>)", None);
        let found: Vec<_> = line.pictures.iter().map(|p| (p.target.as_str(), p.size)).collect();
        let sizes = [Some((293., None)), Some((30., Some(20.))), None];
        assert_eq!(found, [("../../Files/My%20pic(1).png", sizes[0]), ("b.JPG", sizes[1]), ("c d.webp", sizes[2])]);
        assert_eq!(line.text, " ");
        assert_eq!(show("- see ![](a.png) ok", None).pictures.len(), 1);
        assert_eq!(show("![](a.png)", Some(3..3)).text, "![](a.png)");
        let web = show("![](https://a.b/c.png) and ![x](d.mkv)", None);
        assert_eq!((web.text.as_str(), web.pictures.len(), web.links.len()), ("https://a.b/c.png and x", 0, 2));
        assert_eq!(show("wow! ![not [a](b.png", None).pictures.len(), 0);
    }

    #[test]
    fn math_is_found_and_revealed() {
        let line = show("if $x_1$ and **$T$-periodic**, $5 or $10", None);
        assert_eq!(line.maths.len(), 2);
        assert!(line.text.ends_with("-periodic, $5 or $10"));
        assert_eq!(show("if $x_1$ ok", Some(5..5)).text, "if $x_1$ ok");
        assert_eq!(show(r"bad $\frac{$ ok", None).text, r"bad $\frac{$ ok");
        assert_eq!(show(r"\$5$ `$x$`", None).maths.len(), 0);
        let ctx = contexts("$$a$$\n$$\nx\n+y\n$$\n$$a$$ and $$b$$\n$$\nopen");
        assert_eq!(ctx[0].block, Block::Math { tex: "a".into() });
        assert_eq!(ctx[1].group, 1..5);
        assert_eq!(ctx[5].block, Block::Normal);
        assert_eq!(ctx[6].block, Block::Normal);
        assert_eq!(headings("# On $x^2$")[0].2, "On x^2");
    }

    #[test]
    fn blocks_and_lists() {
        let text = "---\na: b\n---\n```rs\nlet x\n```\n| a | b |\n|---|---|\n| **cc** | d |\n> [!tip] T\n> x";
        let ctx = contexts(text);
        assert_eq!(ctx[1].group, 0..3);
        assert_eq!(ctx[4].block, Block::Code { lang: "rs".into() });
        assert_eq!(ctx[8].block, Block::Table { columns: 2 });
        assert_eq!(ctx[10].block, Block::Quote { callout: Some("tip".into()) });
        assert_eq!(continuation("  3. x"), Some(("  4. ".into(), false)));
        assert_eq!(continuation("- [x] a"), Some(("- [ ] ".into(), false)));
        assert_eq!(continuation("- "), Some(("- ".into(), true)));
        assert_eq!(continuation("plain"), None);
        assert_eq!(headings("# A *b*\n```\n# no\n```\n## C").len(), 2);
    }
}
