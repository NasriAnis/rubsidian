//! Vim keys in notes: modes, motions, operators and what goes with them.
//!
//! Which key does what is in `keys.rs`; here arrive `Act`s, already told apart. The state is
//! `Editor.vim`, and all text changes go through the editor's own `input` and `replace`, so
//! tables stay whole and undo works as usual.
use crate::editor::{Editor, Event, Mode, Move, Op, pasted_images};
use crate::markdown::{self, Block, Target};
use gpui::{prelude::*, *};
use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    NextLine,
    PreviousLine,
    Word(bool),
    WordEnd(bool),
    WordBack(bool),
    WordEndBack,
    LineStart,
    TextStart,
    LineEnd,
    Top,
    Bottom,
    Paragraph,
    ParagraphBack,
    Bracket,
    /// The last `f`, `F`, `t` or `T` once more, the same way or the other.
    Again { turned: bool },
    /// The next or previous place that was searched for.
    Found { turned: bool },
    ViewTop,
    ViewMiddle,
    ViewBottom,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Operator {
    Delete,
    Change,
    Yank,
    Indent,
    Outdent,
    Lower,
    Upper,
    Swap,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Before,
    After,
    TextStart,
    LineEnd,
    Below,
    Above,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scroll {
    HalfDown,
    HalfUp,
    PageDown,
    PageUp,
    LineDown,
    LineUp,
    Middle,
    Top,
    Bottom,
}

/// What keys in the file list do there and nowhere else.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FileAct {
    NewNote,
    NewFolder,
    Rename,
    Delete,
    CopyLink,
    NewTab,
    Beside,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Motion(Motion),
    /// `f`, `F`, `t` and `T`: a character follows.
    Find { back: bool, till: bool },
    Operator(Operator),
    /// An operator with its motion in one key; without a motion, for whole lines.
    Do(Operator, Option<Motion>),
    Insert(Place),
    Visual { lines: bool },
    Paste { before: bool },
    /// A character follows.
    Replace,
    SwapCase,
    /// Only for a selection.
    UpperCase,
    Join,
    Undo,
    Redo,
    Repeat,
    /// The name of a register follows.
    Register,
    Scroll(Scroll),
    /// Searches for the word under the cursor.
    Under { back: bool },
    Follow { new_tab: bool },
    /// Opens the line for commands, or for searching. The workspace does this.
    Prompt(char),
    File(FileAct),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Span {
    /// Up to the place.
    Exclusive,
    /// Including the character there.
    Inclusive,
    Lines,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Want {
    Find { back: bool, till: bool },
    Replace,
    Object { around: bool },
    Register,
}

/// What a command was made of, to do it again.
#[derive(Clone, Debug)]
enum Input {
    Act(Act, Option<usize>),
    Char(char),
    /// Text typed in insert mode.
    Text(String),
}

struct Visual {
    anchor: usize,
    cursor: usize,
    lines: bool,
    /// The selection made from it. If the editor has another one, the mouse was used.
    shown: Range<usize>,
}

struct Inserting {
    start: usize,
    /// How much text comes after it.
    tail: usize,
    count: usize,
}

#[derive(Default)]
pub struct Vim {
    pub on: bool,
    /// Whether what is copied and deleted goes to the clipboard, and pasting takes it from there.
    pub clipboard: bool,
    /// Two characters that leave insert mode when typed quickly.
    pub escape: Option<(char, char)>,
    insert: bool,
    visual: Option<Visual>,
    operator: Option<(Operator, Option<usize>)>,
    wants: Option<(Want, Option<usize>)>,
    register: Option<char>,
    /// The last `f`: the character, back, till.
    sought: Option<(char, bool, bool)>,
    inserting: Option<Inserting>,
    escaping: Option<Instant>,
    current: Vec<Input>,
    last: Vec<Input>,
    /// Whether the command changed the text, for `.`.
    pub(crate) changed: bool,
    unrepeatable: bool,
    repeating: bool,
    /// Changes of one command have the same number and are undone together.
    pub(crate) group: Option<usize>,
}

#[derive(Default, Clone)]
struct Register {
    text: String,
    lines: bool,
}

/// What was searched for.
#[derive(Clone)]
pub struct Search {
    pub query: String,
    /// Only whole words.
    pub whole: bool,
    pub back: bool,
    /// Whether the places are marked in the notes.
    pub lit: bool,
}

/// What all notes have in common.
#[derive(Default)]
pub struct Shared {
    unnamed: Register,
    named: HashMap<char, Register>,
    pub search: Option<Search>,
}

impl Global for Shared {}

// ---- text -----------------------------------------------------------------

/// Spaces, letters and signs are words of their own; with `big`, only spaces divide.
fn class(c: char, big: bool) -> u8 {
    match c {
        c if c.is_whitespace() => 0,
        _ if big => 1,
        c if c.is_alphanumeric() || c == '_' => 1,
        _ => 2,
    }
}

fn next(text: &str, at: usize) -> usize {
    text[at..].graphemes(true).next().map_or(at, |g| at + g.len())
}

fn previous(text: &str, at: usize) -> usize {
    text[..at].graphemes(true).next_back().map_or(0, |g| at - g.len())
}

fn char_at(text: &str, at: usize) -> Option<char> {
    text[at..].chars().next()
}

/// Whether there is an empty line at `at`, which counts as a word.
fn empty_line(text: &str, at: usize) -> bool {
    let end = at == text.len() || text[at..].starts_with('\n');
    end && (at == 0 || text[..at].ends_with('\n'))
}

fn word(text: &str, at: usize, big: bool) -> usize {
    let Some(first) = char_at(text, at).map(|c| class(c, big)) else { return at };
    let mut rest = text[at..].char_indices().map(|(i, c)| (at + i, class(c, big))).peekable();
    while first != 0 && rest.next_if(|(_, c)| *c == first).is_some() {}
    rest.find(|(i, c)| *c != 0 || (*i > at && empty_line(text, *i))).map_or(text.len(), |(i, _)| i)
}

fn word_end(text: &str, at: usize, big: bool) -> usize {
    let from = next(text, at);
    let Some(start) = text[from..].find(|c| class(c, big) != 0) else { return text.len() };
    previous(text, run(text, from + start, big).end)
}

fn word_back(text: &str, at: usize, big: bool) -> usize {
    let mut at = at;
    while let Some(c) = text[..at].chars().next_back() {
        at -= c.len_utf8();
        if class(c, big) != 0 {
            return run(text, at, big).start;
        }
        if empty_line(text, at) {
            return at;
        }
    }
    0
}

fn word_end_back(text: &str, at: usize) -> usize {
    let mut at = match char_at(text, at) {
        Some(c) if class(c, false) != 0 => run(text, at, false).start,
        _ => at,
    };
    while let Some(c) = text[..at].chars().next_back() {
        at -= c.len_utf8();
        if class(c, false) != 0 || empty_line(text, at) {
            return at;
        }
    }
    0
}

/// The characters of one kind around `at`, within its line.
fn run(text: &str, at: usize, big: bool) -> Range<usize> {
    let Some(kind) = char_at(text, at).map(|c| class(c, big)) else { return at..at };
    let same = |c: &char| class(*c, big) == kind && *c != '\n';
    let before: usize = text[..at].chars().rev().take_while(same).map(char::len_utf8).sum();
    let after: usize = text[at..].chars().take_while(same).map(char::len_utf8).sum();
    at - before..at + after
}

/// The bracket that belongs to the one at `at`.
fn partner(text: &str, at: usize) -> Option<usize> {
    const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];
    let c = char_at(text, at)?;
    let (open, close) = PAIRS.into_iter().find(|(a, b)| c == *a || c == *b)?;
    let mut depth = 0;
    let mut meets = |x: char| {
        depth += (x == c) as i32 - (x != c && (x == open || x == close)) as i32;
        depth == 0
    };
    match c == open {
        true => text[at..].char_indices().find(|(_, x)| meets(*x)).map(|(i, _)| at + i),
        false => text[..at + 1].char_indices().rev().find(|(_, x)| meets(*x)).map(|(i, _)| i),
    }
}

/// What is between the brackets around `at`.
fn enclosed(text: &str, at: usize, open: char, close: char, around: bool) -> Option<Range<usize>> {
    let mut depth = 0;
    let start = if char_at(text, at) == Some(open) {
        at
    } else {
        text[..at].char_indices().rev().find(|(_, c)| {
            depth += (*c == close) as i32 - (*c == open) as i32;
            depth < 0
        })?.0
    };
    let mut depth = 0;
    let (end, _) = text[start..].char_indices().find(|(_, c)| {
        depth += (*c == open) as i32 - (*c == close) as i32;
        depth == 0
    })?;
    let end = start + end;
    Some(if around { start..end + close.len_utf8() } else { start + open.len_utf8()..end })
}

/// What is between two `mark`s in a line, at `at` or after it.
fn quoted(line: &str, at: usize, mark: char, around: bool) -> Option<Range<usize>> {
    let marks: Vec<usize> = line.match_indices(mark).map(|(i, _)| i).collect();
    let pair = marks.chunks_exact(2).find(|pair| at <= pair[1])?;
    Some(if around { pair[0]..pair[1] + mark.len_utf8() } else { pair[0] + mark.len_utf8()..pair[1] })
}

/// Everywhere `query` is. Capital letters only matter if there are any in it.
pub fn matches(text: &str, query: &str, whole: bool) -> Vec<Range<usize>> {
    let exact = query.chars().any(char::is_uppercase);
    let same = |a: char, b: char| a == b || !exact && a.to_lowercase().eq(b.to_lowercase());
    let mut found: Vec<Range<usize>> = Vec::new();
    if query.is_empty() {
        return found;
    }
    for (start, _) in text.char_indices() {
        if found.last().is_some_and(|last| start < last.end) {
            continue;
        }
        let mut rest = text[start..].char_indices();
        let mut end = start;
        let fits = query.chars().all(|q| {
            rest.next().is_some_and(|(i, c)| {
                end = start + i + c.len_utf8();
                same(c, q)
            })
        });
        let letter = |c: Option<char>| c.is_some_and(|c| class(c, false) == 1);
        if fits && !(whole && (letter(text[..start].chars().next_back()) || letter(char_at(text, end)))) {
            found.push(start..end);
        }
    }
    found
}

fn swap_case(text: &str) -> String {
    text.chars()
        .flat_map(|c| -> Vec<char> { if c.is_uppercase() { c.to_lowercase().collect() } else { c.to_uppercase().collect() } })
        .collect()
}

fn times(a: Option<usize>, b: Option<usize>) -> Option<usize> {
    (a.is_some() || b.is_some()).then(|| a.unwrap_or(1).saturating_mul(b.unwrap_or(1)).min(9999))
}

/// Room kept between the cursor and the edges of the view; a little more than when revealing it.
const EDGE: Pixels = px(52.);

impl Editor {
    /// Whether keys type text, as they do without Vim keys.
    pub fn vim_typing(&self) -> bool {
        !self.vim.on || self.vim.insert && !self.reading
    }

    /// Whether the next key is a character that belongs to the command.
    pub fn vim_waits(&self) -> bool {
        self.vim.wants.is_some()
    }

    /// Whether a command is half typed.
    pub fn vim_pending(&self) -> bool {
        self.vim.wants.is_some() || self.vim.operator.is_some() || self.vim.register.is_some()
    }

    /// Drops what was half typed, when a command of the window comes instead.
    pub fn vim_cancel(&mut self) {
        (self.vim.wants, self.vim.operator, self.vim.register) = (None, None, None);
        self.vim_finish();
    }

    /// Where searching starts from.
    pub fn vim_place(&self) -> usize {
        let (top, bottom) = self.vim_view();
        let caret = self.caret_bounds(self.vim_cursor());
        let seen = !self.reading || caret.top() >= top && caret.bottom() <= bottom;
        if seen { self.vim_cursor() } else { self.top() }
    }

    pub fn vim_mode(&self) -> &'static str {
        match self.vim_visual() {
            _ if self.reading => "Reading",
            _ if self.vim.insert => "Insert",
            Some(true) => "Visual lines",
            Some(false) => "Visual",
            None => "Normal",
        }
    }

    /// Whether something is selected, and if so whether by lines.
    fn vim_visual(&self) -> Option<bool> {
        match &self.vim.visual {
            Some(visual) if visual.shown == self.selected => Some(visual.lines),
            _ => (!self.selected.is_empty()).then_some(false),
        }
    }

    pub fn vim_setup(&mut self, on: bool, clipboard: bool, escape: &str, cx: &mut Context<Self>) {
        if self.vim.on != on {
            self.vim = Vim { on, ..Default::default() };
        }
        self.vim.clipboard = clipboard;
        let mut chars = escape.chars();
        self.vim.escape = chars.next().zip(chars.next());
        cx.notify();
    }

    /// Where the cursor may be around `at`: a line, or the text of a table cell.
    fn vim_limits(&self, at: usize) -> Range<usize> {
        let line = self.line_of(at);
        self.cell_at(at).map_or(self.starts[line]..self.line_end(line), |cell| cell.text)
    }

    /// The nearest place where the cursor may rest: on a character, not behind the last one.
    fn vim_rest(&self, at: usize) -> usize {
        let at = self.snap(self.boundary(at));
        let limits = self.vim_limits(at);
        if at >= limits.end && limits.end > limits.start { previous(&self.text, limits.end) } else { at }
    }

    /// The character the cursor is on.
    pub(crate) fn vim_cursor(&self) -> usize {
        match &self.vim.visual {
            Some(visual) if visual.shown == self.selected => visual.cursor,
            _ if self.selected.is_empty() || self.reversed => self.vim_rest(self.head()),
            _ => previous(&self.text, self.selected.end),
        }
    }

    /// Whether to paint the cursor as a block, and the characters it covers.
    pub(crate) fn vim_block(&self) -> Option<Range<usize>> {
        if self.vim_typing() || self.reading {
            return None;
        }
        let at = self.vim_cursor();
        let end = next(&self.text, at).min(self.vim_limits(at).end).max(at);
        Some(at..end)
    }

    /// Takes over what the mouse or an ordinary shortcut did since the last key.
    fn vim_sync(&mut self) {
        if self.vim.insert {
            return;
        }
        match &self.vim.visual {
            Some(visual) if visual.shown == self.selected => {}
            _ if self.selected.is_empty() => {
                self.vim.visual = None;
                let at = self.vim_rest(self.head());
                self.selected = at..at;
                self.reversed = false;
            }
            _ => {
                let (start, end) = (self.selected.start, previous(&self.text, self.selected.end));
                let (anchor, cursor) = if self.reversed { (end, start) } else { (start, end) };
                self.vim.visual = Some(Visual { anchor, cursor, lines: false, shown: self.selected.clone() });
                self.vim.unrepeatable = true;
            }
        }
    }

    fn vim_idle(&self) -> bool {
        let vim = &self.vim;
        !vim.insert && vim.operator.is_none() && vim.wants.is_none() && vim.visual.is_none() && vim.register.is_none()
    }

    fn vim_begin(&mut self) {
        if self.vim_idle() {
            self.vim.current.clear();
            (self.vim.changed, self.vim.unrepeatable) = (false, false);
            self.vim.group = Some(self.history.borrow_mut().group());
        }
    }

    /// Remembers a finished command for `.`.
    fn vim_finish(&mut self) {
        if self.vim_idle() && !self.vim.repeating {
            self.vim.group = None;
            if self.vim.changed && !self.vim.unrepeatable {
                self.vim.last = std::mem::take(&mut self.vim.current);
            }
        }
    }

    /// Escape outside of insert mode. Says whether there was something to stop.
    pub fn vim_escape(&mut self, cx: &mut Context<Self>) -> bool {
        self.vim_sync();
        let vim = &mut self.vim;
        let waiting = vim.operator.take().is_some() | vim.wants.take().is_some() | vim.register.take().is_some();
        if vim.visual.is_some() && !waiting {
            self.vim_drop_visual(cx);
        } else if !waiting {
            let Some(search) = cx.default_global::<Shared>().search.as_mut().filter(|s| s.lit) else { return false };
            search.lit = false;
        }
        self.vim_finish();
        cx.notify();
        true
    }

    fn vim_drop_visual(&mut self, cx: &mut Context<Self>) {
        let at = self.vim_cursor();
        self.vim.visual = None;
        self.vim_put(at, cx);
    }

    // ---- insert mode ------------------------------------------------------

    /// A key in insert mode, before it types anything. Says whether that was all there is to it.
    pub fn vim_insert_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let hurried = self.vim.escaping.take().is_some_and(|at| at.elapsed() < Duration::from_millis(800));
        match key {
            "escape" | "ctrl-[" => self.vim_leave_insert(cx),
            "ctrl-w" => self.perform(Op::Erase(Move::WordLeft), window, cx),
            _ => {
                let Some((first, second)) = self.vim.escape else { return false };
                let is = |c: char| key.chars().eq([c]);
                let head = self.head();
                if hurried && is(second) && self.selected.is_empty() && self.text[..head].ends_with(first) {
                    self.replace(head - first.len_utf8()..head, "", false, cx);
                    self.vim_leave_insert(cx);
                    return true;
                }
                self.vim.escaping = is(first).then(Instant::now);
                return false;
            }
        }
        true
    }

    /// Starts insert mode where the cursor is, for a new note.
    pub fn vim_start_insert(&mut self, cx: &mut Context<Self>) {
        if self.vim_typing() {
            return;
        }
        self.vim_begin();
        self.vim.unrepeatable = true;
        self.vim_insert_at(self.head(), 1, cx);
    }

    /// Outside insert mode the cursor cannot be behind the last character. Text added by a command
    /// should be, so this moves it there.
    pub(crate) fn vim_step_behind(&mut self) {
        let limits = self.vim_limits(self.head());
        if !self.vim_typing() && self.selected.is_empty() && next(&self.text, self.head()) == limits.end {
            self.selected = limits.end..limits.end;
        }
    }

    fn vim_insert_at(&mut self, at: usize, count: usize, cx: &mut Context<Self>) {
        self.vim.visual = None;
        self.vim_put_raw(at, cx);
        self.vim.insert = true;
        let start = self.head();
        self.vim.inserting = Some(Inserting { start, tail: self.text.len() - start, count });
    }

    pub fn vim_leave_insert(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.vim.insert) {
            return;
        }
        self.marked = None;
        let head = self.head();
        self.selected = head..head;
        self.reversed = false;
        if let Some(Inserting { start, tail, count }) = self.vim.inserting.take()
            && let Some(end) = self.text.len().checked_sub(tail).filter(|end| (start..=*end).contains(&head))
            && let Some(typed) = self.text.get(start..end).filter(|typed| !typed.is_empty()).map(String::from)
        {
            for _ in 1..count {
                self.input(self.selected.clone(), &typed, false, cx);
            }
            if !self.vim.repeating {
                self.vim.current.push(Input::Text(typed));
            }
        }
        let head = self.head();
        let at = if head > self.vim_limits(head).start { previous(&self.text, head) } else { head };
        self.vim_put(at, cx);
        self.vim_finish();
    }

    // ---- commands ---------------------------------------------------------

    pub fn vim_act(&mut self, act: Act, count: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if self.reading {
            return self.vim_read(act, count, window, cx);
        }
        self.vim_begin();
        self.vim_sync();
        if self.vim_idle() && matches!(act, Act::Undo | Act::Redo | Act::Repeat) {
            self.vim.unrepeatable = true;
        }
        self.vim.current.push(Input::Act(act, count));
        self.vim_carry_out(act, count, window, cx);
        self.vim_finish();
        cx.notify();
    }

    /// The character after `f`, `r` and the like.
    pub fn vim_char(&mut self, c: Option<char>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(c) = c {
            self.vim.current.push(Input::Char(c));
            self.vim_take(c, window, cx);
        } else {
            (self.vim.wants, self.vim.operator, self.vim.register) = (None, None, None);
        }
        self.vim_finish();
        cx.notify();
    }

    fn vim_read(&mut self, act: Act, count: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let to = match act {
            Act::Motion(Motion::Down | Motion::NextLine) => Move::Down,
            Act::Motion(Motion::Up | Motion::PreviousLine) => Move::Up,
            Act::Motion(Motion::Top) => Move::Top,
            Act::Motion(Motion::Bottom) => Move::Bottom,
            Act::Scroll(Scroll::HalfDown | Scroll::PageDown) => Move::PageDown,
            Act::Scroll(Scroll::HalfUp | Scroll::PageUp) => Move::PageUp,
            Act::Scroll(Scroll::LineDown) => Move::Down,
            Act::Scroll(Scroll::LineUp) => Move::Up,
            Act::Motion(Motion::Found { turned }) => return self.vim_found(turned, count.unwrap_or(1), cx),
            Act::Insert(_) => {
                // Goes on where the reader is.
                let (top, bottom) = self.vim_view();
                let caret = self.caret_bounds(self.head());
                if caret.top() < top || caret.bottom() > bottom {
                    let at = self.offset_in_row(self.row_at(top + EDGE), point(px(0.), top + EDGE));
                    self.selected = at..at;
                }
                self.reading = false;
                return self.vim_start_insert(cx);
            }
            _ => return,
        };
        for _ in 0..count.unwrap_or(1).min(999) {
            self.perform(Op::Go(to), window, cx);
        }
    }

    fn vim_carry_out(&mut self, act: Act, count: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let n = count.unwrap_or(1).clamp(1, 9999);
        if let Some((operator, before)) = self.vim.operator {
            let total = times(before, count);
            match act {
                Act::Find { back, till } => return self.vim.wants = Some((Want::Find { back, till }, count)),
                Act::Insert(place @ (Place::Before | Place::After)) => {
                    return self.vim.wants = Some((Want::Object { around: place == Place::After }, None));
                }
                _ => {}
            }
            self.vim.operator = None;
            let doubled = match act {
                Act::Operator(again) => again == operator,
                Act::Undo => operator == Operator::Lower,
                Act::UpperCase => operator == Operator::Upper,
                Act::SwapCase => operator == Operator::Swap,
                _ => false,
            };
            if let Act::Motion(motion) = act {
                self.vim_operate(operator, motion, total, window, cx);
            } else if doubled {
                self.vim_operate_lines(operator, total, cx);
            } else {
                self.vim.register = None;
            }
            return;
        }
        if self.vim.visual.is_some() && self.vim_carry_out_visual(act, n, cx) {
            return;
        }
        let cursor = self.vim_cursor();
        match act {
            Act::Motion(motion) => {
                if let Some((to, _)) = self.vim_target(motion, count, false, window, cx) {
                    self.vim_put(to, cx);
                }
            }
            Act::Find { back, till } => self.vim.wants = Some((Want::Find { back, till }, count)),
            Act::Operator(operator) => self.vim.operator = Some((operator, count)),
            Act::Do(operator, Some(motion)) => self.vim_operate(operator, motion, count, window, cx),
            Act::Do(operator, None) => self.vim_operate_lines(operator, count, cx),
            Act::Insert(place) => self.vim_insert(place, n, window, cx),
            Act::Visual { lines } => {
                self.vim.visual = Some(Visual { anchor: cursor, cursor, lines, shown: 0..0 });
                self.vim_show_visual(cx);
            }
            Act::Paste { before } => self.vim_paste(before, n, window, cx),
            Act::Replace => self.vim.wants = Some((Want::Replace, count)),
            Act::SwapCase => {
                let to = self.vim_right(cursor, n, true);
                self.vim_apply(Operator::Swap, cursor..to, cx);
                self.vim_put(to, cx);
            }
            Act::UpperCase | Act::Prompt(_) | Act::File(_) => {}
            Act::Join => self.vim_join(self.line_of(cursor), n.max(2) - 1, cx),
            Act::Undo | Act::Redo => {
                for _ in 0..n {
                    let Some(at) = self.step_history(act == Act::Undo, cx) else { break };
                    self.vim_put(at, cx);
                }
            }
            Act::Repeat => self.vim_repeat(n, window, cx),
            Act::Register => self.vim.wants = Some((Want::Register, None)),
            Act::Scroll(scroll) => self.vim_scroll(scroll, n, window, cx),
            Act::Under { back } => {
                let line = self.line_of(cursor);
                let rest = self.text[cursor..self.line_end(line)].find(|c| class(c, false) == 1);
                let Some(word) = rest.map(|i| run(&self.text, cursor + i, false)) else { return };
                let query = self.text[word].to_string();
                cx.default_global::<Shared>().search = Some(Search { query, whole: true, back, lit: true });
                self.vim_found(false, n, cx);
            }
            Act::Follow { new_tab } => {
                if let Some(target) = self.vim_link(cursor, window, cx) {
                    cx.emit(Event::Open { target, new_tab });
                }
            }
        }
    }

    /// What an act does to a selection. Says whether it is one that differs there.
    fn vim_carry_out_visual(&mut self, act: Act, n: usize, cx: &mut Context<Self>) -> bool {
        let Some(visual) = &mut self.vim.visual else { return false };
        let (first, last) = (visual.anchor.min(visual.cursor), visual.anchor.max(visual.cursor));
        let (operator, whole) = match act {
            Act::Visual { lines } if lines == visual.lines => {
                self.vim_drop_visual(cx);
                return true;
            }
            Act::Visual { lines } => {
                visual.lines = lines;
                self.vim_show_visual(cx);
                return true;
            }
            Act::Insert(Place::Below | Place::Above) => {
                std::mem::swap(&mut visual.anchor, &mut visual.cursor);
                self.vim_show_visual(cx);
                return true;
            }
            Act::Insert(place @ (Place::Before | Place::After)) => {
                self.vim.wants = Some((Want::Object { around: place == Place::After }, None));
                return true;
            }
            Act::Insert(place) => {
                let selected = self.selected.clone();
                self.vim_insert_at(if place == Place::TextStart { selected.start } else { selected.end }, n, cx);
                return true;
            }
            Act::Paste { before } => {
                self.vim_paste_over(!before, n, cx);
                return true;
            }
            Act::Join => {
                let (first, last) = (self.line_of(first), self.line_of(last));
                self.vim_drop_visual(cx);
                self.vim_join(first, (last - first).max(1), cx);
                return true;
            }
            Act::Operator(operator) => (operator, visual.lines),
            Act::Do(operator, motion) => (operator, visual.lines || !matches!(motion, Some(Motion::Left | Motion::Right))),
            Act::Undo => (Operator::Lower, visual.lines),
            Act::UpperCase => (Operator::Upper, visual.lines),
            Act::SwapCase => (Operator::Swap, visual.lines),
            _ => return false,
        };
        let selected = self.selected.clone();
        self.vim.visual = None;
        self.vim_put(first, cx);
        if whole || matches!(operator, Operator::Indent | Operator::Outdent) {
            for _ in 0..if matches!(operator, Operator::Indent | Operator::Outdent) { n } else { 1 } {
                self.vim_apply_lines(operator, self.line_of(first), self.line_of(last.min(self.text.len())), cx);
            }
        } else {
            self.vim_apply(operator, selected, cx);
        }
        true
    }

    fn vim_take(&mut self, c: char, window: &mut Window, cx: &mut Context<Self>) {
        let Some((want, count)) = self.vim.wants.take() else { return };
        self.vim_sync();
        let cursor = self.vim_cursor();
        match want {
            Want::Register => self.vim.register = Some(c),
            Want::Find { back, till } => {
                self.vim.sought = Some((c, back, till));
                let again = Motion::Again { turned: false };
                match self.vim.operator.take() {
                    Some((operator, before)) => self.vim_operate(operator, again, times(before, count), window, cx),
                    None => {
                        if let Some((to, _)) = self.vim_target(again, count, true, window, cx) {
                            self.vim_put(to, cx);
                        }
                    }
                }
            }
            Want::Replace => {
                let n = count.unwrap_or(1);
                let (range, visual) = match self.vim.visual.take() {
                    Some(visual) => (visual.shown, true),
                    None => (cursor..self.vim_right(cursor, n, true), false),
                };
                let old = self.text[range.clone()].to_string();
                if !visual && old.graphemes(true).count() < n || c.is_control() {
                    return self.vim_put(cursor, cx);
                }
                // One line at a time, and nothing that belongs to a table.
                let new: String = old.graphemes(true).map(|g| if g == "\n" { "\n".into() } else { c.to_string() }).collect();
                if self.cell_at(range.start).is_none_or(|cell| range.end <= cell.text.end) {
                    self.input(range.clone(), &new, false, cx);
                }
                self.vim_put(if visual { range.start } else { range.start + new.len() - c.len_utf8() }, cx);
            }
            Want::Object { around } => {
                let found = self.vim_object(cursor, c, around);
                let operator = self.vim.operator.take();
                let Some((range, lines)) = found else { return self.vim.register = None };
                match operator {
                    Some((operator, _)) if lines => {
                        self.vim_apply_lines(operator, self.line_of(range.start), self.line_of(range.end), cx)
                    }
                    Some((operator, _)) => self.vim_apply(operator, range, cx),
                    None => {
                        if let Some(visual) = &mut self.vim.visual
                            && !range.is_empty()
                        {
                            visual.anchor = range.start;
                            visual.cursor = if lines { range.end } else { previous(&self.text, range.end) };
                            visual.lines = lines;
                            self.vim_show_visual(cx);
                        }
                    }
                }
            }
        }
    }

    fn vim_repeat(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.vim.last.clone();
        self.vim.repeating = true;
        for _ in 0..n.min(999) {
            for input in &last {
                self.vim_sync();
                match input {
                    Input::Act(act, count) => self.vim_carry_out(*act, *count, window, cx),
                    Input::Char(c) => self.vim_take(*c, window, cx),
                    Input::Text(text) => drop(self.input(self.selected.clone(), text, false, cx)),
                }
            }
            self.vim_leave_insert(cx);
        }
        self.vim.repeating = false;
    }

    // ---- moving -----------------------------------------------------------

    /// Moves the cursor, and the selection along with it if there is one.
    fn vim_put(&mut self, at: usize, cx: &mut Context<Self>) {
        let at = self.vim_rest(at);
        if let Some(visual) = &mut self.vim.visual {
            visual.cursor = at;
            return self.vim_show_visual(cx);
        }
        self.vim_put_raw(at, cx);
    }

    fn vim_put_raw(&mut self, at: usize, cx: &mut Context<Self>) {
        self.set_head(at, false, cx);
        self.suggest = None;
    }

    fn vim_show_visual(&mut self, cx: &mut Context<Self>) {
        let Some(visual) = &self.vim.visual else { return };
        let (first, last) = (visual.anchor.min(visual.cursor), visual.anchor.max(visual.cursor));
        let (cursor, reversed) = (visual.cursor, visual.cursor < visual.anchor);
        let range = if visual.lines {
            self.starts[self.line_of(first)]..self.line_end(self.line_of(last))
        } else {
            let most = self.cell_at(last).map_or(self.text.len(), |cell| cell.text.end);
            first..next(&self.text, last).min(most).max(first)
        };
        self.selected = range.clone();
        self.reversed = reversed;
        self.reveal = Some(cursor);
        if let Some(visual) = &mut self.vim.visual {
            visual.shown = range;
        }
        cx.notify();
    }

    /// `n` characters to the right, at most to the end of the line.
    fn vim_right(&self, at: usize, n: usize, stay: bool) -> usize {
        let mut limits = self.vim_limits(at);
        let mut at = at;
        for _ in 0..n {
            let to = next(&self.text, at);
            if to < limits.end || stay {
                at = to.min(limits.end);
            } else if let Some((line, column)) = self.cell_at(at).and_then(|cell| {
                self.next_cell(&cell, true).filter(|(line, _)| *line == cell.line)
            }) {
                limits = self.cell_range(line, column);
                at = limits.start;
            }
        }
        at
    }

    fn vim_left(&self, at: usize, n: usize, stay: bool) -> usize {
        let mut limits = self.vim_limits(at);
        let mut at = at;
        for _ in 0..n {
            if at > limits.start {
                at = previous(&self.text, at);
            } else if let Some((line, column)) = self.cell_at(at).filter(|_| !stay).and_then(|cell| {
                self.next_cell(&cell, false).filter(|(line, _)| *line == cell.line)
            }) {
                limits = self.cell_range(line, column);
                at = self.vim_rest(limits.end);
            }
        }
        at
    }

    /// Goes by words, past the pipes of tables, which are no place for the cursor.
    fn vim_steps(&self, at: usize, n: usize, step: impl Fn(&str, usize) -> usize) -> usize {
        let fits = |at: usize| match self.cell_at(at) {
            Some(cell) => cell.text.contains(&at),
            None => !self.on_table_rule(self.line_of(at)),
        };
        let mut at = at;
        for _ in 0..n {
            let mut to = step(&self.text, at);
            while !fits(to) {
                let further = step(&self.text, to);
                if further == to {
                    return to;
                }
                to = further;
            }
            at = to;
        }
        at
    }

    fn vim_text_start(&self, line: usize) -> usize {
        let parsed = markdown::parse(self.line_text(line), line, &self.contexts[line], None, false, &|_| true);
        let (start, end) = (self.starts[line], self.line_end(line));
        match self.contexts[line].block {
            Block::Normal | Block::Quote { .. } => (start + parsed.content_start()).min(end),
            _ => self.vim_first(line),
        }
    }

    /// The first character of a line that is no space.
    fn vim_first(&self, line: usize) -> usize {
        let text = self.line_text(line);
        self.starts[line] + text.len() - text.trim_start().len()
    }

    /// The part of the document that is in view.
    fn vim_view(&self) -> (Pixels, Pixels) {
        let view = self.scroll.bounds();
        (view.top() - self.bounds.top(), view.bottom() - self.bounds.top())
    }

    fn vim_target(
        &mut self,
        motion: Motion,
        count: Option<usize>,
        operating: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(usize, Span)> {
        let n = count.unwrap_or(1).clamp(1, 9999);
        let cursor = self.vim_cursor();
        let line = self.line_of(cursor);
        let last = self.starts.len() - 1;
        if !matches!(motion, Motion::Up | Motion::Down) {
            self.goal_x = None;
        }
        let limits = self.vim_limits(cursor);
        Some(match motion {
            Motion::Left => (self.vim_left(cursor, n, operating), Span::Exclusive),
            Motion::Right => (self.vim_right(cursor, n, operating || self.vim.visual.is_some()), Span::Exclusive),
            Motion::Up | Motion::Down if operating => {
                let to = if motion == Motion::Up { line.checked_sub(n)? } else { line + n };
                (*self.starts.get(to)?, Span::Lines)
            }
            // By lines as they are on screen: a paragraph is one long line in a note.
            Motion::Up | Motion::Down => {
                let to = if motion == Motion::Up { Move::Up } else { Move::Down };
                let before = (self.selected.clone(), self.reversed);
                let mut at = cursor;
                for _ in 0..n {
                    (self.selected, self.reversed) = (at..at, false);
                    let next = self.target(to, window, cx);
                    // Without a line to go to, the editor goes to the very start or end.
                    if self.caret_bounds(next).top() == self.caret_bounds(at).top() {
                        break;
                    }
                    at = self.vim_rest(next);
                }
                (self.selected, self.reversed) = before;
                (at, Span::Lines)
            }
            Motion::NextLine | Motion::PreviousLine => {
                let to = if motion == Motion::NextLine { line + n } else { line.checked_sub(n)? };
                (self.vim_first(Some(to).filter(|to| *to <= last)?), Span::Lines)
            }
            Motion::Word(big) => (self.vim_steps(cursor, n, |text, at| word(text, at, big)), Span::Exclusive),
            Motion::WordEnd(big) => (self.vim_steps(cursor, n, |text, at| word_end(text, at, big)), Span::Inclusive),
            Motion::WordBack(big) => (self.vim_steps(cursor, n, |text, at| word_back(text, at, big)), Span::Exclusive),
            Motion::WordEndBack => (self.vim_steps(cursor, n, word_end_back), Span::Inclusive),
            Motion::LineStart => (limits.start, Span::Exclusive),
            Motion::TextStart if self.cell_at(cursor).is_some() => (limits.start, Span::Exclusive),
            Motion::TextStart => (self.vim_text_start(line), Span::Exclusive),
            Motion::LineEnd => {
                self.goal_x = Some(px(1e6));
                let to = (line + n - 1).min(last);
                (if to == line { limits.end } else { self.line_end(to) }, Span::Exclusive)
            }
            Motion::Top | Motion::Bottom => {
                let end = if motion == Motion::Top { 0 } else { last };
                (self.vim_first(count.map_or(end, |n| (n.max(1) - 1).min(last))), Span::Lines)
            }
            Motion::Paragraph | Motion::ParagraphBack => {
                let blank = |line: usize| self.line_text(line).trim().is_empty();
                let mut to = line;
                for _ in 0..n {
                    let ahead: &mut dyn Iterator<Item = usize> = match motion {
                        Motion::Paragraph => &mut (to..=last),
                        _ => &mut (0..=to).rev(),
                    };
                    match ahead.skip_while(|line| blank(*line)).find(|line| blank(*line)) {
                        Some(line) => to = line,
                        None if motion == Motion::Paragraph => return Some((self.text.len(), Span::Exclusive)),
                        None => return Some((0, Span::Exclusive)),
                    }
                }
                (self.starts[to], Span::Exclusive)
            }
            Motion::Bracket => {
                let from = self.text[cursor..limits.end.max(cursor)].find(['(', ')', '[', ']', '{', '}'])?;
                (partner(&self.text, cursor + from)?, Span::Inclusive)
            }
            Motion::Again { turned } => {
                let (c, back, till) = self.vim.sought?;
                let back = back != turned;
                let mut at = cursor;
                for i in 0..n {
                    // Right before the character, `t` looks for the one after it.
                    let skip = till && (i > 0 || !operating);
                    at = if back {
                        let from = if skip { previous(&self.text, at).max(limits.start) } else { at };
                        limits.start + self.text[limits.start..from].rfind(c)?
                    } else {
                        let from = next(&self.text, if skip { next(&self.text, at) } else { at }.min(limits.end));
                        if from > limits.end {
                            return None;
                        }
                        from + self.text[from..limits.end].find(c)?
                    };
                    at = match till {
                        true if back => next(&self.text, at),
                        true => previous(&self.text, at),
                        false => at,
                    };
                }
                (at, if back { Span::Exclusive } else { Span::Inclusive })
            }
            Motion::Found { turned } => {
                let mut at = cursor;
                for _ in 0..n {
                    at = self.vim_seek(at, turned, cx)?;
                }
                (at, Span::Exclusive)
            }
            Motion::ViewTop | Motion::ViewMiddle | Motion::ViewBottom => {
                self.layout(self.width, window, cx);
                let (top, bottom) = self.vim_view();
                let y = match motion {
                    Motion::ViewTop => top.max(px(0.) - EDGE) + EDGE,
                    Motion::ViewMiddle => (top + bottom) / 2.,
                    _ => bottom - EDGE,
                };
                (self.vim_first(self.line_of(self.offset_in_row(self.row_at(y), point(px(0.), y)))), Span::Lines)
            }
        })
    }

    fn vim_scroll(&mut self, scroll: Scroll, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.layout(self.width, window, cx);
        let caret = self.caret_bounds(self.vim_cursor());
        let height = self.scroll.bounds().size.height;
        let (top, bottom) = self.vim_view();
        let by = match scroll {
            Scroll::HalfDown => height / 2.,
            Scroll::HalfUp => height / -2.,
            Scroll::PageDown => height * 0.9,
            Scroll::PageUp => height * -0.9,
            Scroll::LineDown => px(25.) * self.zoom,
            Scroll::LineUp => px(-25.) * self.zoom,
            Scroll::Middle => return self.vim_scroll_to(caret.center().y - (top + bottom) / 2., cx),
            Scroll::Top => return self.vim_scroll_to(caret.top() - top - EDGE, cx),
            Scroll::Bottom => return self.vim_scroll_to(caret.bottom() - bottom + EDGE, cx),
        } * n as f32;
        let x = *self.goal_x.get_or_insert(caret.left());
        let before = self.scroll.offset().y;
        self.scroll_by(-by);
        let moved = before - self.scroll.offset().y;
        let y = if matches!(scroll, Scroll::LineDown | Scroll::LineUp) {
            // The cursor stays where it is until it would leave the view.
            let most = (bottom + moved - EDGE).max(px(0.));
            caret.center().y.max((top + moved + EDGE).min(most)).min(most)
        } else {
            caret.center().y + by
        };
        if y != caret.center().y {
            let y = y.max(px(0.));
            self.vim_put(self.offset_in_row(self.row_at(y), point(x, y)), cx);
        }
        cx.notify();
    }

    fn vim_scroll_to(&mut self, by: Pixels, cx: &mut Context<Self>) {
        self.scroll_by(-by);
        cx.notify();
    }

    // ---- searching --------------------------------------------------------

    fn vim_seek(&self, from: usize, turned: bool, cx: &mut Context<Self>) -> Option<usize> {
        let search = cx.default_global::<Shared>().search.as_mut()?;
        search.lit = true;
        let back = search.back != turned;
        let mut found = matches(&self.text, &search.query, search.whole);
        found.retain(|range| self.snap(range.start) == range.start);
        let hit = match back {
            true => found.iter().rfind(|r| r.start < from).or(found.last()),
            false => found.iter().find(|r| r.start > from).or(found.first()),
        };
        hit.map(|range| range.start)
    }

    fn vim_found(&mut self, turned: bool, n: usize, cx: &mut Context<Self>) {
        let mut at = self.vim_cursor();
        for _ in 0..n {
            let Some(to) = self.vim_seek(at, turned, cx) else { return };
            at = to;
        }
        self.vim_visit(at, cx);
    }

    /// Goes somewhere in either view.
    pub fn vim_visit(&mut self, at: usize, cx: &mut Context<Self>) {
        self.goal_x = None;
        if self.reading { self.jump(at, cx) } else { self.vim_put(at, cx) }
    }

    /// Searches for `query` from a place on, and says whether it is there.
    pub fn vim_search(&mut self, query: &str, back: bool, from: usize, cx: &mut Context<Self>) -> bool {
        let search = Search { query: query.into(), whole: false, back, lit: true };
        cx.default_global::<Shared>().search = Some(search);
        let found = self.vim_seek(from, false, cx);
        self.vim_visit(found.unwrap_or(from), cx);
        cx.notify();
        found.is_some()
    }

    /// The link the cursor is on, or else the nearest one in the line.
    fn vim_link(&mut self, cursor: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<Target> {
        self.layout(self.width, window, cx);
        let line = self.line_of(cursor);
        let row = self.rows.get(line)?;
        let at = row.line.to_shown(cursor - self.starts[line]);
        let links = &row.line.links;
        let link = links.iter().find(|link| at < link.shown.end).or(links.last());
        let picture = || row.images.first().map(|(path, _)| Target::File(path.clone()));
        link.map(|link| link.target.clone()).or_else(picture)
    }

    // ---- changing ---------------------------------------------------------

    fn vim_operate(&mut self, operator: Operator, motion: Motion, count: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let cursor = self.vim_cursor();
        let on_word = char_at(&self.text, cursor).is_some_and(|c| !c.is_whitespace());
        let (to, span) = match motion {
            // Changing a word leaves the space after it.
            Motion::Word(big) if operator == Operator::Change && on_word => {
                let end = run(&self.text, cursor, big).end;
                let more = count.unwrap_or(1).max(1) - 1;
                (self.vim_steps(previous(&self.text, end), more, |text, at| word_end(text, at, big)), Span::Inclusive)
            }
            _ => match self.vim_target(motion, count, true, window, cx) {
                Some(found) => found,
                None => return self.vim.register = None,
            },
        };
        self.goal_x = None;
        let (mut start, mut end) = (cursor.min(to), cursor.max(to));
        if span == Span::Lines || matches!(operator, Operator::Indent | Operator::Outdent) {
            return self.vim_apply_lines(operator, self.line_of(start), self.line_of(end), cx);
        }
        if span == Span::Inclusive {
            end = next(&self.text, end);
        }
        // What starts in a table cell stays in it.
        if let Some(cell) = self.cell_at(cursor) {
            (start, end) = (start.max(cell.text.start), end.min(cell.text.end));
        } else if span == Span::Exclusive && to > cursor {
            let line = self.line_of(end);
            if matches!(motion, Motion::Word(_)) {
                // The last word of a line does not take the next line along.
                let mut line = line;
                while line > self.line_of(cursor) && self.text[self.starts[line]..end].trim().is_empty() {
                    line -= 1;
                    end = self.line_end(line);
                }
            } else if end == self.starts[line] && line > self.line_of(cursor) {
                end -= 1;
                if cursor <= self.vim_first(self.line_of(cursor)) {
                    return self.vim_apply_lines(operator, self.line_of(cursor), line - 1, cx);
                }
            }
        }
        self.vim_apply(operator, start..end.max(start), cx);
    }

    fn vim_operate_lines(&mut self, operator: Operator, count: Option<usize>, cx: &mut Context<Self>) {
        let line = self.line_of(self.vim_cursor());
        let last = (line + count.unwrap_or(1).max(1) - 1).min(self.starts.len() - 1);
        self.vim_apply_lines(operator, line, last, cx);
    }

    fn vim_apply(&mut self, operator: Operator, range: Range<usize>, cx: &mut Context<Self>) {
        let text = self.text[range.clone()].to_string();
        match operator {
            Operator::Delete | Operator::Change => {
                if !range.is_empty() {
                    self.vim_keep(text, false, cx);
                    self.input(range.clone(), "", false, cx);
                }
                if operator == Operator::Change {
                    self.vim_insert_at(range.start, 1, cx);
                } else {
                    self.vim_put(range.start, cx);
                }
            }
            Operator::Yank => {
                self.vim_keep(text, false, cx);
                self.vim_put(range.start, cx);
            }
            Operator::Lower | Operator::Upper | Operator::Swap => {
                let new = match operator {
                    Operator::Lower => text.to_lowercase(),
                    Operator::Upper => text.to_uppercase(),
                    _ => swap_case(&text),
                };
                if new != text {
                    self.replace(range.clone(), &new, false, cx);
                }
                self.vim_put(range.start, cx);
            }
            Operator::Indent | Operator::Outdent => {}
        }
    }

    fn vim_apply_lines(&mut self, operator: Operator, first: usize, last: usize, cx: &mut Context<Self>) {
        let last = last.min(self.starts.len() - 1);
        let range = self.starts[first]..self.line_end(last);
        match operator {
            Operator::Delete | Operator::Yank | Operator::Change => {
                self.vim_keep(format!("{}\n", &self.text[range.clone()]), true, cx);
            }
            Operator::Indent | Operator::Outdent => {
                if (first..=last).any(|line| self.table_at(line).is_some()) {
                    return;
                }
                self.selected = if first == last { range.start..range.start } else { range };
                self.reversed = false;
                self.shift_lines(operator == Operator::Indent, cx);
                return self.vim_put(self.vim_first(first), cx);
            }
            _ => {
                let at = self.vim_cursor();
                self.vim_apply(operator, range, cx);
                return self.vim_put(at, cx);
            }
        }
        match operator {
            Operator::Delete => {
                self.vim_delete_lines(first, last, cx);
                self.vim_put(self.vim_first(first.min(self.starts.len() - 1)), cx);
            }
            Operator::Change => {
                let mut range = self.vim_first(first)..self.line_end(last);
                if let Some(cell) = self.cell_at(self.vim_cursor()).filter(|_| first == last) {
                    range = cell.text;
                }
                let start = range.start;
                if !range.is_empty() {
                    self.input(range, "", false, cx);
                }
                self.vim_insert_at(start, 1, cx);
            }
            _ => {
                // The cursor only moves if the lines start above it.
                if first < self.line_of(self.vim_cursor()) {
                    self.vim_put(self.starts[first], cx);
                }
            }
        }
    }

    /// Takes out whole lines. Of a table, rows can go, or all of it; its header alone is only emptied.
    fn vim_delete_lines(&mut self, first: usize, last: usize, cx: &mut Context<Self>) {
        let whole = (first..=last).all(|line| {
            self.table_at(line).is_none_or(|(group, _)| {
                line > group.start + 1 || first <= group.start && group.end <= last + 1
            })
        });
        let (start, end) = (self.starts[first], self.line_end(last));
        if !whole {
            self.input(start..end, "", false, cx);
            return;
        }
        let range = match () {
            _ if last + 1 < self.starts.len() => start..end + 1,
            _ => start.saturating_sub(1)..end,
        };
        if !range.is_empty() {
            self.replace(range, "", false, cx);
        }
    }

    fn vim_join(&mut self, line: usize, n: usize, cx: &mut Context<Self>) {
        for _ in 0..n {
            if line + 1 >= self.starts.len() || self.table_at(line).is_some() || self.table_at(line + 1).is_some() {
                break;
            }
            let end = self.line_end(line);
            let start = self.starts[line] + self.line_text(line).trim_end().len();
            let below = self.vim_first(line + 1);
            let space = if start == self.starts[line] || below == self.line_end(line + 1) { "" } else { " " };
            self.replace(start.min(end)..below, space, false, cx);
            self.vim_put(start, cx);
        }
    }

    fn vim_insert(&mut self, place: Place, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let cursor = self.vim_cursor();
        let line = self.line_of(cursor);
        let limits = self.vim_limits(cursor);
        let at = match place {
            Place::Before => cursor,
            Place::After => next(&self.text, cursor).min(limits.end),
            Place::TextStart if self.cell_at(cursor).is_some() => limits.start,
            Place::TextStart => self.vim_text_start(line),
            Place::LineEnd => limits.end,
            Place::Below | Place::Above => {
                let above = place == Place::Above;
                if self.cell_at(cursor).is_some() {
                    use crate::editor::TableOp::*;
                    self.perform(Op::Table(if above { RowAbove } else { RowBelow }), window, cx);
                    return self.vim_insert_at(self.head(), 1, cx);
                }
                let text = self.line_text(line);
                let plain = matches!(self.contexts[line].block, Block::Normal | Block::Quote { .. });
                let own = &text[..self.vim_text_start(line) - self.starts[line]];
                let numbered = own.trim_start().starts_with(|c: char| c.is_ascii_digit());
                let start = match markdown::continuation(text).filter(|_| plain) {
                    // Above, a number is the one of this line.
                    Some(_) if above && numbered => own.to_string(),
                    Some((start, _)) => start,
                    None => text[..text.len() - text.trim_start().len()].to_string(),
                };
                if above {
                    let at = self.starts[line];
                    self.replace(at..at, &format!("{start}\n"), false, cx);
                    return self.vim_insert_at(at + start.len(), 1, cx);
                }
                let at = self.line_end(line);
                self.replace(at..at, &format!("\n{start}"), false, cx);
                return self.vim_insert_at(at + 1 + start.len(), 1, cx);
            }
        };
        self.vim_insert_at(at, n, cx);
    }

    /// What `iw`, `a(` and the like stand for, and whether these are whole lines.
    fn vim_object(&self, at: usize, c: char, around: bool) -> Option<(Range<usize>, bool)> {
        let limits = self.vim_limits(at);
        let range = match c {
            'w' | 'W' => {
                let mut range = run(&self.text, at, c == 'W');
                if around {
                    let spaces = |text: &str| text.len() - text.trim_start().len();
                    let after = spaces(&self.text[range.end..limits.end.max(range.end)]);
                    if after > 0 {
                        range.end += after;
                    } else {
                        let before = &self.text[limits.start.min(range.start)..range.start];
                        range.start = limits.start.min(range.start) + before.trim_end().len();
                    }
                }
                range
            }
            '"' | '\'' | '`' | '*' | '_' | '~' | '=' | '$' => {
                let line = &self.text[limits.clone()];
                let found = quoted(line, at.checked_sub(limits.start)?, c, around)?;
                limits.start + found.start..limits.start + found.end
            }
            '(' | ')' | 'b' => enclosed(&self.text, at, '(', ')', around)?,
            '[' | ']' => enclosed(&self.text, at, '[', ']', around)?,
            '{' | '}' | 'B' => enclosed(&self.text, at, '{', '}', around)?,
            '<' | '>' => enclosed(&self.text, at, '<', '>', around)?,
            'p' => {
                let blank = |line: &usize| self.line_text(*line).trim().is_empty();
                let line = self.line_of(at);
                let here = blank(&line);
                let first = (0..=line).rev().take_while(|l| blank(l) == here).last()?;
                let mut last = (line..self.starts.len()).take_while(|l| blank(l) == here).last()?;
                if around {
                    last = (last + 1..self.starts.len()).take_while(|l| blank(l) != here).last().unwrap_or(last);
                }
                return Some((self.starts[first]..self.starts[last], true));
            }
            _ => return None,
        };
        let range = range.start.max(if self.cell_at(at).is_some() { limits.start } else { 0 })..range.end;
        let fits = self.cell_at(at).is_none_or(|cell| range.end <= cell.text.end);
        fits.then_some((range, false))
    }

    // ---- registers --------------------------------------------------------

    fn vim_keep(&mut self, text: String, lines: bool, cx: &mut Context<Self>) {
        let register = Register { text, lines };
        let name = self.vim.register.take();
        let clipboard = match name {
            Some('_') => return,
            Some(name) => matches!(name, '+' | '*'),
            None => self.vim.clipboard,
        };
        if clipboard {
            cx.write_to_clipboard(ClipboardItem::new_string(register.text.clone()));
        }
        let shared = cx.default_global::<Shared>();
        if let Some(name) = name {
            shared.named.insert(name, register.clone());
        }
        shared.unnamed = register;
    }

    fn vim_recall(&mut self, cx: &mut Context<Self>) -> Option<Register> {
        let name = self.vim.register.take();
        let clipboard = name.map_or(self.vim.clipboard, |name| matches!(name, '+' | '*'));
        let copied = clipboard.then(|| cx.read_from_clipboard()?.text()).flatten();
        let shared = cx.default_global::<Shared>();
        let register = match (copied, name) {
            // The clipboard does not say whether these were lines; we do if it was us.
            (Some(text), _) if text != shared.unnamed.text => Register { lines: text.ends_with('\n'), text },
            (None, Some(name)) if !clipboard => shared.named.get(&name)?.clone(),
            _ => shared.unnamed.clone(),
        };
        let text = register.text.replace("\r\n", "\n");
        (!text.is_empty()).then_some(Register { text, ..register })
    }

    fn vim_paste(&mut self, before: bool, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let cursor = self.vim_cursor();
        let after = next(&self.text, cursor).min(self.vim_limits(cursor).end).max(cursor);
        let at = if before { cursor } else { after };
        if matches!(self.vim.register, None | Some('+' | '*'))
            && self.vim.clipboard
            && cx.read_from_clipboard().is_some_and(|item| pasted_images(&item).is_some())
        {
            self.vim.register = None;
            self.vim_put_raw(at, cx);
            return self.perform(Op::Paste, window, cx);
        }
        let Some(Register { text, lines }) = self.vim_recall(cx) else { return };
        let text = text.repeat(n.min(999));
        if !lines {
            let placed = self.input(at..at, &text, false, cx);
            return self.vim_put(if text.contains('\n') { placed.start } else { previous(&self.text, placed.end) }, cx);
        }
        let text = text.trim_end_matches('\n').to_string() + &"\n".repeat(text.len() - text.trim_end_matches('\n').len() - 1);
        let mut line = self.line_of(cursor);
        let mut before = before;
        if let Some((group, columns)) = self.table_at(line) {
            // Rows go between rows, anything else above or below the table.
            let rows = text.split('\n').all(|row| row.contains('|') && markdown::slots(row).len() == columns);
            line = match (rows, before) {
                (true, true) if line > group.start + 1 => line,
                (true, _) => {
                    before = false;
                    line.max(group.start + 1)
                }
                (false, true) => group.start,
                (false, false) => group.end - 1,
            };
        }
        let line = if before {
            self.replace(self.starts[line]..self.starts[line], &format!("{text}\n"), false, cx);
            line
        } else {
            let end = self.line_end(line);
            self.replace(end..end, &format!("\n{text}"), false, cx);
            line + 1
        };
        self.vim_put(self.vim_first(line), cx);
    }

    /// Pastes in place of the selection, which takes the place of what was pasted if `keep`.
    fn vim_paste_over(&mut self, keep: bool, n: usize, cx: &mut Context<Self>) {
        let whole = self.vim.visual.as_ref().is_some_and(|visual| visual.lines);
        let register = self.vim_recall(cx);
        let Some(Register { text, lines }) = register else { return };
        let range = self.selected.clone();
        self.vim.visual = None;
        if keep {
            let old = &self.text[range.clone()];
            self.vim_keep(if whole { format!("{old}\n") } else { old.to_string() }, whole, cx);
        }
        let mut text = text.repeat(n.min(999));
        match (whole, lines) {
            (true, _) => text = text.trim_end_matches('\n').to_string(),
            (false, true) => text = format!("\n{text}"),
            _ => {}
        }
        let placed = self.input(range, &text, false, cx);
        self.vim_put(if whole || text.contains('\n') { placed.start } else { previous(&self.text, placed.end.max(1)) }, cx);
    }

    /// The places to mark as found in a line, and which of them is the one shown.
    pub(crate) fn marks(&self, line: usize, cx: &App) -> Vec<(Range<usize>, bool)> {
        let Some(finding) = &self.finding else {
            return self.vim_marks(line, cx).into_iter().map(|mark| (mark, false)).collect();
        };
        let (start, end) = (self.starts[line], self.line_end(line));
        let first = finding.places.partition_point(|place| place.start < start);
        let here = finding.places.iter().enumerate().skip(first).take_while(|(_, place)| place.start < end);
        here.map(|(i, place)| (place.start - start..place.end - start, finding.now == Some(i))).collect()
    }

    fn vim_marks(&self, line: usize, cx: &App) -> Vec<Range<usize>> {
        if self.mode != Mode::Document || !self.vim.on {
            return vec![];
        }
        let search = cx.try_global::<Shared>().and_then(|shared| shared.search.as_ref()).filter(|search| search.lit);
        search.map_or(vec![], |search| matches(self.line_text(line), &search.query, search.whole))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test; // gpui exports a `test` macro of its own

    #[test]
    fn words_are_found() {
        let text = "one, two\n\n  thrée_4 x";
        let steps = |step: &dyn Fn(usize) -> usize, from: usize| -> Vec<usize> {
            let mut at = from;
            std::iter::from_fn(|| {
                let to = step(at);
                (to != at).then(|| at = to).map(|_| to)
            })
            .collect()
        };
        assert_eq!(steps(&|at| word(text, at, false), 0), [3, 5, 9, 12, 21, 22]);
        assert_eq!(steps(&|at| word(text, at, true), 0), [5, 9, 12, 21, 22]);
        assert_eq!(steps(&|at| word_end(text, at, false), 0), [2, 3, 7, 19, 21, 22]);
        assert_eq!(steps(&|at| word_back(text, at, false), 21), [12, 9, 5, 3, 0]);
        assert_eq!(steps(&|at| word_end_back(text, at), 21), [19, 9, 7, 3, 2, 0]);
        assert_eq!((word("", 0, false), word_end("", 0, false), word_back("", 0, false)), (0, 0, 0));
    }

    #[test]
    fn brackets_and_quotes_enclose() {
        let text = "a (b [c] (d)) e";
        assert_eq!((partner(text, 2), partner(text, 12), partner(text, 0)), (Some(12), Some(2), None));
        assert_eq!(enclosed(text, 3, '(', ')', false), Some(3..12));
        assert_eq!(enclosed(text, 10, '(', ')', true), Some(9..12));
        assert_eq!(enclosed(text, 14, '(', ')', true), None);
        assert_eq!(quoted("x `code` y `z`", 0, '`', false), Some(3..7));
        assert_eq!(quoted("x `code` y `z`", 9, '`', true), Some(11..14));
        assert_eq!(quoted("x `code", 4, '`', true), None);
    }

    #[test]
    fn searching_minds_capitals_only_when_typed() {
        assert_eq!(matches("Été été", "été", false), [0..5, 6..11]);
        assert_eq!(matches("Été été", "Été", false), [0..5]);
        assert_eq!(matches("aaa", "aa", false), [0..2]);
        assert_eq!(matches("in line in", "in", true), [0..2, 8..10]);
        assert_eq!(swap_case("aÉ1"), "Aé1");
    }
}
