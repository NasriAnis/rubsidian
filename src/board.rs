//! The view of a drawing: tools, selecting and changing things, typing text, and the panels.
use crate::drawing::{self, Binding, Bound, Element, Kind, NewPicture, P, Rect, Scene, View, add, dock, length, mul, new_id, random, rotate, sub};
use crate::editor::{Attachment, pasted_images, popup_shadow};
use crate::settings::{Backdrop, DrawingPlace, Settings};
use crate::theme::Theme;
use crate::ui::{bind, icon, tip};
use gpui::{prelude::*, *};
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Select,
    Hand,
    /// Sticky notes.
    Note,
    Rectangle,
    Diamond,
    Ellipse,
    Arrow,
    Line,
    Pen,
    Text,
    Eraser,
}

/// Icon, name, tool and key.
const TOOLS: [(&str, &str, Tool, &str); 11] = [
    ("mouse-pointer", "Select", Tool::Select, "v"),
    ("hand", "Move the page", Tool::Hand, "h"),
    ("sticky-note", "Sticky note", Tool::Note, "n"),
    ("square", "Rectangle", Tool::Rectangle, "r"),
    ("diamond", "Diamond", Tool::Diamond, "d"),
    ("circle", "Ellipse", Tool::Ellipse, "o"),
    ("move-right", "Arrow", Tool::Arrow, "a"),
    ("slash", "Line", Tool::Line, "l"),
    ("pencil", "Pen", Tool::Pen, "p"),
    ("type", "Text", Tool::Text, "t"),
    ("eraser", "Eraser", Tool::Eraser, "e"),
];

/// Colors for lines and text, and for insides. Kept as they are on a light page.
const INKS: [&str; 6] = ["#2e2622", "#b9502a", "#9a6b14", "#58793a", "#2f7185", "#7b4b8a"];
const FILLS: [&str; 6] = ["transparent", "#f6d5c5", "#f5e3b5", "#d9e6c8", "#c9e2ea", "#e5d3ea"];
/// Colors of sticky notes. These are the same on a dark page.
const PAPERS: [&str; 6] = ["#fbe08a", "#f8bf8c", "#f4b3b3", "#c6dc9c", "#a8d5e2", "#d2bfe6"];
const STICKY: f64 = 160.;
const WIDTHS: [f64; 3] = [1., 2., 4.];
const DASHES: [&str; 3] = ["solid", "dashed", "dotted"];
const SIZES: [f64; 4] = [16., 20., 28., 40.];
const OPACITIES: [f64; 4] = [100., 75., 50., 25.];
const GRID: f64 = 20.;

/// A change to how things look. Numbers are places in the lists above.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    Ink(usize),
    Fill(usize),
    Paper(usize),
    Width(usize),
    Dash(usize),
    Opacity(usize),
    Size(usize),
    Sketchy(bool),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    Tool(Tool),
    Look(Look),
    Undo,
    Redo,
    Copy,
    Cut,
    Paste,
    Duplicate,
    Delete,
    SelectAll,
    Front,
    Back,
    /// Moves the selection, in steps to the right and down.
    Nudge(i8, i8),
    ZoomIn,
    ZoomOut,
    ActualSize,
    Fit,
    /// Type in what is selected.
    Edit,
    /// Another sticky note beside this one.
    Another,
    Done,
    // While typing.
    Caret { back: bool, word: bool, select: bool },
    CaretLine { up: bool, select: bool },
    CaretEdge { start: bool, select: bool },
    Erase { back: bool, word: bool },
    NewLine,
}

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = drawing, no_json)]
struct Act(Op);

pub fn bind_keys(cx: &mut App) {
    let mut keys = Vec::new();
    for (_, _, tool, key) in TOOLS {
        keys.push(bind(key, Act(Op::Tool(tool)), "Board", cx));
    }
    for (key, op) in [
        ("delete", Op::Delete),
        ("backspace", Op::Delete),
        ("secondary-d", Op::Duplicate),
        ("secondary-shift-z", Op::Redo),
        ("secondary-y", Op::Redo),
        ("secondary-]", Op::Front),
        ("secondary-[", Op::Back),
        ("left", Op::Nudge(-1, 0)),
        ("right", Op::Nudge(1, 0)),
        ("up", Op::Nudge(0, -1)),
        ("down", Op::Nudge(0, 1)),
        ("shift-left", Op::Nudge(-10, 0)),
        ("shift-right", Op::Nudge(10, 0)),
        ("shift-up", Op::Nudge(0, -10)),
        ("shift-down", Op::Nudge(0, 10)),
        ("shift-1", Op::Fit),
        ("enter", Op::Edit),
        ("tab", Op::Another),
        ("escape", Op::Done),
    ] {
        keys.push(bind(key, Act(op), "Board", cx));
    }
    for (key, op) in [
        ("secondary-z", Op::Undo),
        ("secondary-c", Op::Copy),
        ("secondary-x", Op::Cut),
        ("secondary-v", Op::Paste),
        ("secondary-a", Op::SelectAll),
        ("secondary-=", Op::ZoomIn),
        ("secondary-+", Op::ZoomIn),
        ("secondary--", Op::ZoomOut),
        ("secondary-0", Op::ActualSize),
    ] {
        keys.push(bind(key, Act(op), "Board", cx));
        keys.push(bind(key, Act(op), "BoardText", cx));
    }
    let word = if cfg!(target_os = "macos") { "alt" } else { "ctrl" };
    for select in [false, true] {
        let shift = if select { "shift-" } else { "" };
        for (key, back) in [("left", true), ("right", false)] {
            keys.push(bind(&format!("{shift}{key}"), Act(Op::Caret { back, word: false, select }), "BoardText", cx));
            keys.push(bind(&format!("{word}-{shift}{key}"), Act(Op::Caret { back, word: true, select }), "BoardText", cx));
        }
        for (key, up) in [("up", true), ("down", false)] {
            keys.push(bind(&format!("{shift}{key}"), Act(Op::CaretLine { up, select }), "BoardText", cx));
        }
        for (key, start) in [("home", true), ("end", false)] {
            keys.push(bind(&format!("{shift}{key}"), Act(Op::CaretEdge { start, select }), "BoardText", cx));
        }
    }
    for (key, back) in [("backspace", true), ("delete", false)] {
        keys.push(bind(key, Act(Op::Erase { back, word: false }), "BoardText", cx));
        keys.push(bind(&format!("{word}-{key}"), Act(Op::Erase { back, word: true }), "BoardText", cx));
    }
    keys.push(bind("tab", Act(Op::Another), "BoardText", cx));
    keys.push(bind("enter", Act(Op::NewLine), "BoardText", cx));
    keys.push(bind("shift-enter", Act(Op::NewLine), "BoardText", cx));
    keys.push(bind("escape", Act(Op::Done), "BoardText", cx));
    keys.push(bind("secondary-enter", Act(Op::Done), "BoardText", cx));
    cx.bind_keys(keys);
}

pub enum Event {
    /// A pasted picture could not be read.
    Unreadable,
    Changed,
    /// Something was right-clicked.
    Menu(Point<Pixels>),
}

type Elements = Vec<Rc<Element>>;

/// Two views of one drawing share it.
#[derive(Default)]
struct History {
    undo: Vec<Elements>,
    redo: Vec<Elements>,
}

enum Drag {
    None,
    Pan { from: Point<Pixels>, offset: P },
    /// Selects what the box surrounds, along with what was selected before.
    Box { from: P, to: P, before: Vec<String> },
    Move { from: P, moved: bool },
    Create { id: String, from: P },
    Pen { id: String },
    /// Pulls a handle: -1, 0 or 1 to each side.
    Resize { way: (i8, i8) },
    /// From the angle the mouse was at.
    Turn { from: f64 },
    /// Moves a point of a line. A half is a new one, between two others.
    Joint { id: String, half: usize, moved: bool },
    Erase { gone: HashSet<String>, last: P },
    Text,
}

/// The text that is being typed.
struct Typing {
    id: String,
    selected: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    undo: Vec<(String, Range<usize>)>,
}

impl Typing {
    fn head(&self) -> usize {
        if self.reversed { self.selected.start } else { self.selected.end }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Handle {
    Resize(i8, i8),
    Turn,
    /// Adds a shape on this side, or pulls out an arrow.
    Grow(i8, i8),
    Joint(usize),
}

pub struct Board {
    pub focus: FocusHandle,
    scene: Scene,
    /// The file is not a drawing. It is not to be touched.
    broken: bool,
    history: Rc<RefCell<History>>,
    selected: Vec<String>,
    tool: Tool,
    /// How the next thing will look.
    style: Element,
    paper: usize,
    backdrop: Backdrop,
    grid: bool,
    /// Set while an arrow is pulled out of the side of a shape: the shape, the side, and where
    /// that began.
    growing: Option<(String, (i8, i8), P)>,
    view: View,
    /// Where to go once the size of the view is known.
    pending: Option<DrawingPlace>,
    placed: bool,
    drag: Drag,
    /// How everything was before the change that is going on.
    before: Option<Elements>,
    typing: Option<Typing>,
    /// The shape an arrow would stick to if it was let go now.
    target: Option<String>,
    hover: Option<Handle>,
    space: bool,
    pointer: P,
    _blur: Subscription,
}

impl EventEmitter<Event> for Board {}

impl Board {
    pub fn new(text: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let blur = cx.on_blur(&focus, window, |this, window, cx| {
            this.space = false;
            this.stop_typing(window, cx);
        });
        let scene = Scene::parse(text);
        Board {
            focus,
            broken: scene.is_none(),
            scene: scene.unwrap_or_default(),
            history: Default::default(),
            selected: vec![],
            tool: Tool::Select,
            style: Element { roundness: Some(json!({ "type": 3 })), font_size: Some(SIZES[1]), ..Default::default() },
            paper: 0,
            backdrop: Backdrop::Dots,
            grid: false,
            growing: None,
            view: View { bounds: Bounds::default(), offset: [0., 0.], zoom: 1. },
            pending: None,
            placed: false,
            drag: Drag::None,
            before: None,
            typing: None,
            target: None,
            hover: None,
            space: false,
            pointer: [0., 0.],
            _blur: blur,
        }
    }

    /// Settings that concern drawings.
    pub fn configure(&mut self, settings: &Settings, cx: &mut Context<Self>) {
        self.style.roughness = if settings.sketchy { 1. } else { 0. };
        (self.backdrop, self.grid) = (settings.backdrop, settings.grid);
        cx.notify();
    }

    pub fn is_broken(&self) -> bool {
        self.broken
    }

    pub fn to_text(&self) -> String {
        self.scene().to_text()
    }

    pub fn count(&self) -> usize {
        self.scene.elements.iter().filter(|e| e.container_id.is_none()).count()
    }

    pub fn zoom(&self) -> f64 {
        self.view.zoom
    }

    pub fn is_typing(&self) -> bool {
        self.typing.is_some()
    }

    pub fn has_selection(&self) -> bool {
        !self.selected.is_empty()
    }

    /// Takes over what another program wrote.
    pub fn load(&mut self, text: &str, cx: &mut Context<Self>) {
        let scene = Scene::parse(text);
        self.broken = scene.is_none();
        self.scene = scene.unwrap_or_default();
        self.history.take();
        self.reset(cx);
    }

    /// Shows the drawing that `other` shows, at the same place and with the same undo steps.
    pub fn join(&mut self, other: &Board) {
        self.scene = other.scene.clone();
        self.broken = other.broken;
        self.history = other.history.clone();
        self.pending = other.place();
    }

    /// Takes over a change made in another view of the same drawing.
    pub fn mirror(&mut self, other: Scene, cx: &mut Context<Self>) {
        self.scene = other;
        self.reset(cx);
    }

    /// The drawing, without what the mouse is still in the middle of.
    pub fn scene(&self) -> Scene {
        let mut scene = self.scene.clone();
        if let Some(before) = self.before.as_ref().filter(|_| self.typing.is_none()) {
            scene.elements = before.clone();
        }
        scene
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.typing = None;
        self.before = None;
        self.drag = Drag::None;
        self.growing = None;
        self.target = None;
        self.keep_selection();
        cx.notify();
    }

    fn keep_selection(&mut self) {
        let there: HashSet<&str> = self.scene.elements.iter().map(|e| e.id.as_str()).collect();
        self.selected.retain(|id| there.contains(id.as_str()));
    }

    /// The middle of what is on screen, so that it holds in a window of another size.
    pub fn place(&self) -> Option<DrawingPlace> {
        if !self.placed {
            return self.pending.clone();
        }
        let [x, y] = self.view.area().center();
        Some(DrawingPlace { x, y, zoom: self.view.zoom })
    }

    pub fn go_back_to(&mut self, place: DrawingPlace, cx: &mut Context<Self>) {
        self.pending = Some(place);
        self.placed = false;
        cx.notify();
    }

    fn center_on(&mut self, center: P, zoom: f64) {
        self.view.zoom = if zoom.is_finite() { zoom.clamp(0.05, 20.) } else { 1. };
        let half = mul(self.view.area().size(), 0.5);
        self.view.offset = sub(center, half);
    }

    fn fit(&mut self) {
        let Some(area) = self.scene.extent() else { return self.center_on([0., 0.], 1.) };
        let ([w, h], size) = (area.size(), self.view.bounds.size);
        // Leave room for the panels.
        let room = (f64::from(size.width) - 80.).max(80.) / w.max(1.);
        let zoom = room.min((f64::from(size.height) - 170.).max(80.) / h.max(1.)).min(1.);
        self.center_on(area.center(), zoom);
    }

    fn resized(&mut self, bounds: Bounds<Pixels>) {
        let old = self.view.bounds;
        if old == bounds {
            return;
        }
        let center = self.view.area().center();
        self.view.bounds = bounds;
        if !self.placed {
            self.placed = true;
            match self.pending.take() {
                Some(place) => self.center_on([place.x, place.y], place.zoom),
                None => self.fit(),
            }
        } else if old.size != bounds.size {
            self.center_on(center, self.view.zoom);
        }
    }

    fn zoom_at(&mut self, zoom: f64, at: Point<Pixels>, cx: &mut Context<Self>) {
        let fixed = self.view.from_screen(at);
        self.view.zoom = zoom.clamp(0.05, 20.);
        let now = self.view.from_screen(at);
        self.view.offset = add(self.view.offset, sub(fixed, now));
        cx.notify();
    }

    // ---- elements ---------------------------------------------------------

    fn get(&self, id: &str) -> Option<&Rc<Element>> {
        self.scene.elements.iter().find(|e| e.id == id)
    }

    fn change(&mut self, id: &str, change: impl FnOnce(&mut Element)) {
        if let Some(element) = self.scene.elements.iter_mut().find(|e| e.id == id) {
            change(Rc::make_mut(element));
        }
    }

    fn label_of(&self, id: &str) -> Option<&Rc<Element>> {
        self.scene.elements.iter().find(|e| e.container_id.as_deref() == Some(id))
    }

    /// `ids` with everything that goes along: grouped things and labels.
    fn with_company(&self, ids: &[String]) -> Vec<String> {
        let ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let chosen = |e: &Element| ids.contains(e.id.as_str());
        let groups: HashSet<&String> =
            self.scene.elements.iter().filter(|e| chosen(e)).filter_map(|e| e.group_ids.last()).collect();
        let member = |e: &Element| chosen(e) || e.group_ids.last().is_some_and(|g| groups.contains(g));
        let members: HashSet<&str> =
            self.scene.elements.iter().filter(|e| member(e)).map(|e| e.id.as_str()).collect();
        let along = |e: &Element| {
            members.contains(e.id.as_str()) || e.container_id.as_deref().is_some_and(|id| members.contains(id))
        };
        self.scene.elements.iter().filter(|e| along(e)).map(|e| e.id.clone()).collect()
    }

    fn select(&mut self, ids: Vec<String>) {
        // Labels are chosen through their shape.
        let ids: Vec<String> = ids
            .into_iter()
            .map(|id| self.get(&id).and_then(|e| e.container_id.clone()).filter(|c| self.get(c).is_some()).unwrap_or(id))
            .collect();
        let all = self.with_company(&ids);
        self.selected = all.into_iter().filter(|id| self.get(id).is_some_and(|e| e.container_id.is_none())).collect();
    }

    fn chosen(&self) -> impl Iterator<Item = &Rc<Element>> {
        self.scene.elements.iter().filter(|e| self.selected.contains(&e.id))
    }

    /// The topmost thing at `p`. What is painted there counts before the empty inside of a shape.
    fn at(&self, p: P) -> Option<&Rc<Element>> {
        let slack = 6. / self.view.zoom;
        let mut within: Option<&Rc<Element>> = None;
        for element in self.scene.elements.iter().rev().filter(|e| !e.locked) {
            match element.hit(p, slack) {
                Some(true) => return Some(element),
                Some(false) => {
                    let area = |e: &Element| e.width * e.height;
                    if within.is_none_or(|best| area(element) < area(best)) {
                        within = Some(element);
                    }
                }
                None => {}
            }
        }
        within
    }

    /// The shape an arrow that ends at `p` sticks to. `other` is its other end.
    fn sticks_at(&self, p: P, other: Option<P>) -> Option<String> {
        let near = |e: &&Rc<Element>| {
            let sticky = e.is_box() || e.kind == Kind::Image || e.kind == Kind::Text && e.container_id.is_none();
            sticky && !e.locked && e.hit(p, 10. / self.view.zoom).is_some()
        };
        let shape = self.scene.elements.iter().rev().find(near)?;
        (other.is_none_or(|other| shape.hit(other, 0.).is_none())).then(|| shape.id.clone())
    }

    /// Brings labels and arrows in line with shapes that changed.
    fn settle(&mut self, ids: &[String], window: &Window, cx: &App) {
        for id in ids {
            self.fit_label(id, window, cx);
        }
        let touched = |b: &Option<Binding>| b.as_ref().is_some_and(|b| ids.contains(&b.element_id));
        let arrows: Vec<String> = (self.scene.elements.iter())
            .filter(|e| e.is_linear() && (touched(&e.start_binding) || touched(&e.end_binding) || ids.contains(&e.id)))
            .map(|e| e.id.clone())
            .collect();
        for id in arrows {
            self.route(&id);
            self.fit_label(&id, window, cx);
        }
    }

    fn fit_label(&mut self, id: &str, window: &Window, cx: &App) {
        let (Some(shape), Some(label)) = (self.get(id), self.label_of(id)) else { return };
        let (mut shape, label) = (shape.clone(), label.id.clone());
        let mut fitted = (**self.get(&label).unwrap()).clone();
        if shape.is_sticky() {
            fitted.fit_sticky([shape.room(), shape.height - 24.], window, cx);
        } else {
            fitted.fit_text(Some(shape.room()), window, cx);
        }
        if shape.is_box() {
            let least = shape.height_for(fitted.height);
            if shape.height < least {
                Rc::make_mut(&mut shape).height = least;
                self.change(id, |e| e.height = least);
            }
            fitted.angle = shape.angle;
        }
        let center = match shape.is_linear() {
            true => middle(&shape.path()),
            false => shape.rect().center(),
        };
        [fitted.x, fitted.y] = sub(center, [fitted.width / 2., fitted.height / 2.]);
        self.change(&label, |e| *e = fitted);
    }

    /// Lets the attached ends of an arrow meet their shapes.
    fn route(&mut self, id: &str) {
        let Some(arrow) = self.get(id).filter(|e| e.is_linear()).cloned() else { return };
        let shape = |b: &Option<Binding>| b.as_ref().and_then(|b| self.get(&b.element_id)).cloned();
        let (start, end) = (shape(&arrow.start_binding), shape(&arrow.end_binding));
        let mut points = arrow.joints();
        let last = points.len().saturating_sub(1);
        if last == 0 || start.is_none() && end.is_none() {
            return;
        }
        let center = |shape: &Rc<Element>| shape.rect().center();
        let toward_start = if last > 1 { points[1] } else { end.as_ref().map_or(points[last], center) };
        let toward_end = if last > 1 { points[last - 1] } else { start.as_ref().map_or(points[0], center) };
        if let Some(p) = start.and_then(|shape| dock(&shape, toward_start)) {
            points[0] = p;
        }
        if let Some(p) = end.and_then(|shape| dock(&shape, toward_end)) {
            points[last] = p;
        }
        self.change(id, |e| e.set_path(&points));
    }

    fn remove(&mut self, ids: &[String]) {
        let ids = self.with_company(ids);
        self.scene.elements.retain(|e| !ids.contains(&e.id));
        self.keep_selection();
    }

    /// Makes what elements say about each other true again.
    fn tidy(&mut self) {
        let mut bound: HashMap<String, Vec<Bound>> = HashMap::new();
        let there: HashSet<String> = self.scene.elements.iter().map(|e| e.id.clone()).collect();
        for element in &mut self.scene.elements {
            let lost = |b: &Option<Binding>| b.as_ref().is_some_and(|b| !there.contains(&b.element_id));
            if lost(&element.start_binding) {
                Rc::make_mut(element).start_binding = None;
            }
            if lost(&element.end_binding) {
                Rc::make_mut(element).end_binding = None;
            }
            if element.container_id.as_ref().is_some_and(|id| !there.contains(id)) {
                Rc::make_mut(element).container_id = None;
            }
            let ends = [&element.start_binding, &element.end_binding].into_iter().flatten().map(|b| &b.element_id);
            for id in ends.chain(&element.container_id) {
                let kind = if element.kind == Kind::Text { "text" } else { "arrow" };
                let list = bound.entry(id.clone()).or_default();
                if list.iter().all(|b| b.id != element.id) {
                    list.push(Bound { id: element.id.clone(), kind: kind.into() });
                }
            }
        }
        for element in &mut self.scene.elements {
            let list = bound.remove(&element.id).unwrap_or_default();
            let known = element.bound_elements.as_deref().unwrap_or(&[]);
            if known.len() != list.len() || !list.iter().all(|b| known.contains(b)) {
                Rc::make_mut(element).bound_elements = Some(list);
            }
        }
    }

    // ---- undo -------------------------------------------------------------

    fn begin(&mut self) {
        if self.before.is_none() {
            self.before = Some(self.scene.elements.clone());
        }
    }

    /// Ends a change that started with `begin`, and makes an undo step of it.
    fn commit(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(before) = self.before.take() else { return };
        self.tidy();
        let old: HashMap<&str, &Rc<Element>> = before.iter().map(|e| (e.id.as_str(), e)).collect();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |t| t.as_millis() as i64);
        let mut changed = before.len() != self.scene.elements.len();
        for (i, element) in self.scene.elements.iter_mut().enumerate() {
            changed |= before.get(i).is_none_or(|e| e.id != element.id);
            if old.get(element.id.as_str()).is_none_or(|old| !Rc::ptr_eq(old, element) && **old != *element) {
                changed = true;
                let element = Rc::make_mut(element);
                element.version += 1;
                element.version_nonce = (random() >> 33) as i64;
                element.updated = now;
            }
        }
        if changed {
            let mut history = self.history.borrow_mut();
            history.undo.push(before);
            if history.undo.len() > 300 {
                history.undo.remove(0);
            }
            history.redo.clear();
            drop(history);
            cx.emit(Event::Changed);
        }
    }

    fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        let mut history = self.history.borrow_mut();
        let History { undo, redo } = &mut *history;
        let (from, to) = if back { (undo, redo) } else { (redo, undo) };
        let Some(elements) = from.pop() else { return };
        to.push(std::mem::replace(&mut self.scene.elements, elements));
        drop(history);
        self.keep_selection();
        cx.emit(Event::Changed);
        cx.notify();
    }

    // ---- commands ---------------------------------------------------------

    pub fn perform(&mut self, op: Op, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let center = self.view.bounds.center();
        match op {
            Op::ZoomIn => return self.zoom_at(self.view.zoom * 1.25, center, cx),
            Op::ZoomOut => return self.zoom_at(self.view.zoom / 1.25, center, cx),
            Op::ActualSize => return self.zoom_at(1., center, cx),
            Op::Fit => return self.fit(),
            _ if self.broken => return,
            _ => {}
        }
        if self.typing.is_some() && self.type_op(op, window, cx) {
            return;
        }
        self.stop_typing(window, cx);
        if !matches!(self.drag, Drag::None) {
            // Finish what the mouse is doing first.
            self.release(window, cx);
        }
        match op {
            Op::Tool(tool) => {
                self.tool = tool;
                if tool != Tool::Select {
                    self.selected.clear();
                }
            }
            Op::Look(look) => self.restyle(look, window, cx),
            Op::Undo => self.step(true, cx),
            Op::Redo => self.step(false, cx),
            Op::Copy => self.copy(cx),
            Op::Cut => {
                self.copy(cx);
                self.delete(cx);
            }
            Op::Paste => self.paste(window, cx),
            Op::Duplicate => {
                let copies = self.scene.elements.iter().filter(|e| self.with_company(&self.selected).contains(&e.id));
                let copies: Vec<Element> = copies.map(|e| (**e).clone()).collect();
                self.insert(copies, [GRID, GRID], window, cx);
            }
            Op::Delete => self.delete(cx),
            Op::SelectAll => {
                self.tool = Tool::Select;
                self.select(self.scene.elements.iter().filter(|e| !e.locked).map(|e| e.id.clone()).collect());
            }
            Op::Front | Op::Back => {
                self.begin();
                let chosen = self.with_company(&self.selected);
                let (mut picked, rest): (Elements, Elements) =
                    self.scene.elements.drain(..).partition(|e| chosen.contains(&e.id));
                self.scene.elements = if op == Op::Front {
                    rest.into_iter().chain(picked).collect()
                } else {
                    picked.extend(rest);
                    picked
                };
                self.commit(cx);
            }
            Op::Nudge(x, y) => {
                self.begin();
                let step = if self.grid && x.abs() < 2 && y.abs() < 2 { GRID } else { 1. };
                self.shift([x as f64 * step, y as f64 * step], window, cx);
                self.commit(cx);
            }
            Op::Edit => {
                if let [id] = &self.selected[..] {
                    self.start_typing_in(&id.clone(), window, cx);
                }
            }
            Op::Another => {
                if let [id] = &self.selected[..]
                    && self.get(id).is_some_and(|e| e.is_sticky())
                {
                    self.grow(&id.clone(), (1, 0), false, window, cx);
                }
            }
            Op::Done => {
                if self.tool != Tool::Select {
                    self.tool = Tool::Select;
                } else if !self.selected.is_empty() {
                    self.selected.clear();
                }
            }
            _ => {}
        }
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        self.begin();
        let ids = std::mem::take(&mut self.selected);
        self.remove(&ids);
        self.commit(cx);
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let ids = self.with_company(&self.selected);
        if ids.is_empty() {
            return;
        }
        let chosen = self.scene.elements.iter().filter(|e| ids.contains(&e.id)).map(|e| &**e);
        // What Excalidraw puts on the clipboard, so things can go from one to the other.
        let data = json!({ "type": "excalidraw/clipboard", "elements": drawing::elements_json(chosen.clone()), "files": self.scene.files_of(chosen) });
        cx.write_to_clipboard(ClipboardItem::new_string(data.to_string()));
    }

    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        let text = item.text().unwrap_or_default();
        let data: Option<Value> = serde_json::from_str(&text).ok();
        let elements = data.as_ref().filter(|data| data["type"] == "excalidraw/clipboard").and_then(|data| {
            serde_json::from_value::<Vec<Element>>(data["elements"].clone()).ok()
        });
        let area = self.view.area();
        let at = if area.contains(self.pointer) { self.pointer } else { area.center() };
        if elements.is_none()
            && let Some(images) = pasted_images(&item)
        {
            return self.paste_pictures(images, at, window, cx);
        }
        match elements {
            Some(elements) => {
                let Some(extent) = drawing::extent(elements.iter()) else { return };
                self.scene.add_files(&data.unwrap()["files"]);
                self.insert(elements, sub(at, extent.center()), window, cx);
            }
            None if !text.trim().is_empty() => {
                let mut element = self.new_text(at);
                element.original_text = Some(text.trim_end().replace("\r\n", "\n"));
                element.fit_text(None, window, cx);
                if element.width > 600. {
                    (element.auto_resize, element.width) = (Some(false), 600.);
                    element.fit_text(None, window, cx);
                }
                self.insert(vec![element], [0., 0.], window, cx);
            }
            None => {}
        }
    }

    /// Reads pictures in the background, then puts them next to each other around `at`.
    fn paste_pictures(&mut self, images: Vec<Attachment>, at: P, window: &mut Window, cx: &mut Context<Self>) {
        let work = cx.background_executor().spawn(async move { images.into_iter().map(NewPicture::read).collect::<Vec<_>>() });
        cx.spawn_in(window, async move |this, cx| {
            let read = work.await;
            this.update_in(cx, |this, window, cx| {
                if this.broken {
                    return;
                }
                // Something else may have been started since.
                this.stop_typing(window, cx);
                if !matches!(this.drag, Drag::None) {
                    this.release(window, cx);
                }
                if read.iter().any(Option::is_none) {
                    cx.emit(Event::Unreadable);
                }
                let room = this.view.area().size();
                let mut elements = Vec::new();
                let mut x = 0.;
                for picture in read.iter().flatten() {
                    let [w, h] = picture.size;
                    let size = mul([w, h], (room[0] * 0.6 / w).min(room[1] * 0.6 / h).min(1.));
                    let file = this.scene.add_picture(picture);
                    elements.push(Element { x, y: -size[1] / 2., ..Element::picture(&file, size) });
                    x += size[0] + GRID;
                }
                let by = this.snap(add(at, [(GRID - x) / 2., 0.]));
                this.insert(elements, by, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Adds elements under new names, and selects them.
    fn insert(&mut self, mut elements: Vec<Element>, by: P, window: &mut Window, cx: &mut Context<Self>) {
        if elements.is_empty() {
            return;
        }
        self.begin();
        let mut names: HashMap<String, String> = HashMap::new();
        for element in &elements {
            names.insert(element.id.clone(), new_id());
            for group in &element.group_ids {
                names.entry(group.clone()).or_insert_with(new_id);
            }
        }
        for element in &mut elements {
            element.id = names[&element.id].clone();
            element.group_ids.iter_mut().for_each(|id| *id = names[id].clone());
            element.container_id = element.container_id.as_ref().and_then(|id| names.get(id).cloned());
            for binding in [&mut element.start_binding, &mut element.end_binding] {
                *binding = binding.take().and_then(|b| Some(Binding { element_id: names.get(&b.element_id)?.clone(), ..b }));
            }
            element.bound_elements = None;
            element.rest.remove("index");
            [element.x, element.y] = add([element.x, element.y], by);
        }
        let ids = elements.iter().map(|e| e.id.clone()).collect();
        self.scene.elements.extend(elements.into_iter().map(Rc::new));
        self.tool = Tool::Select;
        self.select(ids);
        self.settle(&self.selected.clone(), window, cx);
        self.commit(cx);
    }

    fn restyle(&mut self, look: Look, window: &mut Window, cx: &mut Context<Self>) {
        let apply = |e: &mut Element| match look {
            Look::Ink(i) => e.stroke_color = INKS[i].into(),
            Look::Fill(i) => {
                if e.kind != Kind::Text {
                    e.background_color = FILLS[i].into()
                }
            }
            Look::Paper(_) => {}
            Look::Width(i) => e.stroke_width = WIDTHS[i],
            Look::Dash(i) => e.stroke_style = DASHES[i].into(),
            Look::Opacity(i) => e.opacity = OPACITIES[i],
            Look::Size(i) => e.font_size = Some(SIZES[i]),
            Look::Sketchy(on) => e.roughness = if on { 1. } else { 0. },
        };
        match look {
            Look::Paper(i) => self.paper = i,
            _ => apply(&mut self.style),
        }
        if self.selected.is_empty() {
            return;
        }
        self.begin();
        for id in self.with_company(&self.selected) {
            let resized = matches!(look, Look::Size(_)) && self.get(&id).is_some_and(|e| e.kind == Kind::Text);
            if matches!(look, Look::Size(_)) && !resized {
                continue;
            }
            // Sticky notes have a color of their own, and no line.
            let element = self.get(&id).unwrap();
            match (element.is_sticky(), look) {
                (true, Look::Paper(i)) if element.is_box() => self.change(&id, |e| e.background_color = PAPERS[i].into()),
                (true, Look::Opacity(_)) => self.change(&id, apply),
                (true, _) | (_, Look::Paper(_)) => {}
                _ => self.change(&id, apply),
            }
            if resized && self.get(&id).is_some_and(|e| e.container_id.is_none()) {
                self.change(&id, |e| e.fit_text(None, window, cx));
            }
        }
        self.settle(&self.selected.clone(), window, cx);
        self.commit(cx);
    }

    /// Moves the selection away from where it was at the start of the change.
    fn shift(&mut self, by: P, window: &Window, cx: &App) {
        let ids = self.with_company(&self.selected);
        for id in &ids {
            let Some(old) = self.before.iter().flatten().find(|e| e.id == *id).cloned() else { continue };
            // An arrow that is moved away from its shapes lets go of them.
            let stays = |b: &Option<Binding>| b.clone().filter(|b| ids.contains(&b.element_id));
            let (start, end) = (stays(&old.start_binding), stays(&old.end_binding));
            self.change(id, |e| {
                [e.x, e.y] = add([old.x, old.y], by);
                (e.start_binding, e.end_binding) = (start, end);
            });
        }
        self.settle(&ids, window, cx);
    }

    // ---- mouse ------------------------------------------------------------

    fn snap(&self, p: P) -> P {
        if self.grid { p.map(|v| (v / GRID).round() * GRID) } else { p }
    }

    /// Whether what is selected gets a frame, or handles on its points.
    fn line_selected(&self) -> Option<&Rc<Element>> {
        let [id] = &self.selected[..] else { return None };
        self.get(id).filter(|e| e.is_linear() && e.points.as_ref().is_some_and(|p| p.len() < 30))
    }

    /// The frame around the selection, and how it is turned.
    fn frame(&self) -> Option<(Rect, f64)> {
        let margin = 5. / self.view.zoom;
        match &self.selected[..] {
            [] => None,
            [id] => self.get(id).map(|e| (e.rect().grow(margin), e.angle)),
            _ => drawing::extent(self.chosen().map(|e| &**e)).map(|rect| (rect.grow(margin), 0.)),
        }
    }

    /// Handles of the selection, and where they are in the drawing.
    fn handles(&self) -> Vec<(Handle, P)> {
        if self.typing.is_some() || self.tool != Tool::Select {
            return vec![];
        }
        if let Some(line) = self.line_selected() {
            let points = line.joints();
            let mut handles: Vec<_> = points.iter().enumerate().map(|(i, p)| (Handle::Joint(i * 2), *p)).collect();
            let long = |a: P, b: P| length(sub(a, b)) * self.view.zoom > 60.;
            handles.extend(points.windows(2).enumerate().filter(|(_, pair)| long(pair[0], pair[1])).map(|(i, pair)| {
                (Handle::Joint(i * 2 + 1), mul(add(pair[0], pair[1]), 0.5))
            }));
            return handles;
        }
        let Some((rect, angle)) = self.frame() else { return vec![] };
        let ([w, h], center) = (rect.size(), rect.center());
        let at = |x: f64, y: f64| rotate(add(center, [x * w / 2., y * h / 2.]), center, angle);
        let mut handles = vec![];
        for (x, y) in [(-1, -1), (1, -1), (1, 1), (-1, 1)] {
            handles.push((Handle::Resize(x, y), at(x as f64, y as f64)));
        }
        if let [id] = &self.selected[..]
            && let Some(element) = self.get(id)
        {
            if element.is_box() {
                let far = 24. / self.view.zoom;
                for (x, y) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
                    let p = add(at(x as f64, y as f64), rotate([x as f64 * far, y as f64 * far], [0., 0.], angle));
                    handles.push((Handle::Grow(x, y), p));
                }
            }
            if element.is_box() && !element.is_sticky() && w.min(h) * self.view.zoom > 40. {
                for (x, y) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
                    handles.push((Handle::Resize(x, y), at(x as f64, y as f64)));
                }
            }
            let far = 22. / self.view.zoom;
            // Shapes have the place above for adding another.
            let turn = match element.is_box() {
                true => [rect.min[0] - far * 0.8, rect.max[1] + far * 0.8],
                false => [center[0], rect.min[1] - far],
            };
            handles.push((Handle::Turn, rotate(turn, center, angle)));
        }
        handles
    }

    fn handle_at(&self, p: P) -> Option<Handle> {
        let far = |at: P| length(sub(at, p)) * self.view.zoom;
        let near = self.handles().into_iter().map(|(handle, at)| (handle, far(at))).filter(|(_, far)| *far < 9.);
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(handle, _)| handle)
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        cx.stop_propagation();
        cx.notify();
        let p = self.view.from_screen(event.position);
        self.pointer = p;
        let pan = Drag::Pan { from: event.position, offset: self.view.offset };
        if !matches!(self.drag, Drag::None) {
            self.release(window, cx);
        }
        match event.button {
            MouseButton::Middle => return self.drag = pan,
            MouseButton::Right if !self.broken => {
                self.stop_typing(window, cx);
                self.tool = Tool::Select;
                match self.at(p).map(|e| e.id.clone()) {
                    Some(id) if !self.selected.contains(&id) => self.select(vec![id]),
                    None => self.selected.clear(),
                    _ => {}
                }
                return cx.emit(Event::Menu(event.position));
            }
            MouseButton::Left => {}
            _ => return,
        }
        if self.tool == Tool::Hand || self.space || self.broken {
            return self.drag = pan;
        }
        if let Some(typing) = &self.typing {
            if self.get(&typing.id).is_some_and(|e| e.rect().grow(6.).contains(p)) {
                let at = self.offset_at(p, window, cx);
                self.drag = Drag::Text;
                if event.click_count > 1 {
                    let text = self.typed().to_string();
                    let word = text.split_word_bound_indices().map(|(i, w)| i..i + w.len()).find(|r| r.end > at);
                    if let (Some(word), Some(typing)) = (word, &mut self.typing) {
                        (typing.selected, typing.reversed) = (word, false);
                    }
                    return self.drag = Drag::None;
                }
                return self.place_caret(at, event.modifiers.shift, cx);
            }
            self.stop_typing(window, cx);
        }
        let on = self.snap(p);
        match self.tool {
            Tool::Select => self.press(p, event, window, cx),
            Tool::Text => {
                let there = self.at(p).filter(|e| e.kind == Kind::Text || e.is_box()).map(|e| e.id.clone());
                self.tool = Tool::Select;
                match there {
                    Some(id) => self.start_typing_in(&id, window, cx),
                    None => self.start_text(on, window, cx),
                }
            }
            Tool::Note => {
                self.begin();
                let mut note = self.styled(Kind::Rectangle);
                note.make_sticky();
                (note.width, note.height) = (STICKY, STICKY);
                [note.x, note.y] = self.snap(sub(p, [STICKY / 2., STICKY / 2.]));
                (note.stroke_color, note.background_color) = ("transparent".into(), PAPERS[self.paper].into());
                (note.roughness, note.stroke_style, note.fill_style) = (0., "solid".into(), "solid".into());
                let id = note.id.clone();
                self.scene.elements.push(Rc::new(note));
                self.start_typing_in(&id, window, cx);
            }
            Tool::Eraser => {
                self.drag = Drag::Erase { gone: HashSet::new(), last: p };
                self.erase_to(p);
            }
            Tool::Pen => {
                self.begin();
                let mut stroke = self.styled(Kind::Freedraw);
                stroke.set_path(&[p]);
                (stroke.pressures, stroke.simulate_pressure) = (Some(vec![]), Some(true));
                stroke.background_color = "transparent".into();
                self.drag = Drag::Pen { id: stroke.id.clone() };
                self.scene.elements.push(Rc::new(stroke));
            }
            tool => {
                self.begin();
                let mut element = self.styled(match tool {
                    Tool::Diamond => Kind::Diamond,
                    Tool::Ellipse => Kind::Ellipse,
                    Tool::Arrow => Kind::Arrow,
                    Tool::Line => Kind::Line,
                    _ => Kind::Rectangle,
                });
                [element.x, element.y] = on;
                match element.kind {
                    Kind::Arrow | Kind::Line => {
                        element.set_path(&[on, on]);
                        element.roundness = Some(json!({ "type": 2 }));
                        element.background_color = "transparent".into();
                        if element.kind == Kind::Arrow {
                            element.end_arrowhead = Some("arrow".into());
                            element.start_binding = self.sticks_at(p, None).map(binding);
                        }
                    }
                    Kind::Rectangle => element.roundness = Some(json!({ "type": 3 })),
                    Kind::Diamond => element.roundness = Some(json!({ "type": 2 })),
                    _ => element.roundness = None,
                }
                self.drag = Drag::Create { id: element.id.clone(), from: on };
                self.scene.elements.push(Rc::new(element));
            }
        }
    }

    fn styled(&self, kind: Kind) -> Element {
        let Element { id, seed, .. } = Element::new(kind.clone());
        Element { id, seed, kind, roundness: None, font_size: None, ..self.style.clone() }
    }

    fn press(&mut self, p: P, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.handle_at(p) {
            self.begin();
            self.drag = match handle {
                Handle::Resize(x, y) => Drag::Resize { way: (x, y) },
                Handle::Turn => {
                    let way = self.frame().map_or([0., -1.], |(rect, _)| sub(p, rect.center()));
                    Drag::Turn { from: way[0].atan2(-way[1]) }
                }
                Handle::Grow(x, y) => {
                    let id = self.selected[0].clone();
                    let from = self.get(&id).map_or(p, |e| e.rect().center());
                    let mut arrow = self.styled(Kind::Arrow);
                    arrow.set_path(&[from, from]);
                    arrow.roundness = Some(json!({ "type": 2 }));
                    arrow.background_color = "transparent".into();
                    arrow.end_arrowhead = Some("arrow".into());
                    arrow.start_binding = Some(binding(id.clone()));
                    self.growing = Some((id, (x, y), p));
                    let name = arrow.id.clone();
                    self.scene.elements.push(Rc::new(arrow));
                    Drag::Create { id: name, from }
                }
                Handle::Joint(half) => Drag::Joint { id: self.selected[0].clone(), half, moved: false },
            };
            return;
        }
        let hit = self.at(p).map(|e| e.id.clone());
        if event.click_count == 2 {
            return match hit {
                Some(id) => self.start_typing_in(&id, window, cx),
                None => self.start_text(self.snap(p), window, cx),
            };
        }
        let within = self.frame().is_some_and(|(rect, angle)| rect.contains(rotate(p, rect.center(), -angle)));
        let within = within && self.line_selected().is_none();
        let shift = event.modifiers.shift;
        let owner = hit.as_ref().and_then(|id| self.get(id)).map(|e| e.container_id.clone().unwrap_or(e.id.clone()));
        match owner {
            Some(id) if shift && self.selected.contains(&id) => {
                let gone = self.with_company(&[id]);
                self.selected.retain(|id| !gone.contains(id));
                return;
            }
            Some(id) if shift => {
                let mut ids = self.selected.clone();
                ids.push(id);
                self.select(ids);
            }
            Some(id) if !self.selected.contains(&id) => self.select(vec![id]),
            Some(_) => {}
            None if within && !shift => {}
            None => {
                let before = if shift { self.selected.clone() } else { vec![] };
                self.selected = before.clone();
                self.drag = Drag::Box { from: p, to: p, before };
                return;
            }
        }
        self.begin();
        self.drag = Drag::Move { from: p, moved: false };
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.view.from_screen(event.position);
        self.pointer = p;
        if matches!(self.drag, Drag::None) {
            let hover = self.handle_at(p);
            let sticky = (self.tool == Tool::Arrow).then(|| self.sticks_at(p, None)).flatten();
            if hover != self.hover || sticky != self.target {
                (self.hover, self.target) = (hover, sticky);
                cx.notify();
            }
            return;
        }
        if event.pressed_button.is_none() {
            // The button was let go outside of the window.
            return self.release(window, cx);
        }
        cx.notify();
        let shift = event.modifiers.shift;
        let on = self.snap(p);
        match &mut self.drag {
            Drag::None => {}
            Drag::Pan { from, offset } => {
                let by = event.position - *from;
                let by = mul([f64::from(by.x), f64::from(by.y)], 1. / self.view.zoom);
                self.view.offset = sub(*offset, by);
            }
            Drag::Box { from, to, before } => {
                *to = p;
                let (area, mut ids) = (Rect::around([*from, p]).unwrap(), before.clone());
                let held = self.scene.elements.iter().filter(|e| !e.locked && area.holds(&e.extent()));
                ids.extend(held.map(|e| e.id.clone()));
                self.select(ids);
            }
            Drag::Move { from, moved } => {
                let mut by = sub(p, *from);
                if !*moved && length(by) * self.view.zoom < 3. {
                    return;
                }
                *moved = true;
                if shift {
                    by = if by[0].abs() > by[1].abs() { [by[0], 0.] } else { [0., by[1]] };
                }
                if self.grid {
                    let old = self.before.iter().flatten().filter(|e| self.selected.contains(&e.id));
                    if let Some(rect) = drawing::extent(old.map(|e| &**e)) {
                        by = sub(self.snap(add(rect.min, by)), rect.min);
                    }
                }
                self.shift(by, window, cx);
            }
            Drag::Create { id, from } => {
                let (id, from) = (id.clone(), *from);
                self.create_to(&id, from, on, p, shift, window, cx);
            }
            Drag::Pen { id } => {
                let (id, least) = (id.clone(), 0.8 / self.view.zoom);
                self.change(&id, |e| {
                    let at = sub(p, [e.x, e.y]).map(|v| (v * 100.).round() / 100.);
                    let points = e.points.get_or_insert_default();
                    if points.last().is_none_or(|last| length(sub(at, *last)) >= least) {
                        points.push(at);
                    }
                });
            }
            Drag::Resize { way } => {
                let way = *way;
                self.resize_to(way, on, shift, window, cx);
            }
            Drag::Turn { from } => {
                let from = *from;
                self.turn_to(from, p, shift, window, cx)
            }
            Drag::Joint { id, half, moved } => {
                let (id, half) = (id.clone(), *half);
                let Some(old) = self.before.iter().flatten().find(|e| e.id == id).cloned() else { return };
                let mut points = old.joints();
                let index = half.div_ceil(2);
                if half % 2 == 1 {
                    points.insert(index, on);
                }
                if !*moved && length(sub(points[index], p)) * self.view.zoom < 3. && half % 2 == 0 {
                    return;
                }
                *moved = true;
                points[index] = on;
                let last = points.len() - 1;
                if shift && last == 1 {
                    points[index] = straighten(points[1 - index], on);
                }
                self.target = None;
                if old.kind == Kind::Arrow && (index == 0 || index == last) {
                    self.target = self.sticks_at(p, Some(points[if index == 0 { last } else { 0 }]));
                }
                let target = self.target.clone().map(binding);
                self.change(&id, |e| {
                    e.set_path(&points);
                    match index {
                        0 => e.start_binding = target,
                        i if i == last => e.end_binding = target,
                        _ => {}
                    }
                });
                self.settle(&[id], window, cx);
            }
            Drag::Erase { .. } => self.erase_to(p),
            Drag::Text => {
                let at = self.offset_at(p, window, cx);
                self.place_caret(at, true, cx);
            }
        }
    }

    fn create_to(&mut self, id: &str, from: P, on: P, p: P, shift: bool, window: &Window, cx: &App) {
        let Some(kind) = self.get(id).map(|e| e.kind.clone()) else { return };
        if matches!(kind, Kind::Arrow | Kind::Line) {
            let to = if shift { straighten(from, on) } else { on };
            self.target = if kind == Kind::Arrow { self.sticks_at(p, Some(from)) } else { None };
            let target = self.target.clone().map(binding);
            self.change(id, |e| {
                e.set_path(&[from, to]);
                e.end_binding = target;
            });
            return self.settle(&[id.to_string()], window, cx);
        }
        let mut by = sub(on, from);
        if shift {
            let side = by[0].abs().max(by[1].abs());
            by = by.map(|v| side.copysign(v));
        }
        let rect = Rect::around([from, add(from, by)]).unwrap();
        self.change(id, |e| {
            ([e.x, e.y], [e.width, e.height]) = (rect.min, rect.size());
        });
    }

    fn resize_to(&mut self, way: (i8, i8), p: P, shift: bool, window: &Window, cx: &App) {
        let ids = self.with_company(&self.selected);
        let old: Elements = self.before.iter().flatten().filter(|e| ids.contains(&e.id)).cloned().collect();
        let way = [way.0 as f64, way.1 as f64];
        let shift = shift || old.iter().any(|e| e.is_sticky() || e.kind == Kind::Image);
        let single = old.iter().filter(|e| e.container_id.is_none()).count() == 1;
        let main = old.iter().find(|e| e.container_id.is_none());
        let (Some(main), Some(all)) = (main, drawing::extent(old.iter().map(|e| &**e))) else { return };
        let (rect, angle) = if single { (main.rect(), main.angle) } else { (all, 0.) };
        let (center, size) = (rect.center(), rect.size().map(|v| v.max(0.01)));
        // The corner across stays where it is.
        let anchor = rotate(sub(center, [way[0] * size[0] / 2., way[1] * size[1] / 2.]), center, angle);
        let pull = rotate(sub(p, anchor), [0., 0.], -angle);
        let mut scale: P = std::array::from_fn(|i| if way[i] == 0. { 1. } else { pull[i] * way[i] / size[i] });
        let free = single && main.kind != Kind::Text;
        if !free || shift && way[0] != 0. && way[1] != 0. {
            let by = if free { scale[0].abs().max(scale[1].abs()) } else { scale[0].max(scale[1]).max(0.05) };
            scale = scale.map(|v| if free { by.copysign(v) } else { by });
        }
        if single && free && (main.is_box() || main.kind == Kind::Image) {
            let new = [size[0] * scale[0], size[1] * scale[1]];
            let center = add(anchor, rotate([way[0] * new[0] / 2., way[1] * new[1] / 2.], [0., 0.], angle));
            let new = new.map(|v| v.abs().max(1.));
            self.change(&main.id, |e| {
                [e.width, e.height] = new;
                [e.x, e.y] = sub(center, mul(new, 0.5));
            });
            return self.settle(&[main.id.clone()], window, cx);
        }
        for element in &old {
            let place = |p: P| {
                let flat = rotate(sub(p, anchor), [0., 0.], -angle);
                add(anchor, rotate([flat[0] * scale[0], flat[1] * scale[1]], [0., 0.], angle))
            };
            let by = scale[0].abs();
            self.change(&element.id, |e| {
                if e.points.is_some() {
                    let points: Vec<P> = element.joints().into_iter().map(place).collect();
                    return e.set_path(&points);
                }
                let center = place(element.rect().center());
                [e.width, e.height] = [element.width * by, element.height * by];
                e.font_size = element.font_size.map(|size| (size * by).max(1.));
                [e.x, e.y] = sub(center, [e.width / 2., e.height / 2.]);
                if e.kind == Kind::Text && e.container_id.is_none() {
                    e.fit_text(None, window, cx);
                    [e.x, e.y] = sub(center, [e.width / 2., e.height / 2.]);
                }
            });
        }
        self.settle(&ids, window, cx);
    }

    fn turn_to(&mut self, from: f64, p: P, shift: bool, window: &Window, cx: &App) {
        let [id] = &self.selected[..] else { return };
        let id = id.clone();
        let Some(old) = self.before.iter().flatten().find(|e| e.id == id).cloned() else { return };
        let center = old.rect().center();
        let way = sub(p, center);
        let half = std::f64::consts::PI;
        let mut angle = (old.angle + way[0].atan2(-way[1]) - from + half).rem_euclid(half * 2.) - half;
        let step = std::f64::consts::PI / 12.;
        let nearest = (angle / step).round() * step;
        // Easy to get straight again.
        if shift || (angle - nearest).abs() < 0.03 && (nearest / step).round() as i32 % 6 == 0 {
            angle = nearest;
        }
        self.change(&id, |e| match e.points.is_some() {
            true => {
                let points: Vec<P> = old.joints().into_iter().map(|p| rotate(p, center, angle)).collect();
                e.set_path(&points);
            }
            false => e.angle = angle.rem_euclid(std::f64::consts::TAU),
        });
        self.settle(&[id], window, cx);
    }

    fn erase_to(&mut self, p: P) {
        let Drag::Erase { gone, last } = &mut self.drag else { return };
        let (from, mut found) = (std::mem::replace(last, p), std::mem::take(gone));
        // Looks along the way, so that a quick move does not jump over things.
        let steps = (length(sub(p, from)) * self.view.zoom / 4.).ceil().clamp(1., 400.);
        for i in 0..=steps as usize {
            let at = add(from, mul(sub(p, from), i as f64 / steps));
            for element in self.scene.elements.iter().filter(|e| !e.locked && !found.contains(&e.id)).collect::<Vec<_>>() {
                if element.hit(at, 4. / self.view.zoom) == Some(true) {
                    found.insert(element.id.clone());
                }
            }
        }
        let all: Vec<String> = found
            .into_iter()
            .map(|id| self.get(&id).and_then(|e| e.container_id.clone()).unwrap_or(id))
            .collect();
        let all = self.with_company(&all).into_iter().collect();
        if let Drag::Erase { gone, .. } = &mut self.drag {
            *gone = all;
        }
    }

    fn release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.target = None;
        cx.notify();
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Create { id, .. } => {
                if let Some((source, way, from)) = self.growing.take()
                    && length(sub(self.pointer, from)) * self.view.zoom < 6.
                {
                    // A click: the shape next to it comes with an arrow of its own.
                    self.scene.elements.retain(|e| e.id != id);
                    return self.grow(&source, way, true, window, cx);
                }
                let Some(element) = self.get(&id).cloned() else { return };
                let size = element.rect().size();
                if length(size) * self.view.zoom < 5. {
                    // Just a click.
                    self.scene.elements.retain(|e| e.id != id);
                    self.before = None;
                    return;
                }
                self.tool = Tool::Select;
                self.selected = vec![id];
                self.commit(cx);
            }
            Drag::Pen { id } => {
                self.change(&id, |e| {
                    [e.width, e.height] = e.rect().size();
                });
                self.commit(cx);
            }
            Drag::Erase { gone, .. } => {
                self.begin();
                self.remove(&gone.into_iter().collect::<Vec<_>>());
                self.commit(cx);
            }
            Drag::Move { moved: false, .. } => self.before = None,
            Drag::Move { .. } | Drag::Resize { .. } | Drag::Turn { .. } | Drag::Joint { .. } => {
                self.settle(&self.selected.clone(), window, cx);
                self.commit(cx);
            }
            Drag::None | Drag::Pan { .. } | Drag::Box { .. } | Drag::Text => {}
        }
    }

    /// Adds an empty shape like this one on a side of it, ready to type in.
    fn grow(&mut self, source: &str, way: (i8, i8), joined: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(old) = self.get(source).cloned() else { return };
        self.begin();
        let way = [way.0 as f64, way.1 as f64];
        let gap = if joined { 90. } else { GRID };
        let turned = rotate(way, [0., 0.], old.angle);
        let mut new = Element { angle: 0., bound_elements: None, group_ids: vec![], ..(*old).clone() };
        let Element { id, seed, .. } = Element::new(Kind::Rectangle);
        (new.id, new.seed) = (id, seed);
        let far = [turned[0] * (old.width + gap), turned[1] * (old.height + gap)];
        [new.x, new.y] = add([old.x, old.y], far);
        // Next to others that are there already.
        let step = if way[0] != 0. { [0., old.height + GRID] } else { [old.width + GRID, 0.] };
        let taken = |rect: Rect| {
            let hits = |other: Rect| (0..2).all(|i| rect.min[i] < other.max[i] && rect.max[i] > other.min[i]);
            self.scene.elements.iter().any(|e| !e.is_linear() && hits(e.extent()))
        };
        for _ in 0..100 {
            if !taken(new.rect()) {
                break;
            }
            [new.x, new.y] = add([new.x, new.y], step);
        }
        let (name, to) = (new.id.clone(), new.rect().center());
        self.scene.elements.push(Rc::new(new));
        if joined {
            let mut arrow = self.styled(Kind::Arrow);
            arrow.set_path(&[old.rect().center(), to]);
            arrow.roundness = Some(json!({ "type": 2 }));
            arrow.background_color = "transparent".into();
            arrow.end_arrowhead = Some("arrow".into());
            (arrow.start_binding, arrow.end_binding) = (Some(binding(source.into())), Some(binding(name.clone())));
            self.scene.elements.push(Rc::new(arrow));
        }
        self.settle(&[name.clone()], window, cx);
        self.start_typing_in(&name, window, cx);
    }

    // ---- typing -----------------------------------------------------------

    fn new_text(&self, at: P) -> Element {
        let size = self.style.font_size.unwrap_or(SIZES[1]);
        Element {
            x: at[0],
            y: at[1] - size * 1.25 / 2.,
            height: size * 1.25,
            text: Some(String::new()),
            original_text: Some(String::new()),
            font_size: Some(size),
            font_family: Some(5),
            text_align: Some("left".into()),
            vertical_align: Some("top".into()),
            line_height: Some(1.25),
            auto_resize: Some(true),
            background_color: "transparent".into(),
            stroke_style: "solid".into(),
            ..self.styled(Kind::Text)
        }
    }

    fn start_text(&mut self, at: P, window: &mut Window, cx: &mut Context<Self>) {
        self.begin();
        let element = self.new_text(at);
        let id = element.id.clone();
        self.scene.elements.push(Rc::new(element));
        self.type_in(id, window, cx);
    }

    /// Types in a text, or in the label of a shape.
    fn start_typing_in(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(element) = self.get(id).cloned() else { return };
        self.begin();
        if element.kind == Kind::Text {
            return self.type_in(element.id.clone(), window, cx);
        }
        if let Some(label) = self.label_of(id).map(|e| e.id.clone()) {
            return self.type_in(label, window, cx);
        }
        if !element.is_box() && !element.is_linear() {
            self.before = None;
            return;
        }
        let mut label = self.new_text(element.rect().center());
        label.container_id = Some(id.into());
        label.group_ids = element.group_ids.clone();
        (label.text_align, label.vertical_align) = (Some("center".into()), Some("middle".into()));
        if element.is_sticky() {
            label.make_sticky();
            (label.stroke_color, label.opacity) = (INKS[0].into(), element.opacity);
        }
        let name = label.id.clone();
        let index = self.scene.elements.iter().position(|e| e.id == id).map_or(0, |i| i + 1);
        self.scene.elements.insert(index, Rc::new(label));
        self.type_in(name, window, cx);
    }

    fn type_in(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let end = self.get(&id).map_or(0, |e| e.source().len());
        self.select(vec![id.clone()]);
        self.tool = Tool::Select;
        self.typing = Some(Typing { id, selected: 0..end, reversed: false, marked: None, undo: vec![] });
        self.refit_typed(window, cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn stop_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(typing) = self.typing.take() else { return };
        if self.get(&typing.id).is_some_and(|e| e.source().trim().is_empty()) {
            self.scene.elements.retain(|e| e.id != typing.id);
            self.keep_selection();
        } else {
            self.settle(&self.selected.clone(), window, cx);
        }
        self.commit(cx);
    }

    fn typed(&self) -> &str {
        self.typing.as_ref().and_then(|t| self.get(&t.id)).map_or("", |e| e.source())
    }

    fn refit_typed(&mut self, window: &Window, cx: &App) {
        let Some(element) = self.typing.as_ref().and_then(|t| self.get(&t.id)).cloned() else { return };
        match &element.container_id {
            Some(id) => {
                let id = id.clone();
                // The shape shrinks back when lines go away, but not below what it was.
                let old = self.before.iter().flatten().find(|e| e.id == id).map(|e| e.height);
                if let Some(old) = old.filter(|_| self.get(&id).is_some_and(|e| e.is_box())) {
                    self.change(&id, |e| e.height = old);
                }
                self.settle(&[id], window, cx);
            }
            None => {
                self.change(&element.id, |e| e.fit_text(None, window, cx));
                self.settle(&[element.id.clone()], window, cx);
            }
        }
    }

    fn insert_text(&mut self, range: Range<usize>, text: &str, window: &Window, cx: &mut Context<Self>) -> Range<usize> {
        let mut now = self.typed().to_string();
        let Some(typing) = &mut self.typing else { return 0..0 };
        typing.undo.push((now.clone(), typing.selected.clone()));
        now.replace_range(range.clone(), text);
        let end = range.start + text.len();
        (typing.selected, typing.reversed) = (end..end, false);
        let id = typing.id.clone();
        self.change(&id, |e| e.original_text = Some(now));
        self.refit_typed(window, cx);
        cx.emit(Event::Changed);
        cx.notify();
        range.start..end
    }

    fn place_caret(&mut self, at: usize, select: bool, cx: &mut Context<Self>) {
        let Some(typing) = &mut self.typing else { return };
        let tail = match select {
            false => at,
            true if typing.reversed => typing.selected.end,
            true => typing.selected.start,
        };
        (typing.selected, typing.reversed) = (at.min(tail)..at.max(tail), at < tail);
        typing.marked = None;
        cx.notify();
    }

    fn beside(&self, at: usize, back: bool, word: bool) -> usize {
        let text = self.typed();
        let blank = |s: &str| s.chars().all(char::is_whitespace);
        match (back, word) {
            (true, false) => text[..at].grapheme_indices(true).next_back().map_or(0, |(i, _)| i),
            (false, false) => text[at..].graphemes(true).next().map_or(at, |g| at + g.len()),
            (true, true) => text[..at].split_word_bound_indices().rfind(|(_, w)| !blank(w)).map_or(0, |(i, _)| i),
            (false, true) => {
                let word = text[at..].split_word_bound_indices().find(|(_, w)| !blank(w));
                word.map_or(text.len(), |(i, w)| at + i + w.len())
            }
        }
    }

    /// Does what a key means while typing. False when it is for the drawing.
    fn type_op(&mut self, op: Op, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(typing) = &self.typing else { return false };
        let (selected, head) = (typing.selected.clone(), typing.head());
        match op {
            Op::Caret { back, select: false, word: false } if !selected.is_empty() => {
                self.place_caret(if back { selected.start } else { selected.end }, false, cx)
            }
            Op::Caret { back, word, select } => self.place_caret(self.beside(head, back, word), select, cx),
            Op::CaretLine { up, select } => {
                let (at, height) = self.caret(head, window, cx);
                let y = if up { at[1] - height / 2. } else { at[1] + height * 1.5 };
                self.place_caret(self.offset_at([at[0], y], window, cx), select, cx);
            }
            Op::CaretEdge { start, select } => {
                let lines = self.lines(window, cx);
                let line = lines.iter().rfind(|(range, ..)| range.start <= head);
                if let Some((range, ..)) = line {
                    self.place_caret(if start { range.start } else { range.end }, select, cx);
                }
            }
            Op::Erase { back, word } => {
                let range = if !selected.is_empty() {
                    selected
                } else {
                    let to = self.beside(head, back, word);
                    head.min(to)..head.max(to)
                };
                if !range.is_empty() {
                    self.insert_text(range, "", window, cx);
                }
            }
            Op::NewLine => {
                self.insert_text(selected, "\n", window, cx);
            }
            Op::SelectAll => {
                let end = self.typed().len();
                self.place_caret(0, false, cx);
                self.place_caret(end, true, cx);
            }
            Op::Copy | Op::Cut => {
                if !selected.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.typed()[selected.clone()].to_string()));
                    if op == Op::Cut {
                        self.insert_text(selected, "", window, cx);
                    }
                }
            }
            // A picture goes next to the text, not into it.
            Op::Paste if cx.read_from_clipboard().is_some_and(|item| pasted_images(&item).is_some()) => return false,
            Op::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.insert_text(selected, &text.replace("\r\n", "\n"), window, cx);
                }
            }
            Op::Undo => {
                let last = self.typing.as_mut().and_then(|t| Some((t.id.clone(), t.undo.pop()?)));
                let Some((id, (text, selected))) = last else { return false };
                self.change(&id, |e| e.original_text = Some(text));
                if let Some(typing) = &mut self.typing {
                    (typing.selected, typing.marked) = (selected, None);
                }
                self.refit_typed(window, cx);
                cx.emit(Event::Changed);
            }
            Op::Done => {
                self.stop_typing(window, cx);
            }
            _ => return false,
        }
        true
    }

    /// The lines of the text that is being typed: where they are in it, where they start in the
    /// drawing, and their letters in full size.
    fn lines(&self, window: &Window, cx: &App) -> Vec<(Range<usize>, P, ShapedLine)> {
        let Some(element) = self.typing.as_ref().and_then(|t| self.get(&t.id)) else { return vec![] };
        let room = element.container_id.as_ref().and_then(|id| self.get(id)).map(|shape| shape.room());
        let room = room.or((element.auto_resize == Some(false)).then_some(element.width));
        let lines = element.wrap(room, window, cx).into_iter().enumerate();
        lines.map(|(i, (range, line))| (range, element.line_start(i, f64::from(line.width())), line)).collect()
    }

    fn offset_at(&self, p: P, window: &Window, cx: &App) -> usize {
        let lines = self.lines(window, cx);
        let index = lines.iter().rposition(|(_, at, _)| at[1] <= p[1]).unwrap_or(0);
        let Some((range, at, line)) = lines.get(index) else { return 0 };
        range.start + line.closest_index_for_x(px((p[0] - at[0]) as f32)).min(range.len())
    }

    /// The top of the caret, and how high it is.
    fn caret(&self, offset: usize, window: &Window, cx: &App) -> (P, f64) {
        let height = self.typing.as_ref().and_then(|t| self.get(&t.id)).map_or(25., |e| e.line());
        let lines = self.lines(window, cx);
        let found = lines.iter().rfind(|(range, ..)| range.start <= offset);
        let at = found.map_or([0., 0.], |(range, at, line)| {
            add(*at, [f64::from(line.x_for_index((offset - range.start).min(range.len()))), 0.])
        });
        (at, height)
    }

    fn from_utf16(&self, offset: usize) -> usize {
        let text = self.typed();
        let mut count = 0;
        for (i, c) in text.char_indices() {
            if count >= offset {
                return i;
            }
            count += c.len_utf16();
        }
        text.len()
    }

    fn to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let count = |to: usize| self.typed()[..to].encode_utf16().count();
        count(range.start)..count(range.end)
    }

    // ---- drawing ----------------------------------------------------------

    fn paint(&self, window: &mut Window, cx: &mut App) {
        let theme = Theme::get(cx).clone();
        let view = self.view;
        let bounds = view.bounds;
        // Fewer of them when zoomed out, so that they stay about as far apart.
        let mut step = GRID;
        while step * view.zoom < 18. {
            step *= 2.;
        }
        let area = view.area();
        let first = area.min.map(|v| (v / step).ceil() * step);
        if self.backdrop == Backdrop::Dots {
            let dot = size(px(2.), px(2.));
            let color = theme.faint.opacity(0.4);
            let mut y = first[1];
            while y < area.max[1] {
                let mut x = first[0];
                while x < area.max[0] {
                    let at = view.to_screen([x, y]) - point(px(1.), px(1.));
                    window.paint_quad(fill(Bounds::new(at, dot), color).corner_radii(px(1.)));
                    x += step;
                }
                y += step;
            }
        } else if self.backdrop == Backdrop::Lines {
            let color = theme.border.opacity(0.45);
            for axis in 0..2 {
                let mut at = first[axis];
                while at < area.max[axis] {
                    let mut p = area.min;
                    p[axis] = at;
                    let length = if axis == 0 { size(px(1.), bounds.size.height) } else { size(bounds.size.width, px(1.)) };
                    window.paint_quad(fill(Bounds::new(view.to_screen(p), length), color));
                    at += step;
                }
            }
        }
        match &self.drag {
            Drag::Erase { gone, .. } if !gone.is_empty() => {
                let faded: Elements = self.scene.elements.iter().map(|e| match gone.contains(&e.id) {
                    true => Rc::new(Element { opacity: e.opacity * 0.25, ..(**e).clone() }),
                    false => e.clone(),
                }).collect();
                drawing::paint(&faded, &self.scene.files, &view, theme.bg, window, cx);
            }
            _ => match self.typing.as_ref().and_then(|t| self.get(&t.id)).filter(|e| e.angle != 0.) {
                // Typed upright, whatever way it is turned.
                Some(typed) => {
                    let upright: Elements = self.scene.elements.iter().map(|e| match e.id == typed.id {
                        true => Rc::new(Element { angle: 0., ..(**e).clone() }),
                        false => e.clone(),
                    }).collect();
                    drawing::paint(&upright, &self.scene.files, &view, theme.bg, window, cx);
                }
                None => drawing::paint(&self.scene.elements, &self.scene.files, &view, theme.bg, window, cx),
            },
        }

        let accent = theme.accent;
        let loop_of = |points: &[P], width: f32, window: &mut Window| {
            let mut path = PathBuilder::stroke(px(width));
            path.add_polygon(&points.iter().map(|p| view.to_screen(*p)).collect::<Vec<_>>(), true);
            if let Ok(path) = path.build() {
                window.paint_path(path, accent);
            }
        };
        if let Some(target) = self.target.as_ref().and_then(|id| self.get(id)) {
            loop_of(&target.outline(), 3., window);
        }
        if let Drag::Box { from, to, .. } = &self.drag {
            let area = Bounds::from_corners(
                view.to_screen([from[0].min(to[0]), from[1].min(to[1])]),
                view.to_screen([from[0].max(to[0]), from[1].max(to[1])]),
            );
            window.paint_quad(quad(area, px(0.), theme.accent_soft, px(1.), accent, BorderStyle::Solid));
        }
        if let Some(typing) = &self.typing {
            let selected = typing.selected.clone();
            let height = self.get(&typing.id).map_or(25., |e| e.line());
            for (range, at, line) in self.lines(window, cx) {
                let (from, to) = (selected.start.max(range.start), selected.end.min(range.end));
                if from < to {
                    let x = |offset: usize| f64::from(line.x_for_index(offset - range.start));
                    let (a, b) = (add(at, [x(from), 0.]), add(at, [x(to), height]));
                    window.paint_quad(fill(Bounds::from_corners(view.to_screen(a), view.to_screen(b)), theme.selection));
                }
            }
            if self.focus.is_focused(window) {
                let (at, height) = self.caret(typing.head(), window, cx);
                let size = size(px(2.), px((height * view.zoom) as f32));
                window.paint_quad(fill(Bounds::new(view.to_screen(at), size), accent));
            }
            return;
        }
        if self.tool != Tool::Select || matches!(self.drag, Drag::Create { .. }) {
            return;
        }
        if self.selected.len() > 1 {
            for element in self.chosen() {
                loop_of(&element.extent().grow(3. / view.zoom).corners(), 1., window);
            }
        }
        if let Some((rect, angle)) = self.frame().filter(|_| self.line_selected().is_none()) {
            loop_of(&rect.corners().map(|p| rotate(p, rect.center(), angle)), 1., window);
        }
        for (handle, at) in self.handles() {
            let (half, round) = match handle {
                Handle::Resize(..) => (4., 2.),
                Handle::Turn => (5., 5.),
                Handle::Grow(..) => {
                    // A plus, to add a shape on this side.
                    let on = self.hover == Some(handle);
                    let half = if on { 8. } else { 6.5 };
                    let color = if on { accent } else { accent.opacity(0.55) };
                    let middle = view.to_screen(at);
                    let bar = |x: f32, y: f32| Bounds::new(middle - point(px(x), px(y)), size(px(x * 2.), px(y * 2.)));
                    window.paint_quad(fill(bar(half, half), color).corner_radii(px(half)));
                    window.paint_quad(fill(bar(3.5, 0.75), theme.on_accent));
                    window.paint_quad(fill(bar(0.75, 3.5), theme.on_accent));
                    continue;
                }
                Handle::Joint(i) if i % 2 == 0 => (5., 5.),
                Handle::Joint(_) => (3.5, 3.5),
            };
            let half = if self.hover == Some(handle) { half + 1. } else { half };
            let at = view.to_screen(at) - point(px(half), px(half));
            let area = Bounds::new(at, size(px(half * 2.), px(half * 2.)));
            let soft = matches!(handle, Handle::Joint(i) if i % 2 == 1);
            let back = if soft { accent.opacity(0.5) } else { theme.bg };
            window.paint_quad(quad(area, px(round + 1.), back, px(1.5), accent, BorderStyle::Solid));
        }
    }

    fn cursor(&self) -> CursorStyle {
        match (&self.drag, self.tool) {
            (Drag::Pan { .. }, _) => return CursorStyle::ClosedHand,
            (Drag::Text, _) | (_, Tool::Text) => return CursorStyle::IBeam,
            _ if self.space => return CursorStyle::OpenHand,
            (_, Tool::Hand) => return CursorStyle::OpenHand,
            (_, Tool::Select) => {}
            _ => return CursorStyle::Crosshair,
        }
        match self.hover {
            Some(Handle::Resize(0, _)) => CursorStyle::ResizeUpDown,
            Some(Handle::Resize(_, 0)) => CursorStyle::ResizeLeftRight,
            Some(Handle::Resize(x, y)) if x == y => CursorStyle::ResizeUpLeftDownRight,
            Some(Handle::Resize(..)) => CursorStyle::ResizeUpRightDownLeft,
            Some(_) => CursorStyle::PointingHand,
            None => CursorStyle::Arrow,
        }
    }

    fn render_tools(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        // Smaller where there is little room, as in a split.
        let side = if self.view.bounds.size.width < px(400.) { 27. } else { 32. };
        let tools = TOOLS.map(|(name, label, tool, key)| {
            let on = self.tool == tool;
            div()
                .id(label)
                .size(px(side))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .hover(|d| d.bg(theme.hover))
                .when(on, |d| d.bg(theme.accent_soft))
                .child(icon(name, 17., if on { theme.accent } else { theme.muted }))
                .tooltip(tip(format!("{label}  {}", key.to_uppercase())))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.perform(Op::Tool(tool), window, cx);
                    window.focus(&this.focus, cx);
                }))
        });
        div().absolute().top(px(8.)).left_0().w_full().flex().justify_center().child(
            Self::panel(theme).flex().flex_wrap().gap(px(2.)).p(px(4.)).children(tools),
        )
    }

    fn panel(theme: &Theme) -> Div {
        div()
            .occlude()
            .cursor(CursorStyle::Arrow)
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.raised)
            .shadow(vec![popup_shadow(theme)])
    }

    /// How the selection looks, or what is drawn next.
    fn render_looks(&self, cx: &Context<Self>) -> Option<impl IntoElement> {
        if self.typing.is_some() || self.selected.is_empty() && matches!(self.tool, Tool::Select | Tool::Hand | Tool::Eraser) {
            return None;
        }
        // Too narrow to have both this and the drawing.
        if self.view.bounds.size.width < px(420.) {
            return None;
        }
        let theme = Theme::get(cx);
        let ids = self.with_company(&self.selected);
        let chosen: Vec<&Element> = self.scene.elements.iter().filter(|e| ids.contains(&e.id)).map(|e| &**e).collect();
        let look = chosen.iter().find(|e| !e.is_sticky()).or(chosen.first()).copied().unwrap_or(&self.style);
        let paper = chosen.iter().find(|e| e.is_sticky() && e.is_box());
        let paper = paper.map_or(PAPERS[self.paper], |e| e.background_color.as_str());
        let next = |tools: &[Tool]| chosen.is_empty() && tools.contains(&self.tool);
        let any = |test: fn(&Element) -> bool| chosen.iter().any(|e| test(e));
        let text = next(&[Tool::Text]) || any(|e| e.kind == Kind::Text && !e.is_sticky());
        let papers = next(&[Tool::Note]) || any(Element::is_sticky);
        let boxes = next(&[Tool::Rectangle, Tool::Diamond, Tool::Ellipse]) || any(|e| e.is_box() && !e.is_sticky());
        let lines = boxes || next(&[Tool::Arrow, Tool::Line]) || any(Element::is_linear);
        let strokes = lines || next(&[Tool::Pen]) || any(|e| e.kind == Kind::Freedraw);
        let font = chosen.iter().find(|e| e.kind == Kind::Text).copied().unwrap_or(&self.style);

        let row = |title: &'static str| {
            div().flex().flex_col().gap(px(5.)).child(div().text_size(px(11.)).text_color(theme.faint).child(title))
        };
        let pick = |look: Look| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
                this.perform(Op::Look(look), window, cx);
                window.focus(&this.focus, cx);
            })
        };
        let swatch = |name: &'static str, i: usize, value: &'static str, on: bool, look: Look| {
            let shown = drawing::color(value, theme.dark && !matches!(look, Look::Paper(_)), 100.);
            div()
                .id((name, i))
                .size(px(22.))
                .p(px(2.))
                .rounded_md()
                .border_1()
                .border_color(if on { theme.accent } else { transparent_black() })
                .child(
                    div().size_full().rounded_sm().border_1().border_color(theme.border).map(|d| match shown {
                        Some(color) => d.bg(color),
                        None => d.flex().items_center().justify_center().child(icon("slash", 12., theme.faint)),
                    }),
                )
                .on_click(pick(look))
        };
        let chip = |name: &'static str, i: usize, on: bool, look: Look, child: AnyElement| {
            div()
                .id((name, i))
                .h(px(26.))
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .text_size(px(12.))
                .text_color(if on { theme.accent } else { theme.muted })
                .bg(if on { theme.accent_soft } else { theme.hover })
                .hover(|d| d.bg(theme.active))
                .child(child)
                .on_click(pick(look))
        };
        let ink = |on: bool| if on { theme.accent } else { theme.muted };
        let chips = || div().flex().gap(px(4.));
        let most = (self.view.bounds.size.height - px(100.)).max(px(120.));
        let panel = Self::panel(theme).id("looks").max_h(most).overflow_y_scroll().absolute().top(px(60.)).left(px(12.)).w(px(168.)).p(px(10.)).flex().flex_col().gap(px(10.));
        let panel = panel
            .when(papers, |d| {
                d.child(row("Paper").child(div().flex().justify_between().children(
                    PAPERS.iter().enumerate().map(|(i, c)| swatch("paper", i, c, paper == *c, Look::Paper(i))),
                )))
            })
            .when(strokes || text, |d| d.child(row(if strokes { "Line" } else { "Color" }).child(div().flex().justify_between().children(
                INKS.iter().enumerate().map(|(i, c)| swatch("ink", i, c, look.stroke_color == *c, Look::Ink(i))),
            ))))
            .when(boxes, |d| {
                d.child(row("Inside").child(div().flex().justify_between().children(
                    FILLS.iter().enumerate().map(|(i, c)| swatch("fill", i, c, look.background_color == *c, Look::Fill(i))),
                )))
            })
            .when(strokes, |d| {
                d.child(row("Width").child(chips().children(WIDTHS.iter().enumerate().map(|(i, width)| {
                    let on = look.stroke_width == *width;
                    let bar = div().w(px(20.)).h(px(*width as f32)).rounded_full().bg(ink(on));
                    chip("width", i, on, Look::Width(i), bar.into_any_element())
                }))))
            })
            .when(lines, |d| {
                d.child(row("Style").child(chips().children(DASHES.iter().enumerate().map(|(i, dash)| {
                    let on = look.stroke_style == *dash;
                    let (count, width) = [(1, 20.), (3, 5.), (5, 2.)][i];
                    let bars = (0..count).map(|_| div().w(px(width)).h(px(2.)).rounded_full().bg(ink(on)));
                    chip("dash", i, on, Look::Dash(i), div().flex().gap(px(3.)).children(bars).into_any_element())
                }))))
                .child(chips().children([("Sketched", true), ("Clean", false)].into_iter().enumerate().map(
                    |(i, (label, rough))| {
                        chip("rough", i, (look.roughness > 0.) == rough, Look::Sketchy(rough), label.into_any_element())
                    },
                )))
            })
            .when(text, |d| {
                d.child(row("Text").child(chips().children(SIZES.iter().enumerate().map(|(i, size)| {
                    let label = ["S", "M", "L", "XL"][i];
                    chip("size", i, font.font_size == Some(*size), Look::Size(i), label.into_any_element())
                }))))
            })
            .child(row("Opacity").child(chips().children(OPACITIES.iter().enumerate().map(|(i, value)| {
                let label = format!("{value}%");
                chip("opacity", i, look.opacity == *value, Look::Opacity(i), div().text_size(px(11.)).child(label).into_any_element())
            }))));
        Some(panel)
    }
}

fn binding(id: String) -> Binding {
    let rest: Map<String, Value> = [("focus".to_string(), json!(0)), ("gap".to_string(), json!(6))].into_iter().collect();
    Binding { element_id: id, rest }
}

/// `to`, moved so that the line from `from` has an even angle.
fn straighten(from: P, to: P) -> P {
    let way = sub(to, from);
    let step = std::f64::consts::PI / 12.;
    let angle = (way[1].atan2(way[0]) / step).round() * step;
    add(from, mul([angle.cos(), angle.sin()], length(way)))
}

/// The place half way along a line.
fn middle(path: &[P]) -> P {
    let whole: f64 = path.windows(2).map(|pair| length(sub(pair[1], pair[0]))).sum();
    let mut left = whole / 2.;
    for pair in path.windows(2) {
        let far = length(sub(pair[1], pair[0]));
        if far >= left && far > 0. {
            return add(pair[0], mul(sub(pair[1], pair[0]), left / far));
        }
        left -= far;
    }
    path.first().copied().unwrap_or([0., 0.])
}

impl EntityInputHandler for Board {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.from_utf16(range.start)..self.from_utf16(range.end);
        actual.replace(self.to_utf16(&range));
        Some(self.typed()[range].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let typing = self.typing.as_ref()?;
        Some(UTF16Selection { range: self.to_utf16(&typing.selected), reversed: typing.reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.typing.as_ref()?.marked.as_ref().map(|range| self.to_utf16(range))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        if let Some(typing) = &mut self.typing {
            typing.marked = None;
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range.map(|r| self.from_utf16(r.start)..self.from_utf16(r.end));
        let Some(typing) = &mut self.typing else { return };
        let range = range.or(typing.marked.take()).unwrap_or(typing.selected.clone());
        typing.marked = None;
        self.insert_text(range, text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range.map(|r| self.from_utf16(r.start)..self.from_utf16(r.end));
        let Some(typing) = &mut self.typing else { return };
        let range = range.or(typing.marked.take()).unwrap_or(typing.selected.clone());
        let placed = self.insert_text(range, text, window, cx);
        let base = self.to_utf16(&(0..placed.start)).end;
        let selected = selected.map(|s| self.from_utf16(base + s.start)..self.from_utf16(base + s.end));
        if let Some(typing) = &mut self.typing {
            typing.selected = selected.unwrap_or(typing.selected.clone());
            typing.marked = (!placed.is_empty()).then_some(placed);
        }
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (at, height) = self.caret(self.from_utf16(range.start), window, cx);
        Some(Bounds::new(self.view.to_screen(at), size(px(2.), px((height * self.view.zoom) as f32))))
    }

    fn character_index_for_point(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> Option<usize> {
        let at = self.offset_at(self.view.from_screen(at), window, cx);
        Some(self.to_utf16(&(0..at)).end)
    }

    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.typing.is_some()
    }
}

impl Render for Board {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx).clone();
        let (before, during) = (cx.entity(), cx.entity());
        let page = canvas(
            move |bounds, window, cx| {
                before.update(cx, |this, _| this.resized(bounds));
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            },
            move |bounds, hitbox, window, cx| {
                let focus = during.read(cx).focus.clone();
                window.handle_input(&focus, ElementInputHandler::new(bounds, during.clone()), cx);
                window.set_cursor_style(during.read(cx).cursor(), &hitbox);
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    during.update(cx, |this, cx| this.paint(window, cx))
                });
                let view = during.downgrade();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        view.update(cx, |this, cx| this.mouse_move(event, window, cx)).ok();
                    }
                });
                let view = during.downgrade();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        view.update(cx, |this, cx| {
                            if !matches!(this.drag, Drag::None) {
                                this.release(window, cx);
                            }
                        })
                        .ok();
                    }
                });
            },
        );
        let note = match () {
            _ if self.broken => Some("This file cannot be read as a drawing, so it is left alone"),
            _ if self.scene.elements.is_empty() && self.tool == Tool::Select => {
                Some("Pick a tool above, or double-click to write")
            }
            _ => None,
        };
        div()
            .size_full()
            .relative()
            .bg(theme.bg)
            .key_context(if self.typing.is_some() { "BoardText" } else { "Board" })
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, act: &Act, window, cx| {
                this.perform(act.0, window, cx);
                if act.0 == Op::Done {
                    // An open menu closes too.
                    cx.propagate();
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "space" && this.typing.is_none() && !this.space {
                    this.space = true;
                    cx.notify();
                }
            }))
            .on_key_up(cx.listener(|this, event: &KeyUpEvent, _, cx| {
                if event.keystroke.key == "space" {
                    this.space = false;
                    cx.notify();
                }
            }))
            .child(
                div()
                    .id("page")
                    .size_full()
                    .on_any_mouse_down(cx.listener(Self::mouse_down))
                    .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                        cx.stop_propagation();
                        let by = event.delta.pixel_delta(px(40.));
                        if event.modifiers.secondary(cx) {
                            let turns = f64::from(by.y) / 200.;
                            return this.zoom_at(this.view.zoom * turns.clamp(-0.5, 0.5).exp(), event.position, cx);
                        }
                        let by = if event.modifiers.shift && by.x == px(0.) { point(by.y, px(0.)) } else { by };
                        let by = mul([f64::from(by.x), f64::from(by.y)], 1. / this.view.zoom);
                        this.view.offset = sub(this.view.offset, by);
                        cx.notify();
                    }))
                    .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| {
                        this.zoom_at(this.view.zoom * (1. + event.delta as f64), event.position, cx)
                    }))
                    .child(page.size_full()),
            )
            .children(note.map(|note| {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.))
                    .text_color(theme.faint)
                    .child(note)
            }))
            .when(!self.broken, |d| d.child(self.render_tools(cx)).children(self.render_looks(cx)))
    }
}
