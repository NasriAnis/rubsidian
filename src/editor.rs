//! A text editor entity. `Mode::Document` is the live-preview Markdown editor,
//! `Mode::Field` a single-line input used for titles, search and pickers.
use crate::find::Finding;
use crate::insert::Insert;
use crate::markdown::{self, Block, Context as LineContext, Kind, Marker, Target, flag};
use crate::settings::TextPlace;
use crate::drawing;
use crate::vault::is_drawing;
use crate::theme::{Theme, UI_FONT};
use crate::vim::Vim;
use gpui::{prelude::*, *};
use crate::ui::{Grab, bind};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Top,
    Bottom,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    Go(Move),
    Select(Move),
    Erase(Move),
    SelectAll,
    Newline,
    Indent,
    Outdent,
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
    Bold,
    Italic,
    Code,
    ToggleTask,
    InsertTable,
    Insert(Insert),
    Table(TableOp),
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TableOp {
    RowAbove,
    RowBelow,
    ColumnLeft,
    ColumnRight,
    DeleteRow,
    DeleteColumn,
    Delete,
}

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = editor, no_json)]
pub struct Edit(pub Op);

/// The keys for editing text that always stay the same.
pub fn fixed_keys() -> Vec<(String, Op)> {
    use Move::*;
    use Op::*;
    let mut keys = Vec::new();
    for (key, to) in [
        ("left", Left),
        ("right", Right),
        ("up", Up),
        ("down", Down),
        ("pageup", PageUp),
        ("pagedown", PageDown),
        ("home", Home),
        ("end", End),
        ("secondary-left", WordLeft),
        ("secondary-right", WordRight),
        ("secondary-home", Top),
        ("secondary-end", Bottom),
    ] {
        keys.push((key.to_string(), Go(to)));
        let shifted = match key.strip_prefix("secondary-") {
            Some(key) => format!("secondary-shift-{key}"),
            None => format!("shift-{key}"),
        };
        keys.push((shifted, Select(to)));
    }
    for (key, op) in [
        ("backspace", Erase(Left)),
        ("shift-backspace", Erase(Left)),
        ("delete", Erase(Right)),
        ("secondary-backspace", Erase(WordLeft)),
        ("secondary-delete", Erase(WordRight)),
        ("secondary-a", SelectAll),
        ("enter", Newline),
        ("shift-enter", Newline),
        ("tab", Indent),
        ("shift-tab", Outdent),
        ("secondary-c", Copy),
        ("secondary-x", Cut),
        ("secondary-v", Paste),
        ("secondary-z", Undo),
        ("secondary-shift-z", Redo),
        ("secondary-y", Redo),
        ("escape", Cancel),
    ] {
        keys.push((key.to_string(), op));
    }
    keys
}

pub fn bind_keys(cx: &mut App) {
    let keys: Vec<_> = fixed_keys().iter().map(|(key, op)| bind(key, Edit(*op), "Editor", cx)).collect();
    cx.bind_keys(keys);
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Document,
    Field,
}

pub enum Event {
    Changed,
    Submit,
    Cancel,
    Previous,
    Next,
    Blur,
    Open { target: Target, new_tab: bool },
    /// Images were pasted.
    Attach(Vec<Attachment>),
    /// The text, or a picture in it, was right-clicked.
    Menu(Point<Pixels>, Option<PathBuf>),
}

pub enum Attachment {
    Data { ext: &'static str, bytes: Vec<u8> },
    File(PathBuf),
}

/// What is being typed that can be completed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Complete {
    /// After `[[`.
    Note,
    /// After `![[`: pictures and drawings.
    Picture,
    Tag,
}

/// What the document needs to know about the vault around it.
pub struct Links {
    pub exists: Box<dyn Fn(&str) -> bool>,
    pub image: Box<dyn Fn(&str) -> Option<PathBuf>>,
    /// What fits what was typed so far.
    pub complete: Box<dyn Fn(&str, Complete) -> Vec<String>>,
}

struct Change {
    at: usize,
    old: String,
    new: String,
    before: Range<usize>,
    typing: bool,
    /// Changes in a row with the same number are one step.
    group: Option<usize>,
}

/// What can be undone. Two views of one note share it, since places in it are places in the text.
#[derive(Default)]
pub(crate) struct History {
    undo: Vec<Change>,
    redo: Vec<Change>,
    groups: usize,
}

impl History {
    /// A number for changes that are undone together.
    pub(crate) fn group(&mut self) -> usize {
        self.groups += 1;
        self.groups
    }
}

pub(crate) struct Suggest {
    /// Where the text after `[[` or `#` starts.
    from: usize,
    kind: Complete,
    items: Vec<String>,
    selected: usize,
}

/// One line on screen; a long source line wraps into several.
struct Visual {
    /// Displayed bytes on it.
    range: Range<usize>,
    text: ShapedLine,
    /// Left edge; only table cells are indented.
    x: Pixels,
    /// Table column this visual line belongs to.
    column: Option<usize>,
    /// Its text continues on the next one.
    wraps: bool,
    top: Pixels,
    /// Tall formulas push the text down from `top`.
    shift: Pixels,
}

/// One laid-out source line.
pub(crate) struct Row {
    pub(crate) line: markdown::Line,
    /// The whole line, unwrapped: the source of horizontal positions.
    layout: ShapedLine,
    visuals: Vec<Visual>,
    font_size: Pixels,
    x: Pixels,
    above: Pixels,
    line_height: Pixels,
    height: Pixels,
    /// Images and where they are within the row.
    pub(crate) images: Vec<(PathBuf, Bounds<Pixels>)>,
    /// Font size of the block formula, reduced when it would not fit.
    display: Option<Pixels>,
    /// Outer column widths of a table row.
    columns: Rc<Vec<Pixels>>,
}

/// Text laid out on its own within a row: all of it, or one table cell.
struct Piece {
    range: Range<usize>,
    x: Pixels,
    wrap: Option<Pixels>,
    column: Option<usize>,
    /// Inner width and horizontal alignment for table cells.
    align: Option<(Pixels, markdown::Align)>,
}

/// Space between a cell's border and its text.
const CELL_PAD: Pixels = px(12.);
const TABLE_FONT: Pixels = px(15.);

impl Row {
    /// Shapes `line`, wrapping each piece on its own. Pieces are in text order.
    fn new(line: markdown::Line, font_size: Pixels, line_height: Pixels, runs: &[TextRun], pieces: &[Piece], window: &Window) -> Row {
        let layout = window.text_system().shape_line(line.text.clone().into(), font_size, runs, None);
        let baseline = (line_height - layout.ascent - layout.descent) / 2. + layout.ascent;
        // How far formulas in `range` reach beyond an ordinary line, above and below.
        let extra = |range: &Range<usize>| {
            let (mut above, mut below) = (px(0.), px(0.));
            for (_, formula, _) in line.maths.iter().filter(|m| range.contains(&m.0.start)) {
                above = above.max(formula.ascent(font_size) + px(3.) - baseline);
                below = below.max(formula.descent(font_size) + px(3.) - (line_height - baseline));
            }
            (above, below)
        };
        let split: Vec<Vec<Range<usize>>> = pieces
            .iter()
            .map(|piece| {
                let Range { start, end } = piece.range.clone();
                let mut lines = Vec::new();
                let mut from = start;
                if piece.wrap.is_some() && start < end {
                    let text: SharedString = line.text[start..end].to_string().into();
                    let runs = slice_runs(runs, &piece.range);
                    let shaped = window.text_system().shape_text(text, font_size, &runs, piece.wrap, None);
                    if let Some(shaped) = shaped.ok().and_then(|lines| lines.into_iter().next()) {
                        for at in shaped.wrap_boundaries() {
                            let to = start + shaped.runs()[at.run_ix].glyphs[at.glyph_ix].index;
                            lines.push(from..to);
                            from = to;
                        }
                    }
                }
                lines.push(from..end);
                lines
            })
            .collect();
        // First lines share a baseline across the cells of a table row.
        let first = split.iter().map(|lines| extra(&lines[0]).0).fold(px(0.), Pixels::max);
        let (mut visuals, mut height) = (Vec::new(), px(0.));
        let (mut rest, mut at) = (layout.clone(), 0);
        for (piece, lines) in pieces.iter().zip(&split) {
            let mut top = px(0.);
            for (i, range) in lines.iter().enumerate() {
                let (above, below) = extra(range);
                let shift = if i == 0 { first } else { above };
                let (_, tail) = rest.split_at(range.start - at);
                let (text, tail) = tail.split_at(range.len());
                (rest, at) = (tail, range.end);
                let wraps = i + 1 < lines.len();
                let line_width = layout.x_for_index(range.end) - layout.x_for_index(range.start);
                let shift_x = match piece.align {
                    Some((inner, markdown::Align::Center)) => ((inner - line_width) / 2.).max(px(0.)),
                    Some((inner, markdown::Align::Right)) => (inner - line_width).max(px(0.)),
                    _ => px(0.),
                };
                visuals.push(Visual {
                    range: range.clone(),
                    text,
                    x: piece.x + shift_x,
                    column: piece.column,
                    wraps,
                    top,
                    shift,
                });
                top += line_height + shift + below;
            }
            height = height.max(top);
        }
        Row {
            line,
            layout,
            visuals,
            font_size,
            x: px(0.),
            above: px(0.),
            line_height,
            height,
            images: vec![],
            display: None,
            columns: Default::default(),
        }
    }

    /// Distance from the top of a line of text to its baseline.
    fn baseline(&self) -> Pixels {
        (self.line_height - self.layout.ascent - self.layout.descent) / 2. + self.layout.ascent
    }

    /// Rectangles covering displayed bytes `range`, relative to the row's text origin.
    fn rects(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        let mut rects = Vec::new();
        for visual in &self.visuals {
            let (start, end) = (range.start.max(visual.range.start), range.end.min(visual.range.end));
            if start < end {
                let base = self.layout.x_for_index(visual.range.start);
                let (from, to) = (self.layout.x_for_index(start) - base, self.layout.x_for_index(end) - base);
                rects.push(Bounds::new(point(visual.x + from, visual.top + visual.shift), size(to - from, self.line_height)));
            }
        }
        rects
    }

    /// The visual line showing `source`; a soft wrap belongs to the lower line.
    fn visual_of(&self, source: usize) -> usize {
        let shown = self.line.to_shown(source);
        self.visuals.iter().rposition(|v| v.range.start <= shown).unwrap_or(0)
    }

    fn caret(&self, source: usize) -> Point<Pixels> {
        let visual = &self.visuals[self.visual_of(source)];
        let x = self.layout.x_for_index(self.line.to_shown(source)) - self.layout.x_for_index(visual.range.start);
        point(visual.x + x, visual.top + visual.shift)
    }

    /// Table column containing `x`, if this is a table row.
    fn column_at(&self, x: Pixels) -> Option<usize> {
        if self.columns.is_empty() {
            return None;
        }
        let mut left = px(0.);
        for (i, width) in self.columns.iter().enumerate() {
            left += *width;
            if x < left {
                return Some(i);
            }
        }
        Some(self.columns.len() - 1)
    }

    /// The visual lines at a horizontal position: all of them, or those of one table cell.
    fn visuals_at(&self, x: Pixels) -> Range<usize> {
        if let Some(col) = self.column_at(x) {
            let first = self.visuals.iter().position(|v| v.column == Some(col)).unwrap_or(0);
            let last = self.visuals.iter().rposition(|v| v.column == Some(col)).unwrap_or(first);
            return first..last + 1;
        }
        0..self.visuals.len()
    }

    /// Source offset nearest to a position relative to the row's text origin.
    fn hit(&self, at: Point<Pixels>) -> usize {
        let y = at.y.max(px(0.));
        let visual = match self.column_at(at.x) {
            Some(col) => self
                .visuals
                .iter()
                .rposition(|v| v.column == Some(col) && v.top <= y)
                .or_else(|| self.visuals.iter().position(|v| v.column == Some(col)))
                .unwrap_or(0),
            None => self.visuals.iter().rposition(|v| v.top <= y).unwrap_or(0),
        };
        self.hit_visual(visual, at.x)
    }

    fn hit_visual(&self, visual: usize, x: Pixels) -> usize {
        let Visual { range, x: left, wraps, .. } = &self.visuals[visual];
        let x = x - *left;
        let base = self.layout.x_for_index(range.start);
        let found = self.layout.closest_index_for_x(base + x.max(px(0.)));
        // The very end of a wrapped line is the start of the next one.
        let last = if *wraps {
            let text = &self.line.text[range.clone()];
            range.start + text.char_indices().next_back().map_or(0, |(i, _)| i)
        } else {
            range.end
        };
        self.line.to_source(found.clamp(range.start, last))
    }
}

pub struct Editor {
    pub focus: FocusHandle,
    pub mode: Mode,
    pub placeholder: SharedString,
    /// Reading view: nothing is editable and no Markdown syntax shows.
    pub reading: bool,
    /// Text size relative to the usual one.
    pub zoom: f32,
    pub scroll: ScrollHandle,
    /// Where the scrollbar thumb was grabbed, while it is dragged.
    pub grab: Grab,
    pub links: Option<Rc<Links>>,
    pub(crate) text: String,
    pub(crate) starts: Vec<usize>,
    pub(crate) contexts: Vec<LineContext>,
    pub(crate) selected: Range<usize>,
    pub(crate) reversed: bool,
    pub(crate) marked: Option<Range<usize>>,
    pub(crate) goal_x: Option<Pixels>,
    pub(crate) history: Rc<RefCell<History>>,
    pub(crate) vim: Vim,
    pub(crate) suggest: Option<Suggest>,
    pub(crate) finding: Option<Finding>,
    pub(crate) rows: Vec<Rc<Row>>,
    tops: Vec<Pixels>,
    cache: HashMap<u64, Rc<Row>>,
    /// Column widths of the tables in the note.
    tables: HashMap<u64, Rc<Vec<Pixels>>>,
    pub(crate) width: Pixels,
    pub(crate) bounds: Bounds<Pixels>,
    pub(crate) reveal: Option<usize>,
    /// A place in the text and how far below the top of the page it is to stay.
    anchor: Option<(usize, Pixels)>,
    /// Whether the text changed since `rows` were made from it.
    stale: bool,
    dragging: bool,
    /// While the mouse is pressed, the selection from before: Markdown shows and hides by
    /// that one, so nothing moves under the pointer.
    frozen: Option<Option<Range<usize>>>,
    pressed_link: Option<(Target, bool)>,
    caret_on: bool,
    blink: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Event> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Editor {
    pub fn new(mode: Mode, text: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let subscriptions = vec![
            cx.on_focus(&focus, window, |this, _, cx| this.wake_caret(cx)),
            cx.on_blur(&focus, window, |this, _, cx| {
                this.blink = None;
                this.suggest = None;
                this.dragging = false;
                this.frozen = None;
                cx.emit(Event::Blur);
                cx.notify();
            }),
        ];
        let mut editor = Editor {
            focus,
            mode,
            placeholder: "".into(),
            reading: false,
            zoom: 1.,
            scroll: ScrollHandle::new(),
            grab: Grab::default(),
            links: None,
            text: String::new(),
            starts: vec![0],
            contexts: vec![],
            selected: 0..0,
            reversed: false,
            marked: None,
            goal_x: None,
            history: Default::default(),
            vim: Vim::default(),
            suggest: None,
            finding: None,
            rows: vec![],
            tops: vec![],
            cache: HashMap::new(),
            tables: HashMap::new(),
            width: px(0.),
            bounds: Bounds::default(),
            reveal: None,
            anchor: None,
            stale: true,
            dragging: false,
            frozen: None,
            pressed_link: None,
            caret_on: true,
            blink: None,
            _subscriptions: subscriptions,
        };
        editor.set_text(text, cx);
        editor
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replaces everything, for loading. Clears history and does not emit `Changed`.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.text = text.to_string();
        self.history.take();
        self.marked = None;
        self.suggest = None;
        self.frozen = None;
        let keep = self.boundary(self.selected.end);
        self.selected = keep..keep;
        self.reparse();
        cx.notify();
    }

    /// Where the reader is, for `go_back_to`.
    pub fn place(&self) -> TextPlace {
        let top = self.anchor.or_else(|| self.top_of_view()).map(|(at, below)| (at, f32::from(below)));
        TextPlace { reading: self.reading, selected: (self.selected.start, self.selected.end), top }
    }

    /// Returns to a place from before. The text may have changed since.
    pub fn go_back_to(&mut self, place: &TextPlace, cx: &mut Context<Self>) {
        self.reading = place.reading;
        let (from, to) = (self.snap(self.boundary(place.selected.0)), self.snap(self.boundary(place.selected.1)));
        self.selected = from.min(to)..to.max(from);
        self.reversed = false;
        self.anchor = place.top.map(|(at, below)| (self.boundary(at), px(below)));
        cx.notify();
    }

    /// Shows the note that `other` shows, at the same place and with the same undo steps.
    pub fn join(&mut self, other: &Editor) {
        self.text = other.text.clone();
        self.history = other.history.clone();
        self.selected = other.selected.clone();
        self.reversed = other.reversed;
        self.reading = other.reading;
        self.reparse();
        self.anchor = other.top_of_view();
    }

    /// Takes over an edit made in another view of the same note. What is on screen stays put.
    pub fn mirror(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.text == text {
            return;
        }
        let anchor = self.anchor.or_else(|| self.top_of_view());
        let same = |a: &mut dyn Iterator<Item = (u8, u8)>| a.take_while(|(a, b)| a == b).count();
        let start = same(&mut self.text.bytes().zip(text.bytes()));
        let most = self.text.len().min(text.len()) - start;
        let end = same(&mut self.text.bytes().rev().zip(text.bytes().rev()).take(most));
        let (old, new) = (self.text.len() - end, text.len() - end);
        let moved = |at: usize| match at {
            _ if at <= start => at,
            _ if at >= old => at - old + new,
            _ => new,
        };
        let selected = moved(self.selected.start)..moved(self.selected.end);
        self.text = text.to_string();
        self.selected = self.boundary(selected.start)..self.boundary(selected.end);
        self.anchor = anchor.map(|(at, y)| (self.boundary(moved(at)), y));
        self.marked = None;
        self.suggest = None;
        self.frozen = None;
        self.goal_x = None;
        self.reparse();
        let (from, to) = (self.snap(self.selected.start), self.snap(self.selected.end));
        self.selected = from.min(to)..to.max(from);
        cx.notify();
    }

    /// A change that did not come from typing, such as a tag being added. The caret and the text on
    /// screen stay where they are, and it also works in the reading view.
    pub fn change_elsewhere(&mut self, range: Range<usize>, new: &str, cx: &mut Context<Self>) {
        let anchor = self.anchor.or_else(|| self.top_of_view());
        let (selected, reversed, reading) = (self.selected.clone(), self.reversed, self.reading);
        let moved = |at: usize| match at {
            _ if at < range.start => at,
            _ if at >= range.end => at - range.end + range.start + new.len(),
            _ => range.start,
        };
        self.reading = false;
        self.replace(range.clone(), new, false, cx);
        self.reading = reading;
        self.selected = self.snap(self.boundary(moved(selected.start)))..self.snap(self.boundary(moved(selected.end)));
        self.reversed = reversed;
        self.anchor = anchor.map(|(at, y)| (self.boundary(moved(at)), y));
        (self.reveal, self.suggest) = (None, None);
    }

    /// The place in the text that the view starts at.
    pub fn top(&self) -> usize {
        self.top_of_view().map_or(0, |(at, _)| at)
    }

    /// The text at the top of the view, for `anchor`. At the very top there is nothing to hold on to.
    fn top_of_view(&self) -> Option<(usize, Pixels)> {
        let scrolled = self.scroll.offset().y;
        if self.stale || self.rows.is_empty() || scrolled >= px(0.) {
            return None;
        }
        let top = (self.scroll.bounds().top() - self.bounds.top()).max(px(0.));
        let at = self.offset_in_row(self.row_at(top), point(px(0.), top));
        Some((at, scrolled + self.caret_bounds(at).top()))
    }

    fn reparse(&mut self) {
        self.stale = true;
        self.starts = markdown::line_starts(&self.text);
        self.contexts = match self.mode {
            Mode::Document => markdown::contexts(&self.text),
            Mode::Field => vec![],
        };
        if let Some(finding) = &mut self.finding {
            finding.update(&self.text);
        }
    }

    /// Forget cached layouts, after the theme or the vault changed.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.cache.clear();
        self.tables.clear();
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selected = 0..self.text.len();
        self.reversed = false;
        cx.notify();
    }

    pub fn jump(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = self.snap(self.boundary(offset));
        self.selected = offset..offset;
        self.reveal = Some(offset);
        cx.notify();
    }

    pub fn jump_to_line(&mut self, line: usize, cx: &mut Context<Self>) {
        let start = self.starts.get(line).copied().unwrap_or(0);
        let end = self.line_end(line.min(self.starts.len() - 1));
        self.jump(end.max(start), cx);
    }

    pub(crate) fn boundary(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    pub(crate) fn head(&self) -> usize {
        if self.reversed { self.selected.start } else { self.selected.end }
    }

    pub(crate) fn line_of(&self, offset: usize) -> usize {
        self.starts.partition_point(|s| *s <= offset).saturating_sub(1)
    }

    pub(crate) fn line_end(&self, line: usize) -> usize {
        self.starts.get(line + 1).map_or(self.text.len(), |next| next - 1)
    }

    pub(crate) fn line_text(&self, line: usize) -> &str {
        &self.text[self.starts[line]..self.line_end(line)]
    }

    fn wake_caret(&mut self, cx: &mut Context<Self>) {
        self.caret_on = true;
        self.blink = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(550)).await;
                let alive = this.update(cx, |this, cx| {
                    this.caret_on = !this.caret_on;
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
    }

    // ---- editing ----------------------------------------------------------

    pub(crate) fn set_head(&mut self, offset: usize, extend: bool, cx: &mut Context<Self>) {
        let offset = self.snap(self.boundary(offset));
        let anchor = if self.reversed { self.selected.end } else { self.selected.start };
        let anchor = if extend { anchor } else { offset };
        self.selected = anchor.min(offset)..anchor.max(offset);
        self.reversed = offset < anchor;
        self.reveal = Some(offset);
        self.update_suggestions();
        self.wake_caret(cx);
        cx.notify();
    }

    pub(crate) fn replace(&mut self, range: Range<usize>, new: &str, typing: bool, cx: &mut Context<Self>) {
        if self.reading {
            return;
        }
        let new = match self.mode {
            Mode::Field => new.replace(['\n', '\r'], " "),
            Mode::Document => new.replace("\r\n", "\n"),
        };
        let change = Change {
            at: range.start,
            old: self.text[range.clone()].to_string(),
            new: new.clone(),
            before: self.selected.clone(),
            typing,
            group: self.vim.group,
        };
        self.text.replace_range(range.clone(), &new);
        let mut history = self.history.borrow_mut();
        history.redo.clear();
        // A run of typed characters undoes as one step, word by word.
        match history.undo.last_mut() {
            Some(last)
                if typing
                    && last.typing
                    && last.group == change.group
                    && change.old.is_empty()
                    && last.at + last.new.len() == change.at
                    && !(new.starts_with(char::is_whitespace) && !last.new.ends_with(char::is_whitespace)) =>
            {
                last.new.push_str(&new)
            }
            _ => history.undo.push(change),
        }
        drop(history);
        self.after_edit(range.start + new.len()..range.start + new.len(), cx);
    }

    fn after_edit(&mut self, selected: Range<usize>, cx: &mut Context<Self>) {
        self.reparse();
        self.vim.changed = true;
        self.frozen = None;
        self.selected = selected;
        self.reversed = false;
        self.goal_x = None;
        self.reveal = Some(self.head());
        self.update_suggestions();
        self.wake_caret(cx);
        cx.emit(Event::Changed);
        cx.notify();
    }

    /// Takes back a step, or does it again. Returns where the text changed.
    pub(crate) fn step_history(&mut self, back: bool, cx: &mut Context<Self>) -> Option<usize> {
        if self.reading {
            return None;
        }
        let history = self.history.clone();
        let mut history = history.borrow_mut();
        let mut done: Option<(usize, usize, Option<usize>, Range<usize>)> = None;
        loop {
            let from = if back { &mut history.undo } else { &mut history.redo };
            let Some(change) = from.pop_if(|change| done.as_ref().is_none_or(|d| d.2.is_some() && d.2 == change.group)) else {
                break;
            };
            let (from, to) = if back { (&change.new, &change.old) } else { (&change.old, &change.new) };
            self.text.replace_range(change.at..change.at + from.len(), to);
            let end = change.at + to.len();
            let selected = if back { change.before.clone() } else { end..end };
            done = Some((change.at, end, change.group, selected));
            if back { history.redo.push(change) } else { history.undo.push(change) }
        }
        drop(history);
        let (at, end, _, selected) = done?;
        self.marked = None;
        self.after_edit(selected, cx);
        if self.selected.is_empty() && !self.on_table_rule(self.line_of(end.min(self.text.len()))) {
            let at = self.snap(self.selected.end);
            self.selected = at..at;
        }
        Some(at)
    }

    /// Wraps the selection in `mark`, or unwraps it when already wrapped.
    pub(crate) fn toggle_wrap(&mut self, mark: &str, cx: &mut Context<Self>) {
        self.vim_step_behind();
        let Range { start, end } = self.selected.clone();
        let n = mark.len();
        let cell = |at| self.cell_at(at).map(|cell| (cell.line, cell.column));
        if cell(start) != cell(end) {
            return;
        }
        if self.text[..start].ends_with(mark) && self.text[end..].starts_with(mark) {
            let inner = self.text[start..end].to_string();
            self.replace(start - n..end + n, &inner, false, cx);
            self.selected = start - n..end - n;
        } else {
            let wrapped = format!("{mark}{}{mark}", &self.text[start..end]);
            self.replace(start..end, &wrapped, false, cx);
            self.selected = start + n..end + n;
            if start == end {
                self.vim_start_insert(cx);
            }
        }
        self.suggest = None;
    }

    fn newline(&mut self, cx: &mut Context<Self>) {
        let head = self.selected.start;
        let line = self.line_of(head);
        let start = self.starts[line];
        let plain = matches!(self.contexts[line].block, Block::Normal | Block::Quote { .. });
        let prefix = markdown::continuation(self.line_text(line)).filter(|_| plain && self.selected.is_empty());
        match prefix {
            Some((_, true)) if head == self.line_end(line) => self.replace(start..head, "", false, cx),
            Some((prefix, _)) if head - start >= prefix.trim_end().len() => {
                self.replace(head..head, &format!("\n{prefix}"), false, cx)
            }
            _ => {
                let text = self.line_text(line);
                let indent = &text[..text.len() - text.trim_start().len()];
                let indent = &indent[..indent.len().min(head - start)];
                let text = format!("\n{indent}");
                self.input(self.selected.clone(), &text, false, cx);
            }
        }
    }

    pub(crate) fn shift_lines(&mut self, deeper: bool, cx: &mut Context<Self>) {
        let (first, last) = (self.line_of(self.selected.start), self.line_of(self.selected.end));
        let single = first == last;
        if deeper && single && markdown::continuation(self.line_text(first)).is_none() {
            return self.replace(self.selected.clone(), "    ", false, cx);
        }
        let range = self.starts[first]..self.line_end(last);
        let shifted: Vec<String> = self.text[range.clone()]
            .split('\n')
            .map(|line| match deeper {
                true if line.is_empty() => String::new(),
                true => format!("    {line}"),
                false if line.starts_with('\t') => line[1..].to_string(),
                false => line[line.bytes().take(4).take_while(|b| *b == b' ').count()..].to_string(),
            })
            .collect();
        let shifted = shifted.join("\n");
        let (old, new) = (range.len(), shifted.len());
        if old == new {
            return;
        }
        let selected = self.selected.clone();
        self.replace(range.clone(), &shifted, false, cx);
        self.selected = if single {
            let head = (selected.end + new).saturating_sub(old).max(range.start);
            let head = self.boundary(head);
            head..head
        } else {
            range.start..range.start + new
        };
    }

    /// Puts `text` in place of the selection.
    pub fn insert(&mut self, text: &str, cx: &mut Context<Self>) {
        self.input(self.selected.clone(), text, false, cx);
    }

    fn toggle_task(&mut self, line: usize, cx: &mut Context<Self>) {
        let text = self.line_text(line);
        let start = self.starts[line];
        let selected = self.selected.clone();
        let parsed = markdown::parse(text, line, &self.contexts[line], None, false, &|_| true);
        if let Some(Marker::Task(done, at)) = parsed.marker {
            self.replace(start + at..start + at + 1, if done { " " } else { "x" }, false, cx);
            self.selected = selected;
        }
    }

    pub(crate) fn update_suggestions(&mut self) {
        self.suggest = None;
        let Some(links) = self.links.clone().filter(|_| self.selected.is_empty() && !self.reading) else { return };
        let head = self.head();
        let start = self.starts[self.line_of(head)];
        let before = &self.text[start..head];
        if let Some(hash) = before.rfind('#')
            && before[..hash].chars().next_back().is_none_or(char::is_whitespace)
            && !matches!(self.contexts[self.line_of(head)].block, Block::Code { .. } | Block::Math { .. } | Block::Front)
        {
            let query = &before[hash + 1..];
            let typing = !query.is_empty() && query.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'));
            let items = if typing { (links.complete)(query, Complete::Tag) } else { vec![] };
            // Nothing is in the way of Enter when the tag is all there.
            if !items.is_empty() && !items.iter().any(|item| item == query) {
                self.suggest = Some(Suggest { from: start + hash + 1, kind: Complete::Tag, items, selected: 0 });
                return;
            }
        }
        let Some(open) = before.rfind("[[") else { return };
        let query = &before[open + 2..];
        if query.contains("]]") || query.contains(['|', '#']) {
            return;
        }
        let kind = if before[..open].ends_with('!') { Complete::Picture } else { Complete::Note };
        let items = (links.complete)(query, kind);
        if !items.is_empty() {
            self.suggest = Some(Suggest { from: start + open + 2, kind, items, selected: 0 });
        }
    }

    fn accept_suggestion(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(suggest) = self.suggest.take() else { return };
        let Some(item) = suggest.items.get(index) else { return };
        let head = self.head();
        if suggest.kind == Complete::Tag {
            self.replace(suggest.from..head, item, false, cx);
            self.suggest = None;
            return;
        }
        let line_end = self.line_end(self.line_of(head));
        let end = if self.text[head..line_end].starts_with("]]") { head + 2 } else { head };
        self.replace(suggest.from..end, &format!("{item}]]"), false, cx);
        self.suggest = None;
    }

    // ---- movement ---------------------------------------------------------

    pub(crate) fn target(&mut self, to: Move, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let head = self.head();
        if !matches!(to, Move::Up | Move::Down | Move::PageUp | Move::PageDown) {
            self.goal_x = None;
        }
        if let Some(cell) = self.cell_at(head)
            && !matches!(to, Move::Up | Move::Down | Move::PageUp | Move::PageDown | Move::Top | Move::Bottom)
        {
            let plain = if matches!(to, Move::Home | Move::End) { head } else { self.plain_target(to, window, cx) };
            return self.cell_target(&cell, to, plain);
        }
        self.plain_target(to, window, cx)
    }

    /// `target` without regard for table cells.
    fn plain_target(&mut self, to: Move, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let head = self.head();
        let line = self.line_of(head);
        match to {
            Move::Left => {
                self.text[..head].grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
            }
            Move::Right => {
                self.text[head..].graphemes(true).next().map_or(head, |g| head + g.len())
            }
            Move::WordLeft => {
                let words = self.text[..head].split_word_bound_indices().rev();
                words.into_iter().find(|(_, w)| !w.trim().is_empty()).map_or(0, |(i, _)| i)
            }
            Move::WordRight => self.text[head..]
                .split_word_bound_indices()
                .find(|(_, w)| !w.trim().is_empty())
                .map_or(self.text.len(), |(i, w)| head + i + w.len()),
            Move::Home => {
                // First to the start of the content, then to the start of the line.
                let start = self.starts[line];
                let first = match self.contexts.get(line) {
                    Some(ctx) => markdown::parse(self.line_text(line), line, ctx, None, true, &|_| true).content_start(),
                    None => 0,
                };
                if head == start + first { start } else { start + first.min(self.line_end(line) - start) }
            }
            Move::End => self.line_end(line),
            Move::Top => 0,
            Move::Bottom => self.text.len(),
            Move::Up | Move::Down | Move::PageUp | Move::PageDown => {
                self.layout(self.width, window, cx);
                let caret = self.caret_bounds(head);
                let x = *self.goal_x.get_or_insert(caret.origin.x);
                let page = self.scroll.bounds().size.height * 0.85;
                let start = self.starts[line];
                let row = &self.rows[line];
                let visual = row.visual_of(head - start);
                let land = |line: usize, visual: usize| {
                    let row = &self.rows[line];
                    self.boundary(self.starts[line] + row.hit_visual(visual, x - row.x))
                };
                // The first or last line of text in a row, or in the table cell under the caret.
                let enter = |line: usize, top: bool| {
                    let row = &self.rows[line];
                    let mut found = row.visuals_at(x - row.x);
                    land(line, if top { found.start } else { found.next_back().unwrap_or(0) })
                };
                let beside = |line: usize| row.visuals.get(line).is_some_and(|v| v.x == row.visuals[visual].x);
                let is_rule = |line: usize| self.rows.get(line).is_some_and(|row| row.line.kind == Kind::TableRule);
                let above = line.checked_sub(1).and_then(|l| if is_rule(l) { l.checked_sub(1) } else { Some(l) });
                let below = line + 1 + is_rule(line + 1) as usize;
                // Arrow keys go by visual line, so padding between rows cannot trap the caret.
                match to {
                    Move::Up if visual > 0 && beside(visual - 1) => land(line, visual - 1),
                    Move::Up => above.map_or(0, |line| enter(line, false)),
                    Move::Down if beside(visual + 1) => land(line, visual + 1),
                    Move::Down if below >= self.rows.len() => self.text.len(),
                    Move::Down => enter(below, true),
                    Move::PageUp if caret.top() < page => 0,
                    Move::PageUp => self.offset_in_row(self.row_at(caret.top() - page), point(x, caret.top() - page)),
                    _ => self.offset_in_row(self.row_at(caret.bottom() + page), point(x, caret.bottom() + page)),
                }
            }
        }
    }

    pub(crate) fn row_at(&self, y: Pixels) -> usize {
        self.tops.partition_point(|top| *top <= y).saturating_sub(1).min(self.rows.len().saturating_sub(1))
    }

    /// `at` is relative to the document's origin.
    pub(crate) fn offset_in_row(&self, row: usize, at: Point<Pixels>) -> usize {
        // The rule under a table's header is only a line; it takes no clicks.
        let rule = self.rows.get(row).is_some_and(|r| r.line.kind == Kind::TableRule);
        let row = row - rule as usize;
        let Some(r) = self.rows.get(row) else { return 0 };
        let start = self.starts.get(row).copied().unwrap_or(self.text.len());
        self.boundary(start + r.hit(at - point(r.x, self.tops[row] + r.above)))
    }

    fn offset_at(&self, position: Point<Pixels>) -> usize {
        let at = position - self.bounds.origin;
        self.offset_in_row(self.row_at(at.y), at)
    }

    /// Caret rectangle relative to the document's origin.
    pub(crate) fn caret_bounds(&self, offset: usize) -> Bounds<Pixels> {
        let line = self.line_of(offset);
        let Some(row) = self.rows.get(line) else { return Bounds::default() };
        let at = row.caret(offset - self.starts[line]);
        Bounds::new(
            point(row.x + at.x, self.tops[line] + row.above + at.y),
            size(px(1.5), row.line_height),
        )
    }

    // ---- input ------------------------------------------------------------

    fn edit(&mut self, Edit(op): &Edit, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.mode == Mode::Field;
        if let Some(suggest) = &mut self.suggest {
            let n = suggest.items.len();
            match op {
                Op::Go(Move::Down) => suggest.selected = (suggest.selected + 1) % n,
                Op::Go(Move::Up) => suggest.selected = (suggest.selected + n - 1) % n,
                Op::Newline | Op::Indent => {
                    let selected = suggest.selected;
                    self.accept_suggestion(selected, cx);
                }
                Op::Cancel => self.suggest = None,
                _ => return self.perform(*op, window, cx),
            }
            return cx.notify();
        }
        match op {
            Op::Go(Move::Up) if field => cx.emit(Event::Previous),
            Op::Go(Move::Down) if field => cx.emit(Event::Next),
            Op::Newline if field => cx.emit(Event::Submit),
            Op::Cancel => cx.emit(Event::Cancel),
            Op::Indent | Op::Outdent | Op::Bold | Op::Italic | Op::Code | Op::ToggleTask | Op::InsertTable | Op::Insert(_) | Op::Table(_) if field => {}
            _ => self.perform(*op, window, cx),
        }
    }

    pub fn perform(&mut self, op: Op, window: &mut Window, cx: &mut Context<Self>) {
        if self.reading && !matches!(op, Op::Go(_) | Op::Copy | Op::SelectAll) {
            return;
        }
        match op {
            Op::Go(to) if self.reading => {
                let page = self.scroll.bounds().size.height;
                let by = match to {
                    Move::Up => px(48.),
                    Move::Down => px(-48.),
                    Move::PageUp => page * 0.85,
                    Move::PageDown => page * -0.85,
                    Move::Home | Move::Top => self.scroll.max_offset().y,
                    Move::End | Move::Bottom => -self.scroll.max_offset().y,
                    _ => px(0.),
                };
                self.scroll_by(by);
                cx.notify();
            }
            Op::Go(to) => {
                let collapse = !self.selected.is_empty();
                let offset = match to {
                    Move::Left if collapse => self.selected.start,
                    Move::Right if collapse => self.selected.end,
                    _ => self.target(to, window, cx),
                };
                if !collapse && self.leave_table(to, offset, cx) {
                    return;
                }
                self.set_head(offset, false, cx);
                self.suggest = None;
            }
            Op::Select(to) => {
                let offset = self.target(to, window, cx);
                self.set_head(offset, true, cx);
            }
            Op::Erase(to) => {
                let mut range = self.selected.clone();
                if range.is_empty() {
                    let head = self.head();
                    if to == Move::Left && self.erase_marker(cx) {
                        return;
                    }
                    let other = self.plain_target(to, window, cx);
                    range = self.erase_range(other, cx);
                    if to == Move::Left && self.text[..head].ends_with("[[") && self.text[head..].starts_with("]]") {
                        range = head - 1..head + 2;
                    }
                }
                if !range.is_empty() {
                    self.input(range, "", false, cx);
                }
            }
            Op::SelectAll => match self.cell_at(self.head()).map(|cell| cell.text) {
                // First the cell, then everything.
                Some(cell) if !cell.is_empty() && self.selected != cell && !self.reading => {
                    self.selected = cell;
                    self.reversed = false;
                    cx.notify();
                }
                _ => self.select_all(cx),
            },
            Op::Newline => {
                if !self.enter_cell(cx) {
                    self.newline(cx);
                }
            }
            Op::Indent | Op::Outdent => {
                if !self.tab_cell(op == Op::Indent, cx) {
                    self.shift_lines(op == Op::Indent, cx);
                }
            }
            Op::Copy | Op::Cut => {
                if !self.selected.is_empty() {
                    let text = self.text[self.selected.clone()].to_string();
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    if op == Op::Cut {
                        self.input(self.selected.clone(), "", false, cx);
                    }
                }
            }
            Op::Paste => {
                let Some(item) = cx.read_from_clipboard() else { return };
                let code = self.contexts.get(self.line_of(self.head())).is_some_and(|c| matches!(c.block, Block::Code { .. }));
                if self.mode == Mode::Document
                    && !code
                    && let Some(images) = pasted_images(&item)
                {
                    cx.emit(Event::Attach(images));
                } else if let Some(text) = item.text() {
                    self.input(self.selected.clone(), &text, false, cx);
                }
            }
            Op::Undo => drop(self.step_history(true, cx)),
            Op::Redo => drop(self.step_history(false, cx)),
            Op::Bold => self.toggle_wrap("**", cx),
            Op::Italic => self.toggle_wrap("*", cx),
            Op::Code => self.toggle_wrap("`", cx),
            Op::InsertTable => self.insert_table(cx),
            Op::Insert(what) => self.insert_markdown(what, cx),
            Op::Table(op) => self.table_op(op, cx),
            Op::ToggleTask => self.toggle_task(self.line_of(self.head()), cx),
            Op::Cancel => {}
        }
    }

    /// Backspace right after a bullet, number or checkbox takes one level off the list.
    fn erase_marker(&mut self, cx: &mut Context<Self>) -> bool {
        let head = self.head();
        let line = self.line_of(head);
        let Some(ctx) = self.contexts.get(line) else { return false };
        let (start, src) = (self.starts[line], self.line_text(line));
        let parsed = markdown::parse(src, line, ctx, None, false, &|_| true);
        if parsed.marker.is_none() || head != start + parsed.content_start() {
            return false;
        }
        if parsed.level > 0 {
            self.shift_lines(false, cx);
        } else {
            let prefix = &src[..head - start];
            let quote = prefix.rfind('>').map_or(0, |i| i + 1);
            let marker = prefix.len() - prefix[quote..].trim_start().len();
            self.replace(start + marker..head, "", false, cx);
        }
        true
    }

    /// Whether the caret is in a table, and if so whether it is in the header.
    pub fn in_table(&self) -> Option<bool> {
        let cell = self.cell_at(self.head())?;
        Some(cell.line == self.contexts[cell.line].group.start)
    }

    pub fn selection(&self) -> Option<&str> {
        self.text.get(self.selected.clone())
    }

    pub fn has_selection(&self) -> bool {
        !self.selected.is_empty()
    }

    fn right_click(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode != Mode::Document {
            return;
        }
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        let picture = self.picture_at(event.position);
        let offset = self.offset_at(event.position);
        if self.selected.is_empty() || offset < self.selected.start || offset > self.selected.end {
            self.goal_x = None;
            self.set_head(offset, false, cx);
            self.reveal = None;
        }
        self.suggest = None;
        cx.emit(Event::Menu(event.position, picture));
    }

    pub(crate) fn scroll_by(&self, by: Pixels) {
        let offset = self.scroll.offset();
        let y = (offset.y + by).min(px(0.)).max(-self.scroll.max_offset().y);
        self.scroll.set_offset(point(offset.x, y));
    }

    fn picture_at(&self, position: Point<Pixels>) -> Option<PathBuf> {
        let at = position - self.bounds.origin;
        let index = self.row_at(at.y);
        let at = at - point(px(0.), *self.tops.get(index)?);
        self.rows[index].images.iter().find(|(_, place)| place.contains(&at)).map(|(path, _)| path.clone())
    }

    /// The link at `position`, and whether a plain click there is for editing instead.
    fn link_at(&self, position: Point<Pixels>) -> Option<(Target, bool)> {
        if let Some(path) = self.picture_at(position) {
            return Some((Target::File(path), true));
        }
        let at = position - self.bounds.origin;
        let index = self.row_at(at.y);
        let row = self.rows.get(index)?;
        let at = at - point(row.x, self.tops[index] + row.above);
        let link = row.line.links.iter().find(|link| {
            row.rects(link.shown.clone()).iter().any(|rect| rect.contains(&at))
        })?;
        Some((link.target.clone(), link.revealed))
    }

    fn task_at(&self, position: Point<Pixels>) -> Option<usize> {
        let at = position - self.bounds.origin;
        let index = self.row_at(at.y);
        let row = self.rows.get(index)?;
        let x = at.x - row.x;
        let hit = matches!(row.line.marker, Some(Marker::Task(..))) && x < px(-2.) && x > px(-28.);
        hit.then_some(index)
    }

    /// A press beside the text acts on the line next to it; one below goes to the end.
    pub fn press_around(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.reading || event.position.y < self.bounds.bottom() {
            return self.mouse_down(event, window, cx);
        }
        window.focus(&self.focus, cx);
        self.goal_x = None;
        self.jump(self.text.len(), cx);
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if let Some(line) = self.task_at(event.position) {
            let reading = std::mem::take(&mut self.reading);
            self.toggle_task(line, cx);
            self.reading = reading;
            self.reveal = None;
            return;
        }
        let before = self.focus.is_focused(window).then(|| self.selected.clone());
        window.focus(&self.focus, cx);
        let follow = event.modifiers.secondary(cx);
        self.pressed_link = self
            .link_at(event.position)
            .filter(|(_, revealed)| (!revealed || follow || self.reading) && !event.modifiers.shift)
            .map(|(target, _)| (target, follow));
        if self.pressed_link.is_some() {
            return;
        }
        let offset = self.offset_at(event.position);
        self.goal_x = None;
        self.dragging = true;
        self.frozen = Some(before);
        let cell = self.cell_at(offset).map(|cell| cell.text);
        match event.click_count {
            2 => {
                let line = self.line_of(offset);
                let within = cell.unwrap_or(self.starts[line]..self.line_end(line));
                let word = self.text[within.clone()].split_word_bound_indices().find(|(i, w)| {
                    let end = within.start + i + w.len();
                    end > offset || end == within.end
                });
                if let Some((i, word)) = word {
                    self.selected = within.start + i..within.start + i + word.len();
                    self.reversed = false;
                }
                self.dragging = false;
            }
            3 => {
                let line = self.line_of(offset);
                self.selected = cell.unwrap_or(self.starts[line]..self.line_end(line));
                self.reversed = false;
                self.dragging = false;
            }
            _ => self.set_head(offset, event.modifiers.shift, cx),
        }
        self.reveal = None;
        self.suggest = None;
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.dragging && event.pressed_button == Some(MouseButton::Left) {
            let offset = self.offset_at(event.position);
            if offset != self.head() {
                self.set_head(offset, true, cx);
            }
        } else if event.pressed_button.is_none() && self.frozen.is_some() {
            self.release(cx);
        }
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        self.dragging = false;
        if self.frozen.take().is_some() {
            cx.notify();
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        self.release(cx);
        if let Some((target, new_tab)) = self.pressed_link.take()
            && self.link_at(event.position).is_some_and(|(now, _)| now == target)
        {
            cx.emit(Event::Open { target, new_tab });
        }
    }

    // ---- layout -----------------------------------------------------------

    /// Lays out every line, reusing cached rows. Returns the total height.
    pub(crate) fn layout(&mut self, width: Pixels, window: &mut Window, cx: &App) -> Pixels {
        if self.width != width {
            if self.anchor.is_none() && self.reveal.is_none() {
                self.anchor = self.top_of_view();
            }
            self.cache.clear();
            self.tables.clear();
            self.width = width;
        }
        let theme = Theme::get(cx);
        let old = std::mem::take(&mut self.cache);
        let focused = !self.reading && self.focus.is_focused(window);
        let revealing = self.frozen.clone().unwrap_or(Some(self.selected.clone())).filter(|_| focused);
        // Finding shows the Markdown around a place, as what was found may be in there.
        let revealing = revealing.or_else(|| self.find_place().filter(|_| !self.reading));
        let show_syntax = revealing.is_some();
        let selected = revealing.unwrap_or(0..0);
        let lines = self.starts.len();
        let touched = self.line_of(selected.start)..self.line_of(selected.end) + 1;
        let mut y = px(0.);
        self.rows.clear();
        self.tops.clear();
        let old_tables = std::mem::take(&mut self.tables);
        let mut columns: Rc<Vec<Pixels>> = Default::default();
        let mut aligns: Rc<Vec<markdown::Align>> = Default::default();
        for index in 0..lines {
            let start = self.starts[index];
            let src = &self.text[start..self.line_end(index)];
            let ctx = &self.contexts[index];
            let selection = (show_syntax && touched.contains(&index)).then(|| {
                selected.start.max(start) - start..(selected.end - start).min(src.len())
            });
            let touches = show_syntax && touched.start < ctx.group.end && ctx.group.start < touched.end;
            let active = match ctx.block {
                // Tables only show their source while the row under the header is being typed.
                Block::Table { .. } => show_syntax && selected.is_empty() && touched.start == ctx.group.start + 1,
                _ => touches,
            };
            let position = (index - ctx.group.start, ctx.group.end - index);
            if index == ctx.group.start {
                columns = Default::default();
                aligns = Default::default();
                if let Block::Table { columns: count } = ctx.block
                    && !active
                {
                    if ctx.group.start + 1 < lines {
                        aligns = Rc::new(markdown::alignments(self.line_text(ctx.group.start + 1)));
                    }
                    let mut hasher = DefaultHasher::new();
                    (count, &self.text[start..self.line_end(ctx.group.end - 1)]).hash(&mut hasher);
                    let shown = touches.then(|| selected.clone());
                    shown.as_ref().map(|s| (s.start as isize - start as isize, s.end as isize - start as isize)).hash(&mut hasher);
                    let key = hasher.finish();
                    columns = old_tables.get(&key).cloned().unwrap_or_else(|| {
                        Rc::new(self.measure_table(ctx, count, shown, width, theme, window))
                    });
                    self.tables.insert(key, columns.clone());
                }
            }
            let mut hasher = DefaultHasher::new();
            (src, &ctx.block, &selection, active).hash(&mut hasher);
            if ctx.block != Block::Normal {
                position.hash(&mut hasher);
            }
            for column in columns.iter() {
                f32::from(*column).to_bits().hash(&mut hasher);
            }
            for align in aligns.iter() {
                align.hash(&mut hasher);
            }
            let key = hasher.finish();
            let row = self.cache.get(&key).or_else(|| old.get(&key)).cloned().unwrap_or_else(|| {
                let exists = |name: &str| self.links.as_ref().is_none_or(|l| (l.exists)(name));
                let mut line = markdown::parse(src, index, ctx, selection, active, &exists);
                let missing = |p: &markdown::Picture| self.image_path(&p.target).is_none();
                if line.pictures.iter().any(missing) {
                    // Without a picture to show, show what it should have been.
                    line = markdown::parse(src, index, ctx, Some(0..src.len()), active, &exists);
                }
                Rc::new(self.shape(line, index, ctx, width, columns.clone(), &aligns, theme, window))
            });
            self.cache.insert(key, row.clone());
            self.tops.push(y);
            y += row.height;
            self.rows.push(row);
        }
        self.stale = false;
        if let Some((at, below)) = self.anchor {
            let offset = self.scroll.offset();
            self.scroll.set_offset(point(offset.x, (below - self.caret_bounds(at).top()).min(px(0.))));
        }
        y
    }

    /// Column widths for the table `ctx` belongs to, sharing out `width` when it is tight.
    /// `selected` shows some Markdown, which the columns make room for.
    fn measure_table(
        &self,
        ctx: &LineContext,
        count: usize,
        selected: Option<Range<usize>>,
        width: Pixels,
        theme: &Theme,
        window: &Window,
    ) -> Vec<Pixels> {
        let (mut natural, mut least) = (vec![px(36.); count], vec![px(0.); count]);
        let rows = ctx.group.clone().filter(|i| *i != ctx.group.start + 1).flat_map(|index| {
            let (start, end) = (self.starts[index], self.line_end(index));
            let touched = selected.as_ref().filter(|s| s.start <= end && s.end >= start);
            let touched = touched.map(|s| Some(s.start.max(start) - start..s.end.min(end) - start));
            std::iter::once(None).chain(touched).map(move |selection| (index, selection))
        });
        for (index, selection) in rows {
            let line = markdown::parse(self.line_text(index), index, ctx, selection, false, &|_| true);
            let runs: Vec<TextRun> = line.runs.iter().map(|(len, flags)| text_run(*len, *flags, &line.kind, theme)).collect();
            let shaped = window.text_system().shape_line(line.text.clone().into(), TABLE_FONT * self.zoom, &runs, None);
            for (column, cell) in line.cells.iter().enumerate() {
                let span = |from: usize, to: usize| shaped.x_for_index(to) - shaped.x_for_index(from);
                natural[column] = natural[column].max(span(cell.start, cell.end));
                let mut at = cell.start;
                for word in line.text[cell.clone()].split_inclusive(' ') {
                    least[column] = least[column].max(span(at, at + word.trim_end().len()));
                    at += word.len();
                }
            }
            for picture in &line.pictures {
                let Some(column) = picture.column.filter(|c| *c < count) else { continue };
                let Some(path) = self.image_path(&picture.target) else { continue };
                let Some((w, _)) = shown_size(&path) else { continue };
                let want = picture.size.map_or(w, |(w, _)| w);
                natural[column] = natural[column].max(px(want));
                least[column] = least[column].max(px(want.min(64.)));
            }
        }
        let room = width - CELL_PAD * (2 * count) as f32 - px(count as f32);
        let mut widths = share_width(&natural, &least, room);
        for width in &mut widths {
            *width += CELL_PAD * 2.;
        }
        widths
    }

    fn shape(
        &self,
        line: markdown::Line,
        index: usize,
        ctx: &LineContext,
        width: Pixels,
        columns: Rc<Vec<Pixels>>,
        aligns: &[markdown::Align],
        theme: &Theme,
        window: &mut Window,
    ) -> Row {
        let first = index == ctx.group.start;
        let last = index + 1 == ctx.group.end;
        let mut font_size = px(16.);
        let mut line_height = px(25.);
        let (mut above, mut below) = (px(0.), px(0.));
        let mut x = px(line.quote as f32 * 18.);
        match &line.kind {
            Kind::Heading(level) => {
                (font_size, line_height) = [
                    (px(27.), px(36.)),
                    (px(23.), px(32.)),
                    (px(20.), px(29.)),
                    (px(18.), px(27.)),
                    (px(16.5), px(25.)),
                    (px(15.5), px(25.)),
                ][level - 1];
                above = if index == 0 { px(0.) } else { px([18., 14., 10., 8., 6., 6.][level - 1]) };
                below = px(4.);
            }
            Kind::Code | Kind::Fence => {
                font_size = px(14.);
                line_height = px(22.);
                x = px(16.);
            }
            Kind::Front => {
                (font_size, line_height, x) = (px(14.), px(24.), px(16.));
            }
            Kind::TableRow { .. } => {
                (font_size, line_height) = (TABLE_FONT, px(23.));
                (above, below) = (px(6.), px(6.));
            }
            Kind::TableRule => line_height = px(1.),
            Kind::Math => (font_size, line_height) = (px(14.), px(22.)),
            _ => {}
        }
        if let Block::Quote { callout } = &ctx.block {
            if callout.is_some() {
                x += px(if first { 30. } else { 4. });
            }
            above += px(if first { 8. } else { 0. });
            below += px(if last { 8. } else { 0. });
        }
        if line.marker.is_some() {
            x += px(26. + line.level as f32 * 26.);
            below += px(3.);
        }
        font_size *= self.zoom;
        if line.kind != Kind::TableRule {
            line_height *= self.zoom;
        }
        let runs: Vec<TextRun> = line.runs.iter().map(|(len, flags)| text_run(*len, *flags, &line.kind, theme)).collect();
        let mut pieces = Vec::new();
        if let Kind::TableRow { .. } = line.kind {
            let mut left = px(0.);
            for (i, (range, column)) in line.cells.iter().zip(columns.iter()).enumerate() {
                let inner = (*column - CELL_PAD * 2.).max(px(0.));
                let align = aligns.get(i).copied().unwrap_or_default();
                // The spare pixel keeps rounding from wrapping text that just fits.
                let wrap = Some(inner + px(1.));
                pieces.push(Piece {
                    range: range.clone(),
                    x: left + CELL_PAD,
                    wrap,
                    column: Some(i),
                    align: Some((inner, align)),
                });
                left += *column;
            }
        }
        if pieces.is_empty() {
            let wrap = (width - x - px(if line.kind == Kind::Code { 16. } else { 0. })).max(px(40.));
            pieces.push(Piece { range: 0..line.text.len(), x: px(0.), wrap: Some(wrap), column: None, align: None });
        }
        let mut row = Row::new(line, font_size, line_height, &runs, &pieces, window);
        row.columns = columns;
        row.x = x;
        row.above = above;
        row.height += above + below;
        if row.line.kind == Kind::Math {
            if row.line.text.is_empty() {
                row.height = px(0.);
            }
            if let Some(formula) = &row.line.display {
                let full = px(17.) * self.zoom;
                let size = full * (width / formula.width(full).max(px(1.))).min(1.);
                row.height += formula.ascent(size) + formula.descent(size) + px(24.);
                row.display = Some(size);
            }
        }
        if !row.line.pictures.is_empty() {
            if matches!(row.line.kind, Kind::TableRow { .. }) {
                let gap = px(6.);
                let mut row_bottom = row.height;
                for col in 0..row.columns.len() {
                    let pics: Vec<_> = row.line.pictures.iter().filter(|p| p.column == Some(col)).collect();
                    if pics.is_empty() {
                        continue;
                    }
                    let col_left = row.columns[..col].iter().fold(px(0.), |a, b| a + *b) + CELL_PAD;
                    let inner = (row.columns[col] - CELL_PAD * 2.).max(px(1.));
                    let align = aligns.get(col).copied().unwrap_or_default();
                    let empty = row.line.cells.get(col).is_none_or(Range::is_empty);
                    let mut y = if empty {
                        above
                    } else {
                        let text_bottom = row
                            .visuals
                            .iter()
                            .filter(|v| v.column == Some(col))
                            .map(|v| v.top + row.line_height + v.shift)
                            .fold(px(0.), Pixels::max);
                        above + text_bottom + gap
                    };
                    let mut line_items: Vec<(PathBuf, Size<Pixels>)> = Vec::new();
                    let mut line_w = px(0.);
                    let mut tallest = px(0.);
                    let flush = |items: &mut Vec<(PathBuf, Size<Pixels>)>, line_w: Pixels, y: Pixels, out: &mut Vec<(PathBuf, Bounds<Pixels>)>| {
                        let shift_x = match align {
                            markdown::Align::Center => ((inner - line_w) / 2.).max(px(0.)),
                            markdown::Align::Right => (inner - line_w).max(px(0.)),
                            markdown::Align::Left => px(0.),
                        };
                        let mut x = col_left + shift_x;
                        for (path, shown) in items.drain(..) {
                            out.push((path, Bounds::new(point(x, y), shown)));
                            x += shown.width + gap;
                        }
                    };
                    let mut placed = false;
                    for picture in pics {
                        let Some(path) = self.image_path(&picture.target) else { continue };
                        let Some((w, h)) = shown_size(&path) else { continue };
                        let shown = match picture.size {
                            Some((w, Some(h))) => size(px(w), px(h)),
                            Some((want, None)) => size(px(want), px(want * h / w)),
                            None => size(px(w), px(h)),
                        };
                        let shown = shown.map(|side| side * (inner / shown.width).min(1.));
                        let next_w = if line_items.is_empty() { shown.width } else { line_w + gap + shown.width };
                        if !line_items.is_empty() && next_w > inner {
                            flush(&mut line_items, line_w, y, &mut row.images);
                            y += tallest + gap;
                            line_w = shown.width;
                            tallest = shown.height;
                        } else {
                            line_w = next_w;
                            tallest = tallest.max(shown.height);
                        }
                        line_items.push((path, shown));
                        placed = true;
                    }
                    if !line_items.is_empty() {
                        flush(&mut line_items, line_w, y, &mut row.images);
                        y += tallest;
                    }
                    if placed {
                        row_bottom = row_bottom.max(y + below);
                    }
                }
                row.height = row_bottom;
            } else {
                // Side by side under the text, wrapping like words.
                let gap = px(8.);
                let room = (width - x).max(px(40.));
                let mut at = point(x, if row.line.text.trim().is_empty() { above } else { row.height - below });
                let mut tallest = px(0.);
                for picture in &row.line.pictures {
                    let Some(path) = self.image_path(&picture.target) else { continue };
                    let Some((w, h)) = shown_size(&path) else { continue };
                    let shown = match picture.size {
                        Some((w, Some(h))) => size(px(w), px(h)),
                        Some((want, None)) => size(px(want), px(want * h / w)),
                        None => size(px(w), px(h)),
                    };
                    let shown = shown.map(|side| side * (room / shown.width).min(1.));
                    if at.x > x && at.x + shown.width > x + room {
                        at = point(x, at.y + tallest + gap);
                        tallest = px(0.);
                    }
                    row.images.push((path, Bounds::new(at + point(px(0.), gap), shown)));
                    at.x += shown.width + gap;
                    tallest = tallest.max(shown.height);
                }
                if !row.images.is_empty() {
                    row.height = at.y + tallest + gap * 2. + below;
                }
            }
        }
        row
    }

    fn image_path(&self, target: &str) -> Option<PathBuf> {
        self.links.as_ref().and_then(|links| (links.image)(target))
    }

    fn field_layout(&mut self, window: &mut Window, cx: &App) -> Pixels {
        let theme = Theme::get(cx);
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let empty = self.text.is_empty();
        let shown = if empty { self.placeholder.to_string() } else { self.text.clone() };
        let run = TextRun {
            len: shown.len(),
            font: style.font(),
            color: if empty { theme.faint } else { style.color },
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shown_len = shown.len();
        // The placeholder is painted like text but holds no positions.
        let mut line = markdown::plain(&shown);
        if empty {
            line = markdown::plain("");
            line.text = shown;
        }
        self.rows = vec![Rc::new(Row::new(
            line,
            font_size,
            line_height,
            &[run],
            &[Piece { range: 0..shown_len, x: px(0.), wrap: None, column: None, align: None }],
            window,
        ))];
        self.tops = vec![px(0.)];
        line_height
    }

    fn utf16_len(&self, offset: usize) -> usize {
        self.text[..self.boundary(offset)].encode_utf16().count()
    }

    fn from_utf16(&self, offset: usize) -> usize {
        let mut count = 0;
        for (i, c) in self.text.char_indices() {
            if count >= offset {
                return i;
            }
            count += c.len_utf16();
        }
        self.text.len()
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.from_utf16(range.start)..self.from_utf16(range.end)
    }
}

/// Size of an image or drawing in a note.
fn shown_size(path: &Path) -> Option<(f32, f32)> {
    if is_drawing(path) { drawing::preview(path).map(|preview| preview.size()) } else { image_size(path) }
}

/// Size of an image as it is shown, going by its content rather than its name.
pub(crate) fn image_size(path: &Path) -> Option<(f32, f32)> {
    use image::ImageDecoder;
    use image::metadata::Orientation::*;
    let reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    let turned = matches!(decoder.orientation(), Ok(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH));
    let (w, h) = if turned { (h, w) } else { (w, h) };
    (w > 0 && h > 0).then_some((w as f32, h as f32))
}

/// The image files a file manager put on the clipboard as text.
fn copied_images(text: &str) -> Option<Vec<Attachment>> {
    let file = |line: &str| {
        let path = match line.strip_prefix("file://") {
            Some(address) => PathBuf::from(crate::vault::decode(address)),
            None => PathBuf::from(line),
        };
        let usable = path.is_absolute() && path.is_file() && image_size(&path).is_some();
        usable.then_some(Attachment::File(path))
    };
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.map(file).collect::<Option<Vec<_>>>().filter(|files| !files.is_empty())
}

/// The images on the clipboard, in a format notes can show.
pub(crate) fn pasted_images(item: &ClipboardItem) -> Option<Vec<Attachment>> {
    let mut found = Vec::new();
    for entry in item.entries() {
        match entry {
            ClipboardEntry::Image(image) if !image.bytes.is_empty() => {
                let ext = match image.format {
                    ImageFormat::Png => "png",
                    ImageFormat::Jpeg => "jpg",
                    ImageFormat::Webp => "webp",
                    ImageFormat::Gif => "gif",
                    ImageFormat::Svg => "svg",
                    _ => {
                        let mut png = std::io::Cursor::new(Vec::new());
                        let decoded = image::load_from_memory(&image.bytes).ok()?;
                        decoded.write_to(&mut png, image::ImageFormat::Png).ok()?;
                        found.push(Attachment::Data { ext: "png", bytes: png.into_inner() });
                        continue;
                    }
                };
                found.push(Attachment::Data { ext, bytes: image.bytes.clone() });
            }
            ClipboardEntry::ExternalPaths(paths) => {
                let images = paths.paths().iter().filter(|path| image_size(path).is_some());
                found.extend(images.cloned().map(Attachment::File));
            }
            _ => {}
        }
    }
    if found.is_empty() { copied_images(&item.text()?) } else { Some(found) }
}

/// The part of `runs` that covers `range`.
fn slice_runs(runs: &[TextRun], range: &Range<usize>) -> Vec<TextRun> {
    let mut at = 0;
    let mut out = Vec::new();
    for run in runs {
        let (start, end) = (at.max(range.start), (at + run.len).min(range.end));
        at += run.len;
        if start < end {
            out.push(TextRun { len: end - start, ..run.clone() });
        }
    }
    out
}

/// Fits columns into `room`. Short columns keep their natural width and long ones split
/// what is left, but none gets less than its longest word unless there is no other way.
fn share_width(natural: &[Pixels], least: &[Pixels], room: Pixels) -> Vec<Pixels> {
    let sum = |widths: &[Pixels]| widths.iter().fold(px(0.), |a, b| a + *b);
    if sum(natural) <= room {
        return natural.to_vec();
    }
    if sum(least) >= room {
        let scale = (room / sum(least).max(px(1.))).max(0.);
        return least.iter().map(|w| (*w * scale).max(px(24.))).collect();
    }
    let mut widths = vec![None; natural.len()];
    let mut room = room;
    loop {
        let open: Vec<usize> = (0..widths.len()).filter(|i| widths[*i].is_none()).collect();
        if open.is_empty() {
            break;
        }
        let share = room / open.len() as f32;
        let fixed = open
            .iter()
            .find(|i| least[**i] > share)
            .map(|i| (*i, least[*i]))
            .or_else(|| open.iter().find(|i| natural[**i] <= share).map(|i| (*i, natural[*i])));
        match fixed {
            Some((i, width)) => {
                widths[i] = Some(width);
                room -= width;
            }
            None => {
                for i in open {
                    widths[i] = Some(share);
                }
            }
        }
    }
    widths.into_iter().flatten().collect()
}

fn text_run(len: usize, flags: u32, kind: &Kind, theme: &Theme) -> TextRun {
    let has = |f: u32| flags & f != 0;
    let mono = has(flag::MONO | flag::CODE);
    let mut font = font(if mono { theme.mono.clone() } else { UI_FONT.into() });
    if mono {
        // Joined signs like != would hide what is being edited.
        font.features = FontFeatures::disable_ligatures();
    }
    if has(flag::BOLD) {
        font.weight = if matches!(kind, Kind::Heading(_)) { FontWeight::BOLD } else { FontWeight::SEMIBOLD };
    }
    if has(flag::ITALIC) {
        font.style = FontStyle::Italic;
    }
    let color = if has(flag::MATH) {
        transparent_black()
    } else if has(flag::SYNTAX | flag::COMMENT) {
        theme.faint
    } else if has(flag::LINK | flag::TAG) {
        if has(flag::MISSING) { theme.accent.opacity(0.6) } else { theme.accent }
    } else if has(flag::ERROR) {
        theme.danger
    } else if has(flag::KEYWORD) {
        theme.accent
    } else if has(flag::STRING) {
        theme.green
    } else if has(flag::NUMBER) {
        theme.gold
    } else if has(flag::CODE) {
        theme.gold
    } else if has(flag::MUTED) {
        theme.muted
    } else {
        theme.text
    };
    TextRun {
        len,
        font,
        color,
        background_color: None,
        underline: (has(flag::LINK) && !has(flag::SYNTAX)).then(|| UnderlineStyle {
            thickness: px(1.),
            color: Some(color.opacity(0.45)),
            wavy: false,
        }),
        strikethrough: has(flag::STRIKE).then(|| StrikethroughStyle { thickness: px(1.), color: Some(color) }),
    }
}

pub fn callout_look(kind: &str, theme: &Theme) -> (Hsla, &'static str) {
    match kind {
        "tip" | "hint" | "important" => (theme.green, "icons/flame.svg"),
        "success" | "check" | "done" => (theme.green, "icons/circle-check.svg"),
        "question" | "help" | "faq" => (theme.gold, "icons/circle-question-mark.svg"),
        "warning" | "caution" | "attention" => (theme.gold, "icons/triangle-alert.svg"),
        "danger" | "error" | "bug" | "failure" => (theme.danger, "icons/triangle-alert.svg"),
        "example" | "idea" => (theme.accent, "icons/lightbulb.svg"),
        "quote" | "cite" => (theme.muted, "icons/quote.svg"),
        _ => (theme.blue, "icons/info.svg"),
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range);
        actual.replace(self.utf16_len(range.start)..self.utf16_len(range.end));
        Some(self.text[range].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.utf16_len(self.selected.start)..self.utf16_len(self.selected.end),
            reversed: self.reversed,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.utf16_len(r.start)..self.utf16_len(r.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.vim_typing() {
            return;
        }
        let range = range.map(|r| self.range_from_utf16(&r)).or(self.marked.take()).unwrap_or(self.selected.clone());
        self.marked = None;
        let document = self.mode == Mode::Document;
        let at_caret = range.is_empty();
        // Typing the second bracket of `[[` closes the link; typing over `]]` steps past it.
        if document && at_caret && text == "]" && self.text[range.start..].starts_with(']') {
            return self.set_head(range.start + 1, false, cx);
        }
        let range = self.input(range, text, true, cx);
        if document && at_caret && text == "[" && self.text[..range.start].ends_with('[') && !self.reading {
            let at = range.start + 1;
            self.replace(at..at, "]]", false, cx);
            self.selected = at..at;
            self.update_suggestions();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.reading || !self.vim_typing() {
            return;
        }
        let range = range.map(|r| self.range_from_utf16(&r)).or(self.marked.take()).unwrap_or(self.selected.clone());
        let placed = self.input(range, text, false, cx);
        let start = placed.start;
        self.marked = (!placed.is_empty()).then_some(placed);
        if let Some(selected) = selected {
            let base = self.utf16_len(start);
            self.selected = self.range_from_utf16(&(base + selected.start..base + selected.end));
        }
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(self.caret_bounds(self.from_utf16(range.start)) + bounds.origin)
    }

    fn character_index_for_point(&mut self, at: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.utf16_len(self.offset_at(at)))
    }

    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.reading && self.vim_typing()
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx).clone();
        let focused = self.focus.is_focused(window);
        let popup = self.suggest.as_ref().filter(|_| focused && !self.rows.is_empty()).map(|suggest| {
            let caret = self.caret_bounds(suggest.from) + self.bounds.origin;
            let items = suggest.items.iter().enumerate().map(|(i, item)| {
                div()
                    .id(i)
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .truncate()
                    .when(i == suggest.selected, |d| d.bg(theme.accent_soft))
                    .hover(|d| d.bg(theme.hover))
                    .child(item.clone())
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.accept_suggestion(i, cx);
                    }))
            });
            deferred(
                anchored().position(caret.bottom_left() + point(px(0.), px(4.))).snap_to_window_with_margin(px(8.)).child(
                    div()
                        .occlude()
                        .w(px(300.))
                        .p_1()
                        .rounded_lg()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.raised)
                        .shadow(vec![popup_shadow(&theme)])
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(theme.text)
                        .children(items),
                ),
            )
            .with_priority(1)
        });
        div()
            .id("editor")
            .w_full()
            .key_context("Editor")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::edit))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, e, _, cx| this.mouse_up(e, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.release(cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::right_click))
            .child(Surface { editor: cx.entity() })
            .children(popup)
    }
}

pub fn popup_shadow(theme: &Theme) -> BoxShadow {
    BoxShadow {
        color: theme.shadow,
        offset: point(px(0.), px(6.)),
        blur_radius: px(24.),
        spread_radius: px(0.),
        inset: false,
    }
}

/// Paints an editor's rows.
struct Surface {
    editor: Entity<Editor>,
}

struct Prepared {
    hitbox: Hitbox,
    visible: Range<usize>,
    images: Vec<AnyElement>,
    /// Sideways shift that keeps the caret of a narrow field visible.
    shift: Pixels,
}

impl Element for Surface {
    type RequestLayoutState = ();
    type PrepaintState = Prepared;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        if self.editor.read(cx).mode == Mode::Field {
            style.size.height = window.line_height().into();
            return (window.request_layout(style, [], cx), ());
        }
        let editor = self.editor.clone();
        let id = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                _ => px(700.),
            });
            let height = editor.update(cx, |editor, cx| editor.layout(width, window, cx));
            size(width, height)
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepared {
        let clip = window.content_mask().bounds;
        let (visible, images, shift) = self.editor.update(cx, |editor, cx| {
            let mut shift = px(0.);
            if editor.mode == Mode::Field {
                editor.field_layout(window, cx);
                let x = editor.caret_bounds(editor.head()).origin.x;
                shift = (x + px(2.) - bounds.size.width).max(px(0.));
            } else {
                editor.layout(bounds.size.width, window, cx);
                editor.anchor = None;
            }
            editor.bounds = Bounds::new(bounds.origin - point(shift, px(0.)), bounds.size);
            if let Some(offset) = editor.reveal.take().filter(|_| editor.mode == Mode::Document) {
                // Scroll just enough to show the caret with a little context.
                let caret = editor.caret_bounds(offset) + bounds.origin;
                let view = editor.scroll.bounds();
                if view.size.height > px(0.) {
                    let margin = px(48.).min(view.size.height / 4.);
                    let over = caret.bottom() + margin - view.bottom();
                    // The find bar covers the top.
                    let bar = if editor.finding.is_some() { px(72.).min(view.size.height / 4.) } else { px(0.) };
                    let under = view.top() + margin + bar - caret.top();
                    if over > px(0.) || under > px(0.) {
                        let by = if over > px(0.) { -over } else { under };
                        let offset = editor.scroll.offset();
                        editor.scroll.set_offset(point(offset.x, (offset.y + by).min(px(0.))));
                        cx.notify();
                    }
                }
            }
            let first = editor.row_at(clip.top() - bounds.top());
            let last = editor.row_at(clip.bottom() - bounds.top()) + 1;
            let visible = first..last.min(editor.rows.len());
            let mut images = Vec::new();
            for i in visible.clone() {
                for (path, at) in &editor.rows[i].images {
                    let element = match is_drawing(path) {
                        true => div().w(at.size.width).h(at.size.height).child(drawing::embed(path)).into_any_element(),
                        false => img(path.clone()).w(at.size.width).h(at.size.height).rounded_md().into_any_element(),
                    };
                    images.push((element, bounds.origin + point(px(0.), editor.tops[i]) + at.origin, at.size));
                }
            }
            (visible, images, shift)
        });
        let images = images
            .into_iter()
            .map(|(mut element, origin, size)| {
                element.prepaint_as_root(origin, size.map(AvailableSpace::Definite), window, cx);
                element
            })
            .collect();
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        Prepared { hitbox, visible, images, shift }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepared: &mut Prepared,
        window: &mut Window,
        cx: &mut App,
    ) {
        let theme = Theme::get(cx).clone();
        let focus = self.editor.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.editor.clone()), cx);

        let editor = self.editor.read(cx);
        let focused = focus.is_focused(window);
        let position = window.mouse_position();
        let over_link = editor.link_at(position).is_some_and(|(_, revealed)| !revealed || editor.reading);
        let cursor = if over_link || editor.task_at(position).is_some() {
            CursorStyle::PointingHand
        } else {
            CursorStyle::IBeam
        };
        window.set_cursor_style(cursor, &prepared.hitbox);

        let field = editor.mode == Mode::Field;
        let rows: Vec<_> = prepared
            .visible
            .clone()
            .map(|i| {
                let context = editor.contexts.get(i).cloned();
                let start = editor.starts[i];
                let end = editor.line_end(i);
                let selected = (focused && !editor.selected.is_empty()
                    && editor.selected.start <= end
                    && editor.selected.end >= start)
                    .then(|| {
                        let from = editor.selected.start.max(start) - start;
                        let to = editor.selected.end.min(end) - start;
                        (from..to, editor.selected.end > end)
                    });
                let marks = editor.marks(i, cx);
                (i, editor.rows[i].clone(), editor.tops[i], context, selected, marks)
            })
            .collect();
        // With Vim keys, the cursor covers a character outside of insert mode.
        let block = editor.vim_block().filter(|_| focused).map(|range| {
            let (from, to) = (editor.caret_bounds(range.start), editor.caret_bounds(range.end));
            let width = if to.top() == from.top() && to.left() > from.left() { to.left() - from.left() } else { px(8.) };
            let place = Bounds::new(from.origin + point(px(0.), from.size.height * 0.1), size(width, from.size.height * 0.8));
            (editor.line_of(range.start), place + editor.bounds.origin)
        });
        let caret = (focused && block.is_none() && !editor.reading && editor.caret_on && (editor.selected.is_empty() || field))
            .then(|| editor.caret_bounds(editor.head()) + editor.bounds.origin);
        let marked = editor.marked.clone().map(|r| (editor.caret_bounds(r.start), editor.caret_bounds(r.end)));
        let origin = bounds.origin - point(prepared.shift, px(0.));
        // An outline marks the table cell being edited.
        let cell = editor.cell_at(editor.head()).filter(|_| focused && !editor.reading && editor.selected.is_empty());
        let cell = cell.and_then(|cell| {
            let (row, top) = (editor.rows.get(cell.line)?, *editor.tops.get(cell.line)?);
            let width = *row.columns.get(cell.column)?;
            let left = row.columns[..cell.column].iter().fold(px(0.), |a, b| a + *b);
            // The header has its own top border; other rows share that of the row above.
            let up = if editor.contexts[cell.line].group.start == cell.line { px(0.) } else { px(1.) };
            Some(Bounds::new(origin + point(left, top - up), size(width + px(1.), row.height + up)))
        });

        // Fields clip their own overflow; documents rely on the scroll container.
        let mask = field.then(|| ContentMask { bounds });
        window.with_content_mask(mask, |window| {
            for (index, row, top, context, selected, marks) in &rows {
                let row_bounds = Bounds::new(origin + point(px(0.), *top), size(bounds.size.width, row.height));
                if let Some(context) = context {
                    paint_backdrop(row, *index, context, row_bounds, &theme, window, cx);
                }
                let text_origin = row_bounds.origin + point(row.x, row.above);
                let mut at = 0;
                for (len, flags) in &row.line.runs {
                    let range = at..at + len;
                    at += len;
                    let color = match flags {
                        f if f & flag::SYNTAX != 0 => continue,
                        f if f & flag::CODE != 0 => theme.code_bg,
                        f if f & flag::MARK != 0 => theme.highlight,
                        f if f & flag::TAG != 0 => theme.accent_soft,
                        _ => continue,
                    };
                    for rect in row.rects(range) {
                        let rect = Bounds::new(
                            text_origin + rect.origin + point(px(-2.), px(2.)),
                            rect.size + size(px(4.), px(-4.)),
                        );
                        window.paint_quad(fill(rect, color).corner_radii(px(5.)));
                    }
                }
                for (mark, now) in marks {
                    let shown = row.line.to_shown(mark.start)..row.line.to_shown(mark.end);
                    for rect in row.rects(shown) {
                        let color = if *now { theme.accent.opacity(0.5) } else { theme.highlight };
                        window.paint_quad(fill(rect + text_origin, color).corner_radii(px(3.)));
                    }
                }
                if let Some((range, past_end)) = selected {
                    let shown = row.line.to_shown(range.start)..row.line.to_shown(range.end);
                    for rect in row.rects(shown) {
                        window.paint_quad(fill(rect + text_origin, theme.selection));
                    }
                    if *past_end {
                        let end = row.caret(range.end);
                        let tail = Bounds::new(text_origin + end, size(px(6.), row.line_height));
                        window.paint_quad(fill(tail, theme.selection));
                    }
                }
                if let Some((_, block)) = block.filter(|(line, _)| line == index) {
                    window.paint_quad(fill(block, theme.accent.opacity(0.6)).corner_radii(px(2.)));
                }
                for visual in &row.visuals {
                    let at = text_origin + point(visual.x, visual.top + visual.shift);
                    visual.text.paint(at, row.line_height, TextAlign::Left, None, window, cx).ok();
                }
                for (shown, formula, flags) in &row.line.maths {
                    let Some(room) = row.rects(shown.clone()).into_iter().next() else { continue };
                    // Shrink what is wider than the whole note; otherwise split the rounding error.
                    let width = formula.width(row.font_size);
                    let font_size = row.font_size * (room.size.width / width.max(px(1.)) + 0.05).min(1.);
                    let slack = (room.size.width - formula.width(font_size)).max(px(0.)) / 2.;
                    let slack = if flags & flag::MONO != 0 { px(0.) } else { slack };
                    let color = match flags {
                        f if f & (flag::LINK | flag::TAG) != 0 => theme.accent,
                        f if f & flag::MUTED != 0 => theme.muted,
                        _ => theme.text,
                    };
                    let at = text_origin + room.origin + point(slack, row.baseline());
                    formula.paint(at, font_size, color, window, cx);
                }
                if let (Some(formula), Some(font_size)) = (&row.line.display, row.display) {
                    let x = (bounds.size.width - formula.width(font_size)).max(px(0.)) / 2.;
                    let y = row.height - px(12.) - formula.descent(font_size);
                    formula.paint(row_bounds.origin + point(x, y), font_size, theme.text, window, cx);
                }
            }
            for image in &mut prepared.images {
                image.paint(window, cx);
            }
            if let Some(cell) = cell {
                window.paint_quad(quad(cell, px(2.), transparent_black(), px(1.5), theme.accent, BorderStyle::Solid));
            }
            if let Some((from, to)) = marked {
                let line = Bounds::from_corners(origin + from.bottom_left(), origin + to.bottom_left() + point(px(0.), px(1.)));
                window.paint_quad(fill(line, theme.accent));
            }
            if let Some(mut caret) = caret {
                let trim = caret.size.height * 0.1;
                caret.origin.y += trim;
                caret.size.height -= trim * 2.;
                window.paint_quad(fill(caret, theme.accent));
            }
        });

        // Dragging a selection continues outside the text.
        let editor = self.editor.downgrade();
        let hitbox = prepared.hitbox.clone();
        let last_hand = RefCell::new(over_link);
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            editor
                .update(cx, |editor, cx| {
                    editor.mouse_move(event, cx);
                    if hitbox.is_hovered(window) {
                        let link = editor.link_at(event.position);
                        let hand = link.is_some_and(|(_, revealed)| !revealed || editor.reading) || editor.task_at(event.position).is_some();
                        if last_hand.replace(hand) != hand {
                            cx.notify();
                        }
                    }
                })
                .ok();
        });
    }
}

/// Everything behind and beside the text: code panels, quote bars, bullets, checkboxes.
fn paint_backdrop(
    row: &Row,
    index: usize,
    ctx: &LineContext,
    bounds: Bounds<Pixels>,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) {
    let first = index == ctx.group.start;
    let last = index + 1 == ctx.group.end;
    let rounded = |r: f32| Corners {
        top_left: px(if first { r } else { 0. }),
        top_right: px(if first { r } else { 0. }),
        bottom_left: px(if last { r } else { 0. }),
        bottom_right: px(if last { r } else { 0. }),
    };
    let line = |x: Pixels, y: Pixels, w: Pixels, h: Pixels| Bounds::new(bounds.origin + point(x, y), size(w, h));
    let small_text = |text: String, window: &mut Window| {
        let run = TextRun {
            len: text.len(),
            font: font(UI_FONT),
            color: theme.faint,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window.text_system().shape_line(text.into(), px(12.), &[run], None)
    };
    match &ctx.block {
        Block::Code { lang } => {
            window.paint_quad(fill(bounds, theme.code_bg).corner_radii(rounded(8.)));
            if first && !lang.is_empty() {
                let label = small_text(lang.to_string(), window);
                let at = bounds.top_right() - point(label.width() + px(12.), px(-6.));
                label.paint(at, px(16.), TextAlign::Left, None, window, cx).ok();
            }
        }
        Block::Front => {
            window.paint_quad(fill(bounds, theme.panel).corner_radii(rounded(8.)));
        }
        Block::Table { .. } => {
            if matches!(row.line.kind, Kind::TableRow { .. } | Kind::TableRule) {
                let total = row.columns.iter().fold(px(1.), |a, b| a + *b);
                if first {
                    window.paint_quad(fill(line(px(0.), px(0.), total, bounds.size.height), theme.panel));
                    window.paint_quad(fill(line(px(0.), px(0.), total, px(1.)), theme.border));
                }
                window.paint_quad(fill(line(px(0.), bounds.size.height - px(1.), total, px(1.)), theme.border));
                let mut x = px(0.);
                for column in std::iter::once(&px(0.)).chain(row.columns.iter()) {
                    x += *column;
                    window.paint_quad(fill(line(x, px(0.), px(1.), bounds.size.height), theme.border));
                }
            }
        }
        Block::Quote { callout: Some(kind) } => {
            let (color, icon) = callout_look(kind, theme);
            window.paint_quad(fill(bounds, color.opacity(0.1)).corner_radii(rounded(8.)));
            if first {
                let at = line(px(22.), row.above + px(4.), px(17.), px(17.));
                window.paint_svg(at, icon.into(), None, TransformationMatrix::unit(), color, cx).ok();
            }
        }
        Block::Quote { callout: None } => {
            for depth in 0..row.line.quote {
                window.paint_quad(fill(line(px(depth as f32 * 18.), px(0.), px(3.), bounds.size.height), theme.accent));
            }
        }
        Block::Normal | Block::Math { .. } => {}
    }
    if row.line.kind == Kind::Rule {
        window.paint_quad(fill(line(px(0.), bounds.size.height / 2., bounds.size.width, px(1.)), theme.border));
    }
    // Bullets line up with the first line of text, which a tall formula may push down.
    let text_top = row.above + row.visuals[0].shift;
    let base = row.x - px(26.);
    for level in 0..if row.line.marker.is_some() { row.line.level } else { 0 } {
        let guide = line(px(level as f32 * 26. + 9.), px(0.), px(1.), bounds.size.height);
        window.paint_quad(fill(guide, theme.border));
    }
    match &row.line.marker {
        Some(Marker::Bullet) => {
            let dot = line(base + px(7.), text_top + row.line_height / 2. - px(2.5), px(5.), px(5.));
            window.paint_quad(fill(dot, theme.muted).corner_radii(px(2.5)));
        }
        Some(Marker::Number(number)) => {
            let run = text_run(number.len(), flag::MUTED, &Kind::Text, theme);
            let label = window.text_system().shape_line(number.clone().into(), row.font_size, &[run], None);
            let at = bounds.origin + point(row.x - px(7.) - label.width(), text_top);
            label.paint(at, row.line_height, TextAlign::Left, None, window, cx).ok();
        }
        Some(Marker::Task(done, _)) => {
            let at = line(base + px(1.), text_top + (row.line_height - px(16.)) / 2., px(16.), px(16.));
            if *done {
                window.paint_quad(fill(at, theme.accent).corner_radii(px(4.)));
                let tick = Bounds::new(at.origin + point(px(2.), px(2.)), size(px(12.), px(12.)));
                let icon = "icons/check.svg".into();
                window.paint_svg(tick, icon, None, TransformationMatrix::unit(), theme.on_accent, cx).ok();
            } else {
                window.paint_quad(quad(at, px(4.), transparent_black(), px(1.5), theme.faint, BorderStyle::Solid));
            }
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test; // gpui exports a `test` macro of its own

    #[test]
    fn columns_share_the_width() {
        let share = |natural: &[f32], least: &[f32], room: f32| -> Vec<f32> {
            let px = |v: &[f32]| v.iter().map(|w| gpui::px(*w)).collect::<Vec<_>>();
            share_width(&px(natural), &px(least), gpui::px(room)).into_iter().map(f32::from).collect()
        };
        assert_eq!(share(&[100., 200.], &[50., 50.], 400.), [100., 200.]);
        assert_eq!(share(&[100., 900.], &[50., 50.], 400.), [100., 300.]);
        assert_eq!(share(&[500., 900.], &[50., 50.], 400.), [200., 200.]);
        assert_eq!(share(&[500., 900.], &[300., 50.], 400.), [300., 100.]);
        assert_eq!(share(&[500., 900.], &[300., 500.], 400.), [150., 250.]);
    }
}
