//! Drawings: `.excalidraw` files, the shapes in them and how those are painted.
//! Places are in the units of the drawing; `View` says where they are on screen.
use crate::editor::Attachment;
use crate::theme::{Theme, UI_FONT};
use base64::prelude::{BASE64_STANDARD, Engine};
use gpui::{prelude::*, *};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{PI, TAU};
use std::ops::Range;
use std::path::{Path as FilePath, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

pub const HAND_FONT: &str = "Patrick Hand";
/// Room between a shape and the arrows and text that belong to it.
const GAP: f64 = 6.;
const INK: &str = "#2e2622";

pub type P = [f64; 2];

pub fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn mul(a: P, by: f64) -> P {
    [a[0] * by, a[1] * by]
}

pub fn length(a: P) -> f64 {
    a[0].hypot(a[1])
}

fn mix(a: P, b: P, t: f64) -> P {
    add(a, mul(sub(b, a), t))
}

pub fn rotate(p: P, about: P, angle: f64) -> P {
    let ([x, y], (sin, cos)) = (sub(p, about), angle.sin_cos());
    [about[0] + x * cos - y * sin, about[1] + x * sin + y * cos]
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub min: P,
    pub max: P,
}

impl Rect {
    pub fn around(points: impl IntoIterator<Item = P>) -> Option<Rect> {
        points.into_iter().fold(None, |rect: Option<Rect>, p| {
            let rect = rect.unwrap_or(Rect { min: p, max: p });
            Some(Rect {
                min: [rect.min[0].min(p[0]), rect.min[1].min(p[1])],
                max: [rect.max[0].max(p[0]), rect.max[1].max(p[1])],
            })
        })
    }

    pub fn size(&self) -> P {
        sub(self.max, self.min)
    }

    pub fn center(&self) -> P {
        mix(self.min, self.max, 0.5)
    }

    pub fn grow(&self, by: f64) -> Rect {
        Rect { min: sub(self.min, [by, by]), max: add(self.max, [by, by]) }
    }

    pub fn contains(&self, p: P) -> bool {
        (0..2).all(|i| p[i] >= self.min[i] && p[i] <= self.max[i])
    }

    pub fn holds(&self, other: &Rect) -> bool {
        self.contains(other.min) && self.contains(other.max)
    }

    /// Clockwise from the top left.
    pub fn corners(&self) -> [P; 4] {
        [self.min, [self.max[0], self.min[1]], self.max, [self.min[0], self.max[1]]]
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Rectangle,
    Ellipse,
    Diamond,
    Line,
    Arrow,
    Freedraw,
    Text,
    Image,
    /// Something we cannot draw. It is kept as it is.
    #[serde(untagged)]
    Other(String),
}

/// What an end of an arrow is attached to.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    pub element_id: String,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Bound {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Element {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub angle: f64,
    pub stroke_color: String,
    pub background_color: String,
    pub fill_style: String,
    pub stroke_width: f64,
    pub stroke_style: String,
    pub roughness: f64,
    pub opacity: f64,
    pub seed: i64,
    pub version: i64,
    pub version_nonce: i64,
    pub updated: i64,
    pub is_deleted: bool,
    pub locked: bool,
    pub group_ids: Vec<String>,
    pub roundness: Option<Value>,
    pub bound_elements: Option<Vec<Bound>>,

    /// The text as it is shown, with a line break wherever it wraps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The text as it was typed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_family: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_align: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertical_align: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_resize: Option<bool>,
    /// The shape this text is the label of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container_id: Option<String>,

    /// Relative to `x` and `y`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<P>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pressures: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub simulate_pressure: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_binding: Option<Binding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_binding: Option<Binding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_arrowhead: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_arrowhead: Option<String>,

    /// Everything we do not know about.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl Default for Element {
    fn default() -> Self {
        Element {
            id: String::new(),
            kind: Kind::Rectangle,
            x: 0.,
            y: 0.,
            width: 0.,
            height: 0.,
            angle: 0.,
            stroke_color: INK.into(),
            background_color: "transparent".into(),
            fill_style: "solid".into(),
            stroke_width: 2.,
            stroke_style: "solid".into(),
            roughness: 1.,
            opacity: 100.,
            seed: 1,
            version: 1,
            version_nonce: 0,
            updated: 1,
            is_deleted: false,
            locked: false,
            group_ids: vec![],
            roundness: None,
            bound_elements: None,
            text: None,
            original_text: None,
            font_size: None,
            font_family: None,
            text_align: None,
            vertical_align: None,
            line_height: None,
            auto_resize: None,
            container_id: None,
            points: None,
            pressures: None,
            simulate_pressure: None,
            start_binding: None,
            end_binding: None,
            start_arrowhead: None,
            end_arrowhead: None,
            rest: Map::new(),
        }
    }
}

/// A number that is different every time, for ids and the wobble of lines.
pub fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new().build_hasher().finish()
}

pub fn new_id() -> String {
    format!("{:016x}{:04x}", random(), random() & 0xffff)
}

impl Element {
    pub fn new(kind: Kind) -> Element {
        Element { id: new_id(), kind, seed: (random() >> 34) as i64, ..Default::default() }
    }

    /// Shapes with an inside: they can hold text and arrows stick to them.
    pub fn is_box(&self) -> bool {
        matches!(self.kind, Kind::Rectangle | Kind::Ellipse | Kind::Diamond)
    }

    pub fn is_linear(&self) -> bool {
        matches!(self.kind, Kind::Line | Kind::Arrow)
    }

    /// Marks a sticky note and its text. To Excalidraw it is a rectangle without a line.
    pub fn make_sticky(&mut self) {
        self.rest.insert("customData".into(), json!({ "rubsidian": "sticky" }));
    }

    pub fn is_sticky(&self) -> bool {
        self.rest.get("customData").is_some_and(|data| data["rubsidian"] == "sticky")
    }

    /// A picture that is in the file under this name.
    pub fn picture(file: &str, size: P) -> Element {
        let mut element = Element::new(Kind::Image);
        [element.width, element.height] = size;
        element.stroke_color = "transparent".into();
        let Value::Object(rest) = json!({ "fileId": file, "status": "saved", "scale": [1, 1], "crop": null }) else { unreachable!() };
        element.rest = rest;
        element
    }

    pub fn file(&self) -> Option<&str> {
        self.rest.get("fileId")?.as_str()
    }

    /// Which part of its picture shows, as fractions: left, top, width and height.
    fn crop(&self) -> [f64; 4] {
        let part = || {
            let crop = self.rest.get("crop")?;
            let get = |key: &str| crop.get(key)?.as_f64();
            let (w, h) = (get("naturalWidth")?, get("naturalHeight")?);
            let part = [get("x")? / w, get("y")? / h, get("width")? / w, get("height")? / h];
            (part.iter().all(|v| v.is_finite()) && part[2] > 0. && part[3] > 0.).then_some(part)
        };
        part().unwrap_or([0., 0., 1., 1.])
    }

    /// Whether its picture is mirrored, sideways and upside down.
    fn flips(&self) -> [bool; 2] {
        let scale = self.rest.get("scale");
        std::array::from_fn(|i| scale.and_then(|s| s.get(i)?.as_f64()).is_some_and(|v| v < 0.))
    }

    fn has_points(&self) -> bool {
        self.is_linear() || self.kind == Kind::Freedraw
    }

    pub fn is_filled(&self) -> bool {
        color(&self.background_color, false, 100.).is_some()
    }

    pub fn source(&self) -> &str {
        self.original_text.as_deref().or(self.text.as_deref()).unwrap_or("")
    }

    pub fn text_size(&self) -> f64 {
        self.font_size.unwrap_or(20.).max(1.)
    }

    pub fn line(&self) -> f64 {
        self.text_size() * self.line_height.unwrap_or(1.25)
    }

    /// Without its rotation.
    pub fn rect(&self) -> Rect {
        let at = [self.x, self.y];
        let points = self.points.as_deref().filter(|_| self.has_points());
        points
            .and_then(|points| Rect::around(points.iter().map(|p| add(at, *p))))
            .unwrap_or(Rect { min: at, max: add(at, [self.width, self.height]) })
    }

    /// The upright box around it as it is shown.
    pub fn extent(&self) -> Rect {
        let rect = self.rect();
        if self.angle == 0. {
            return rect;
        }
        let points = if self.has_points() { self.path() } else { rect.corners().map(|p| self.turn(p)).to_vec() };
        Rect::around(points).unwrap_or(rect)
    }

    fn turn(&self, p: P) -> P {
        rotate(p, self.rect().center(), self.angle)
    }

    /// The points of a line as they are shown, with curves as many short pieces.
    pub fn path(&self) -> Vec<P> {
        let at = [self.x, self.y];
        let points: Vec<P> = self.points.iter().flatten().map(|p| add(at, *p)).collect();
        let points = match self.is_linear() && self.is_curved() {
            true => flatten(&curve(&points, false)),
            false => points,
        };
        if self.angle == 0. { points } else { points.into_iter().map(|p| self.turn(p)).collect() }
    }

    fn is_curved(&self) -> bool {
        self.roundness.is_some() && self.points.as_ref().is_some_and(|p| p.len() > 2)
    }

    /// Sets the points of a line, given in the drawing. Any rotation has to be in them already.
    pub fn set_path(&mut self, points: &[P]) {
        let Some(&first) = points.first() else { return };
        let round = |v: f64| (v * 100.).round() / 100.;
        (self.x, self.y, self.angle) = (round(first[0]), round(first[1]), 0.);
        self.points = Some(points.iter().map(|p| sub(*p, first).map(round)).collect());
        [self.width, self.height] = self.rect().size();
    }

    /// The points that make a line, as they are shown.
    pub fn joints(&self) -> Vec<P> {
        self.points.iter().flatten().map(|p| self.turn(add([self.x, self.y], *p))).collect()
    }

    fn radius(&self) -> f64 {
        let Some(round) = &self.roundness else { return 0. };
        let side = self.width.abs().min(self.height.abs());
        match (&self.kind, round.get("type").and_then(Value::as_i64)) {
            (Kind::Rectangle | Kind::Image, Some(3)) => (side * 0.25).min(32.),
            (Kind::Diamond, _) => side * 0.12,
            _ => side * 0.25,
        }
    }

    fn vertices(&self) -> Vec<P> {
        let rect = self.rect();
        let ([x, y], [cx, cy]) = (rect.min, rect.center());
        match self.kind {
            Kind::Diamond => vec![[cx, y], [rect.max[0], cy], [cx, rect.max[1]], [x, cy]],
            _ => rect.corners().to_vec(),
        }
    }

    /// The edge of a shape as it is shown.
    pub fn outline(&self) -> Vec<P> {
        let rect = self.rect();
        let points = match self.kind {
            Kind::Ellipse => {
                let ([cx, cy], [w, h]) = (rect.center(), rect.size());
                (0..64).map(|i| (i as f64 / 64. * TAU).sin_cos()).map(|(s, c)| [cx + c * w / 2., cy + s * h / 2.]).collect()
            }
            _ => flatten(&Hand::steady().polygon(&self.vertices(), self.radius())),
        };
        points.into_iter().map(|p| rotate(p, rect.center(), self.angle)).collect()
    }

    /// Whether it is under `p`: `Some(true)` on something that is painted, `Some(false)` in
    /// the empty inside of a shape.
    pub fn hit(&self, p: P, slack: f64) -> Option<bool> {
        let reach = slack + self.stroke_width / 2.;
        if !self.extent().grow(reach * 3.).contains(p) {
            return None;
        }
        if self.has_points() {
            let path = self.path();
            let inside = self.kind == Kind::Line && self.is_filled() && inside(&path, p);
            return (inside || distance(&path, p) <= reach).then_some(true);
        }
        let mut edge = self.outline();
        let within = inside(&edge, p);
        edge.extend(edge.first().copied());
        if !self.is_box() {
            return within.then_some(true);
        }
        let on = distance(&edge, p) <= reach;
        (within || on).then_some(on || self.is_filled())
    }

    /// The width text in this shape has.
    pub fn room(&self) -> f64 {
        let width = match self.kind {
            Kind::Ellipse => self.width * std::f64::consts::FRAC_1_SQRT_2,
            Kind::Diamond => self.width / 2.,
            Kind::Arrow | Kind::Line => return (self.width * 0.7).max(120.),
            _ if self.is_sticky() => self.width - GAP * 2.,
            _ => self.width,
        };
        (width - GAP * 2.).max(self.stroke_width + 8.)
    }

    /// How high the shape has to be for text of this height.
    pub fn height_for(&self, text: f64) -> f64 {
        let whole = text + GAP * 2.;
        match self.kind {
            Kind::Ellipse => whole * std::f64::consts::SQRT_2,
            Kind::Diamond => whole * 2.,
            _ => whole,
        }
    }

    pub fn font(&self, mono: &SharedString) -> Font {
        match self.font_family {
            Some(3 | 8) => font(mono.clone()),
            Some(2 | 6 | 7) => font(UI_FONT),
            _ => font(HAND_FONT),
        }
    }

    /// Lines the text up anew. Text without a width of its own is as wide as its lines.
    pub fn fit_text(&mut self, room: Option<f64>, window: &Window, cx: &App) {
        let own = (self.auto_resize == Some(false)).then_some(self.width);
        let room = room.or(own.filter(|_| self.container_id.is_none()));
        let source = self.source().to_string();
        let lines = self.wrap(room, window, cx);
        let width = lines.iter().map(|(_, line)| f64::from(f32::from(line.width()))).fold(0., f64::max);
        self.text = Some(lines.iter().map(|(range, _)| &source[range.clone()]).collect::<Vec<_>>().join("\n"));
        self.original_text = Some(source);
        self.width = own.filter(|_| self.container_id.is_none()).unwrap_or(width.ceil());
        self.height = lines.len() as f64 * self.line();
    }

    /// Makes the text as large as a sticky note of this size has room for.
    pub fn fit_sticky(&mut self, room: P, window: &Window, cx: &App) {
        const SIZES: [f64; 10] = [48., 40., 32., 28., 24., 20., 17., 14., 12., 10.];
        for size in SIZES {
            self.font_size = Some(size);
            let lines = self.wrap(Some(room[0]), window, cx);
            // A word that is broken in two asks for smaller letters.
            let source = self.source().as_bytes();
            let broken = lines.windows(2).any(|pair| pair[0].0.end == pair[1].0.start && !source[..pair[0].0.end].ends_with(b"\n"));
            if !broken && lines.len() as f64 * self.line() <= room[1] {
                break;
            }
        }
        self.fit_text(Some(room[0]), window, cx);
    }

    /// The lines of the text as it was typed: where each is in it, and its letters in full size.
    pub fn wrap(&self, room: Option<f64>, window: &Window, cx: &App) -> Vec<(Range<usize>, ShapedLine)> {
        let source = self.source();
        let shape = |range: &Range<usize>| self.shape(&source[range.clone()], 1., black(), window, cx);
        let mut lines = Vec::new();
        let mut start = 0;
        for paragraph in source.split('\n') {
            let end = start + paragraph.len();
            let mut rest = start..end;
            loop {
                let line = shape(&rest);
                let Some(room) = room.map(|room| px(room as f32 + 0.5)).filter(|room| line.width() > *room) else {
                    lines.push((rest, line));
                    break;
                };
                let text = &source[rest.clone()];
                let fits = |at: &usize| line.x_for_index(*at) <= room;
                let word = text.match_indices(' ').map(|(at, _)| at).filter(|at| *at > 0).take_while(fits).last();
                let (cut, skip) = match word {
                    Some(at) => (at, 1),
                    // Not even one word fits: break it, but always take a letter along.
                    None => {
                        let ends = text.char_indices().map(|(at, c)| at + c.len_utf8());
                        let least = text.chars().next().map_or(0, char::len_utf8);
                        (ends.take_while(fits).last().unwrap_or(least).max(least), 0)
                    }
                };
                let line = rest.start..rest.start + cut;
                lines.push((line.clone(), shape(&line)));
                rest.start = line.end + skip;
                if rest.start >= rest.end {
                    if skip == 1 {
                        lines.push((rest.end..rest.end, shape(&(rest.end..rest.end))));
                    }
                    break;
                }
            }
            start = end + 1;
        }
        lines
    }

    pub fn shape(&self, text: &str, zoom: f64, color: Hsla, window: &Window, cx: &App) -> ShapedLine {
        let run = TextRun {
            len: text.len(),
            font: self.font(&Theme::get(cx).mono),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let size = px((self.text_size() * zoom) as f32);
        window.text_system().shape_line(text.replace('\t', " ").into(), size, &[run], None)
    }

    /// Where a line of the text starts, for its width.
    pub fn line_start(&self, index: usize, width: f64) -> P {
        let slack = self.width - width;
        let x = match self.text_align.as_deref() {
            Some("center") => slack / 2.,
            Some("right") => slack,
            _ => 0.,
        };
        [self.x + x, self.y + index as f64 * self.line()]
    }
}

// ---- files ----------------------------------------------------------------

/// What is in a file. Elements are shared with the undo steps.
#[derive(Clone, Default)]
pub struct Scene {
    pub elements: Vec<Rc<Element>>,
    /// The pictures. Those that are not used any more stay for undoing, but are not saved.
    pub files: Files,
    /// The file without its elements and pictures.
    shell: Map<String, Value>,
}

impl Scene {
    /// Nothing if the text is not a drawing. An empty file is an empty drawing.
    pub fn parse(text: &str) -> Option<Scene> {
        if text.trim().is_empty() {
            return Some(Scene::default());
        }
        let Value::Object(mut shell) = serde_json::from_str(text).ok()? else { return None };
        let Value::Array(elements) = shell.remove("elements")? else { return None };
        let files = shell.remove("files").unwrap_or_default();
        let mut scene = Scene { elements: vec![], files: Files::new(), shell };
        scene.add_files(&files);
        for element in elements {
            let mut element: Element = serde_json::from_value(element).ok()?;
            // Names the place in the order; Excalidraw makes a new one when it is missing.
            element.rest.remove("index");
            if !element.is_deleted {
                scene.elements.push(Rc::new(element));
            }
        }
        Some(scene)
    }

    pub fn to_text(&self) -> String {
        let mut file = self.shell.clone();
        let mut default = |key: &str, value: Value| {
            file.entry(key).or_insert(value);
        };
        default("type", json!("excalidraw"));
        default("version", json!(2));
        default("source", json!("rubsidian"));
        default("appState", json!({ "gridSize": null, "viewBackgroundColor": "#ffffff" }));
        // Pictures are large, so they are not copied for this.
        #[derive(Serialize)]
        struct File<'a> {
            #[serde(flatten)]
            shell: Map<String, Value>,
            elements: Value,
            files: BTreeMap<&'a str, &'a Value>,
        }
        let elements = || self.elements.iter().map(|e| &**e);
        let file = File { shell: file, elements: elements_json(elements()), files: self.files_of(elements()) };
        serde_json::to_string_pretty(&file).expect("a drawing can be written") + "\n"
    }

    /// The pictures that these elements show, as they are in a file.
    pub fn files_of<'a>(&'a self, elements: impl Iterator<Item = &'a Element>) -> BTreeMap<&'a str, &'a Value> {
        elements.filter_map(|e| e.file()).filter_map(|id| Some((id, &self.files.get(id)?.entry))).collect()
    }

    /// Takes over pictures from another file.
    pub fn add_files(&mut self, files: &Value) {
        for (id, entry) in files.as_object().into_iter().flatten() {
            self.files.entry(id.clone()).or_insert_with(|| Rc::new(Picture::new(entry.clone())));
        }
    }

    /// Adds a picture and returns its name. One that is there already is not stored twice.
    pub fn add_picture(&mut self, picture: &NewPicture) -> String {
        if let Some((id, _)) = self.files.iter().find(|(_, known)| known.entry["dataURL"] == picture.url.as_str()) {
            return id.clone();
        }
        let id = new_id();
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(1, |t| t.as_millis() as i64);
        let entry = json!({ "id": id, "mimeType": picture.mime, "dataURL": picture.url, "created": now, "lastRetrieved": now });
        self.files.insert(id.clone(), Rc::new(Picture::new(entry)));
        id
    }

    pub fn extent(&self) -> Option<Rect> {
        extent(self.elements.iter().map(|e| &**e))
    }
}

pub fn extent<'a>(elements: impl Iterator<Item = &'a Element>) -> Option<Rect> {
    Rect::around(elements.flat_map(|e| {
        let rect = e.extent();
        [rect.min, rect.max]
    }))
}

/// Text that nothing was typed in yet is left out.
pub fn elements_json<'a>(elements: impl Iterator<Item = &'a Element>) -> Value {
    let shown = elements.filter(|e| e.kind != Kind::Text || !e.source().is_empty());
    let mut all = Vec::new();
    for element in shown {
        let Ok(Value::Object(mut value)) = serde_json::to_value(element) else { continue };
        // Excalidraw takes a missing arrowhead for the usual one, so say when there is none.
        let empty: &[&str] = match element.kind {
            Kind::Line | Kind::Arrow => &["startArrowhead", "endArrowhead", "startBinding", "endBinding", "lastCommittedPoint"],
            Kind::Text => &["containerId"],
            _ => &[],
        };
        for key in empty.iter().chain(&["frameId", "link"]) {
            value.entry(*key).or_insert(Value::Null);
        }
        all.push(Value::Object(value));
    }
    Value::Array(all)
}

// ---- pictures -------------------------------------------------------------

pub type Files = BTreeMap<String, Rc<Picture>>;

/// Larger pictures are made smaller, as the whole file is written at every change.
const LARGEST: u32 = 2000;

/// A picture in a drawing. It is only decoded once it is shown.
pub struct Picture {
    entry: Value,
    decoded: RefCell<Decoded>,
    /// Turned, mirrored and see-through copies, the last ones used.
    copies: RefCell<Vec<(Copied, Arc<RenderImage>)>>,
}

enum Decoded {
    No,
    Busy,
    Failed,
    Yes(Arc<RenderImage>),
}

/// What makes one copy of a picture different from another.
type Copied = [i64; 9];

/// A picture on its way into a drawing.
pub struct NewPicture {
    mime: &'static str,
    url: String,
    pub size: P,
}

impl NewPicture {
    /// Nothing if it cannot be read. This takes a while, so not for the main thread.
    pub fn read(from: Attachment) -> Option<NewPicture> {
        use image::ImageFormat::*;
        let mut bytes = match from {
            Attachment::Data { bytes, .. } => bytes,
            Attachment::File(path) => std::fs::read(path).ok()?,
        };
        let format = image::guess_format(&bytes).ok()?;
        let mut picture = decode(&bytes)?;
        let large = picture.width().max(picture.height()) > LARGEST;
        if large {
            picture = picture.resize(LARGEST, LARGEST, image::imageops::FilterType::Triangle);
        }
        let mime = match format {
            Png if !large => "image/png",
            Gif if !large => "image/gif",
            WebP if !large => "image/webp",
            Jpeg if !large => "image/jpeg",
            Jpeg => {
                bytes.clear();
                let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90);
                picture.to_rgb8().write_with_encoder(encoder).ok()?;
                "image/jpeg"
            }
            _ => {
                let mut png = std::io::Cursor::new(Vec::new());
                picture.to_rgba8().write_to(&mut png, Png).ok()?;
                bytes = png.into_inner();
                "image/png"
            }
        };
        let url = format!("data:{mime};base64,{}", BASE64_STANDARD.encode(&bytes));
        Some(NewPicture { mime, url, size: [picture.width() as f64, picture.height() as f64] })
    }
}

/// The right way up, as cameras only note how they were held.
fn decode(bytes: &[u8]) -> Option<image::DynamicImage> {
    use image::ImageDecoder;
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let way = decoder.orientation().ok();
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(way) = way {
        picture.apply_orientation(way);
    }
    (picture.width() > 0 && picture.height() > 0).then_some(picture)
}

fn decode_url(url: &str, svg: SvgRenderer) -> Option<Arc<RenderImage>> {
    let (kind, data) = url.strip_prefix("data:")?.split_once(',')?;
    let bytes = BASE64_STANDARD.decode(data).ok()?;
    if kind.starts_with("image/svg") {
        return Image::from_bytes(ImageFormat::Svg, bytes).to_image_data(svg).ok();
    }
    let mut pixels = decode(&bytes)?.into_rgba8();
    // gpui wants blue first.
    pixels.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

impl Picture {
    fn new(entry: Value) -> Picture {
        Picture { entry, decoded: RefCell::new(Decoded::No), copies: RefCell::default() }
    }

    /// Decodes it in the background the first time, and paints the windows again after that.
    fn load(self: &Rc<Self>, cx: &mut App) {
        if !matches!(*self.decoded.borrow(), Decoded::No) {
            return;
        }
        let Some(url) = self.entry["dataURL"].as_str().map(str::to_string) else {
            self.decoded.replace(Decoded::Failed);
            return;
        };
        self.decoded.replace(Decoded::Busy);
        let svg = cx.svg_renderer();
        let work = cx.background_executor().spawn(async move { decode_url(&url, svg) });
        let this = Rc::downgrade(self);
        cx.spawn(async move |cx| {
            let found = work.await;
            if let Some(this) = this.upgrade() {
                this.decoded.replace(found.map_or(Decoded::Failed, Decoded::Yes));
                cx.update(|cx| cx.refresh_windows());
            }
        })
        .detach();
    }

    /// gpui paints pictures upright and solid only. For anything else this makes a copy that
    /// fills the upright box around the element.
    fn copy_for(&self, element: &Element, image: &Arc<RenderImage>) -> Option<Arc<RenderImage>> {
        let ([w, h], crop, flips) = (element.rect().size().map(|v| v.max(1e-3)), element.crop(), element.flips());
        let round = |v: f64| (v * 1000.).round() as i64;
        let [left, top, wide, high] = crop.map(round);
        let copied =
            [round(element.angle), round(w / h), round(element.opacity), flips[0] as i64, flips[1] as i64, left, top, wide, high];
        let mut copies = self.copies.borrow_mut();
        if let Some(i) = copies.iter().position(|(known, _)| *known == copied) {
            let found = copies.remove(i);
            copies.push(found.clone());
            return Some(found.1);
        }

        let (size, source) = (image.size(0), image.as_bytes(0)?);
        let (across, down) = (size.width.0 as i64, size.height.0 as i64);
        let around = element.extent().size().map(|v| v.max(1e-3));
        let scale = (across as f64 * crop[2] / w).min(1200. / around[0].max(around[1]));
        let out = around.map(|v| (v * scale).round().max(1.) as u32);
        let opacity = (element.opacity / 100.).clamp(0., 1.);
        let pixels = image::RgbaImage::from_fn(out[0], out[1], |x, y| {
            let at = [(x as f64 + 0.5) / out[0] as f64 - 0.5, (y as f64 + 0.5) / out[1] as f64 - 0.5];
            let p = rotate([at[0] * around[0], at[1] * around[1]], [0., 0.], -element.angle);
            // Soft at the edges, so that they do not look like stairs.
            let edge = |i: usize, side: f64| ((side / 2. - p[i].abs()) * scale + 0.5).clamp(0., 1.);
            let cover = if element.angle == 0. { 1. } else { edge(0, w) * edge(1, h) };
            if cover == 0. {
                return image::Rgba([0; 4]);
            }
            let part = |i: usize, side: f64| {
                let t = (p[i] / side + 0.5).clamp(0., 1.);
                crop[i] + crop[i + 2] * if flips[i] { 1. - t } else { t }
            };
            let (u, v) = (part(0, w) * across as f64 - 0.5, part(1, h) * down as f64 - 0.5);
            let (mut sum, mut alpha) = ([0.; 3], 0.);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (sx, sy) = (u.floor() as i64 + dx, v.floor() as i64 + dy);
                let weight = (1. - (u - sx as f64).abs()) * (1. - (v - sy as f64).abs());
                let i = (sy.clamp(0, down - 1) * across + sx.clamp(0, across - 1)) as usize * 4;
                let a = source[i + 3] as f64 * weight;
                (0..3).for_each(|c| sum[c] += source[i + c] as f64 * a);
                alpha += a;
            }
            let [a, b, c] = sum.map(|v| (v / alpha.max(1e-9)).round() as u8);
            image::Rgba([a, b, c, (alpha * cover * opacity).round() as u8])
        });
        let copy = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
        if copies.len() >= 6 {
            copies.remove(0);
        }
        copies.push((copied, copy.clone()));
        Some(copy)
    }

    /// False if there is nothing to show.
    fn paint(self: &Rc<Self>, element: &Element, view: &View, window: &mut Window, cx: &mut App) -> bool {
        self.load(cx);
        let image = match &*self.decoded.borrow() {
            Decoded::Yes(image) => image.clone(),
            Decoded::Failed => return false,
            _ => return true,
        };
        let area = |rect: Rect| Bounds::from_corners(view.to_screen(rect.min), view.to_screen(rect.max));
        if element.angle != 0. || element.opacity < 100. || element.flips() != [false; 2] {
            let Some(copy) = self.copy_for(element, &image) else { return false };
            let area = area(element.extent());
            return window.paint_image(area, area, Corners::default(), copy, 0, false).is_ok();
        }
        let (rect, [left, top, wide, high]) = (element.rect(), element.crop());
        let whole = [rect.size()[0] / wide, rect.size()[1] / high];
        let min = sub(rect.min, [left * whole[0], top * whole[1]]);
        let corners = Corners::all(px((element.radius() * view.zoom) as f32));
        window.paint_image(area(rect), area(Rect { min, max: add(min, whole) }), corners, image, 0, false).is_ok()
    }
}

// ---- geometry -------------------------------------------------------------

fn inside(polygon: &[P], p: P) -> bool {
    let mut within = false;
    for (i, a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            within = !within;
        }
    }
    within
}

/// From `p` to the nearest place on a line.
pub fn distance(path: &[P], p: P) -> f64 {
    let single = path.first().map_or(f64::MAX, |a| length(sub(p, *a)));
    path.windows(2).fold(single, |best, pair| {
        let (a, along) = (pair[0], sub(pair[1], pair[0]));
        let t = (sub(p, a)[0] * along[0] + sub(p, a)[1] * along[1]) / (along[0].powi(2) + along[1].powi(2)).max(1e-9);
        best.min(length(sub(p, add(a, mul(along, t.clamp(0., 1.))))))
    })
}

/// Where a line from `from` to the middle of a shape has to end so that it just does not touch
/// it. Nothing when it starts inside.
pub fn dock(shape: &Element, from: P) -> Option<P> {
    let (edge, to) = (shape.outline(), shape.rect().center());
    if inside(&edge, from) {
        return None;
    }
    let way = sub(to, from);
    let cross = |a: P, b: P| a[0] * b[1] - a[1] * b[0];
    let first = (0..edge.len()).filter_map(|i| {
        let (a, b) = (edge[i], edge[(i + 1) % edge.len()]);
        let side = sub(b, a);
        let turn = cross(way, side);
        let t = cross(sub(a, from), side) / turn;
        let u = cross(sub(a, from), way) / turn;
        (turn != 0. && (0. ..=1.).contains(&t) && (-1e-9..=1. + 1e-9).contains(&u)).then_some(t)
    });
    let t = first.min_by(f64::total_cmp)?;
    let back = (GAP / length(way).max(1e-9)).min(t);
    Some(mix(from, to, t - back))
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Move(P),
    Line(P),
    Curve(P, P, P),
    Close,
}

/// A smooth line through all points.
fn curve(points: &[P], closed: bool) -> Vec<Step> {
    let n = points.len();
    let Some(&first) = points.first() else { return vec![] };
    let at = |i: isize| match closed {
        true => points[i.rem_euclid(n as isize) as usize],
        false => points[i.clamp(0, n as isize - 1) as usize],
    };
    let mut steps = vec![Step::Move(first)];
    for i in 0..(if closed { n } else { n - 1 }) as isize {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        steps.push(Step::Curve(add(b, mul(sub(c, a), 1. / 6.)), sub(c, mul(sub(d, b), 1. / 6.)), c));
    }
    if closed {
        steps.push(Step::Close);
    }
    steps
}

fn flatten(steps: &[Step]) -> Vec<P> {
    let mut points: Vec<P> = Vec::new();
    for step in steps {
        match *step {
            Step::Move(p) | Step::Line(p) => points.push(p),
            Step::Curve(b, c, d) => {
                let a = *points.last().unwrap_or(&b);
                points.extend((1..=8).map(|i| {
                    let t = i as f64 / 8.;
                    let (ab, bc, cd) = (mix(a, b, t), mix(b, c, t), mix(c, d, t));
                    mix(mix(ab, bc, t), mix(bc, cd, t), t)
                }));
            }
            Step::Close => {}
        }
    }
    points
}

/// Draws like a hand would: the same wobble every time for the same seed.
struct Hand {
    state: u64,
    rough: f64,
}

impl Hand {
    fn steady() -> Hand {
        Hand { state: 1, rough: 0. }
    }

    fn of(element: &Element) -> Hand {
        let [w, h] = element.rect().size();
        // Small shapes would fall apart.
        let calm = if w.max(h) < 20. { 3. } else if w.min(h) < 20. && element.is_box() { 2. } else { 1. };
        Hand { state: element.seed.unsigned_abs() | 1, rough: element.roughness.clamp(0., 3.) / calm }
    }

    /// Between -`most` and `most`.
    fn slip(&mut self, most: f64) -> f64 {
        self.state = self.state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.state >> 33) as f64 / (1u64 << 31) as f64 * 2. - 1.) * most * self.rough
    }

    fn line(&mut self, a: P, b: P) -> Step {
        if self.rough == 0. {
            return Step::Line(b);
        }
        let way = sub(b, a);
        let far = length(way);
        let most = (far / 10.).min(2.) * (1. - (far - 200.) / 500.).clamp(0.4, 1.);
        // A long line bends a little to one side.
        let bend = self.slip((far / 200.).min(2.));
        let side = mul([way[1], -way[0]], bend / far.max(1.));
        let t = 0.3 + self.slip(0.1);
        let mut near = |t: f64| add(add(mix(a, b, t), side), [self.slip(most), self.slip(most)]);
        Step::Curve(near(t), near(t * 2.), b)
    }

    /// A closed shape with round corners.
    fn polygon(&mut self, corners: &[P], radius: f64) -> Vec<Step> {
        let n = corners.len();
        let near = |from: P, to: P| {
            let far = length(sub(to, from)).max(1e-9);
            mix(from, to, (radius / far).min(0.5))
        };
        let first = near(corners[0], corners[1]);
        let mut steps = vec![Step::Move(first)];
        for i in 0..n {
            let (a, b, c) = (corners[i], corners[(i + 1) % n], corners[(i + 2) % n]);
            let (from, to) = (near(a, b), near(b, a));
            steps.push(self.line(from, to));
            if radius > 0. {
                let end = near(b, c);
                steps.push(Step::Curve(mix(to, b, 0.6), mix(end, b, 0.6), end));
            }
        }
        steps.push(Step::Close);
        steps
    }

    fn ellipse(&mut self, rect: Rect) -> Vec<Step> {
        let ([cx, cy], [w, h]) = (rect.center(), rect.size());
        let (rx, ry) = (w / 2. + self.slip((w * 0.02).min(2.)), h / 2. + self.slip((h * 0.02).min(2.)));
        let count = if self.rough == 0. { 24 } else { 10 };
        let start = self.slip(PI);
        let points: Vec<P> = (0..count)
            .map(|i| (start + i as f64 / count as f64 * TAU).sin_cos())
            .map(|(s, c)| [cx + c * rx + self.slip((w / 40.).min(1.5)), cy + s * ry + self.slip((h / 40.).min(1.5))])
            .collect();
        curve(&points, true)
    }

    fn through(&mut self, points: &[P], curved: bool) -> Vec<Step> {
        if !curved {
            let mut steps: Vec<Step> = points.first().map(|p| Step::Move(*p)).into_iter().collect();
            steps.extend(points.windows(2).map(|pair| self.line(pair[0], pair[1])));
            return steps;
        }
        let last = points.len() - 1;
        let moved: Vec<P> = points
            .iter()
            .enumerate()
            .map(|(i, p)| if i == 0 || i == last { *p } else { add(*p, [self.slip(1.5), self.slip(1.5)]) })
            .collect();
        curve(&moved, false)
    }
}

/// Parallel lines that fill a shape.
fn hatch(polygon: &[P], angle: f64, gap: f64, hand: &mut Hand) -> Vec<Step> {
    let turned: Vec<P> = polygon.iter().map(|p| rotate(*p, [0., 0.], -angle)).collect();
    let Some(rect) = Rect::around(turned.iter().copied()) else { return vec![] };
    let gap = gap.max(rect.size()[1] / 400.).max(0.5);
    let mut steps = vec![];
    let mut y = rect.min[1] + gap / 2.;
    while y < rect.max[1] {
        let mut cuts: Vec<f64> = (0..turned.len())
            .map(|i| (turned[i], turned[(i + 1) % turned.len()]))
            .filter(|(a, b)| (a[1] > y) != (b[1] > y))
            .map(|(a, b)| a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]))
            .collect();
        cuts.sort_by(f64::total_cmp);
        for pair in cuts.chunks_exact(2) {
            let (a, b) = (rotate([pair[0], y], [0., 0.], angle), rotate([pair[1], y], [0., 0.], angle));
            steps.push(Step::Move(a));
            steps.push(hand.line(a, b));
        }
        y += gap;
    }
    steps
}

/// The edge of a pen stroke: thinner where the pen was fast, or as hard as it was pressed.
fn brush(points: &[P], pressures: &[f64], size: f64) -> Vec<Step> {
    let mut path: Vec<P> = Vec::new();
    let mut hard: Vec<f64> = Vec::new();
    for (i, p) in points.iter().enumerate() {
        let last = path.last().copied();
        let p = match last {
            // Takes the shaking out.
            Some(last) if i + 1 < points.len() => mix(last, *p, 0.6),
            _ => *p,
        };
        if last.is_none_or(|last| length(sub(p, last)) > size * 0.05) {
            path.push(p);
            hard.push(pressures.get(i).copied().unwrap_or(-1.));
        }
    }
    let circle = |at: P, radius: f64| {
        let points: Vec<P> = (0..12).map(|i| rotate(add(at, [radius, 0.]), at, i as f64 / 12. * TAU)).collect();
        curve(&points, true)
    };
    if path.len() < 2 {
        return path.first().map(|p| circle(*p, size * 0.45)).unwrap_or_default();
    }
    let mut pressure = 0.5;
    let radii: Vec<f64> = (0..path.len())
        .map(|i| {
            if hard[i] >= 0. {
                pressure = hard[i];
            } else if i > 0 {
                let speed = (length(sub(path[i], path[i - 1])) / size).min(1.);
                pressure += (1. - speed - pressure) * speed * 0.275;
            }
            size * (0.5 - 0.6 * (0.5 - pressure)).max(0.08)
        })
        .collect();
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let last = path.len() - 1;
    for (i, (p, radius)) in path.iter().zip(&radii).enumerate() {
        let way = |a: P, b: P| {
            let way = sub(b, a);
            mul(way, 1. / length(way).max(1e-9))
        };
        let before = way(path[i.saturating_sub(1)], path[i.max(1)]);
        let after = way(path[i.min(last - 1)], path[(i + 1).min(last)]);
        let side = |way: P| mul([-way[1], way[0]], *radius);
        if before[0] * after[0] + before[1] * after[1] < 0.3 && i > 0 && i < last {
            // Around a sharp corner.
            for t in 0..=6 {
                let turn = rotate(side(before), [0., 0.], t as f64 / 6. * PI);
                left.push(add(*p, turn));
                right.push(sub(*p, turn));
            }
            left.push(add(*p, side(after)));
            right.push(sub(*p, side(after)));
        } else {
            let side = side(mix(before, after, 0.5));
            let side = mul(side, radius / length(side).max(1e-9));
            left.push(add(*p, side));
            right.push(sub(*p, side));
        }
    }
    let cap = |at: P, from: P| (1..6).map(move |i| rotate(from, at, -(i as f64) / 6. * PI));
    let mut edge = left.clone();
    edge.extend(cap(path[last], left[left.len() - 1]));
    edge.extend(right.iter().rev());
    edge.extend(cap(path[0], right[0]));
    curve(&edge, true)
}

// ---- painting -------------------------------------------------------------

/// The color a drawing asks for. Drawings store colors for a light page; on a dark one light
/// and dark are swapped. Nothing for transparent ones.
pub fn color(text: &str, dark: bool, opacity: f64) -> Option<Hsla> {
    let hex = text.strip_prefix('#').unwrap_or(match text {
        "transparent" | "" => return None,
        "white" => "ffffff",
        "red" => "ff0000",
        "green" => "008000",
        "blue" => "0000ff",
        "black" => "000000",
        _ => &INK[1..],
    });
    let hex: String = if hex.len() < 6 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.into() };
    let value = u32::from_str_radix(&hex, 16).ok()?;
    let mut color = Hsla::from(rgba(if hex.len() == 8 { value } else { value << 8 | 0xff }));
    if dark {
        color.l = 0.1 + (1. - color.l) * 0.9;
    }
    color.a *= (opacity / 100.).clamp(0., 1.) as f32;
    (color.a > 0.).then_some(color)
}

/// What part of a drawing is where on screen.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub bounds: Bounds<Pixels>,
    /// The place in the drawing that is at the top left.
    pub offset: P,
    pub zoom: f64,
}

impl View {
    pub fn to_screen(&self, p: P) -> Point<Pixels> {
        let [x, y] = mul(sub(p, self.offset), self.zoom);
        self.bounds.origin + point(px(x as f32), px(y as f32))
    }

    pub fn from_screen(&self, at: Point<Pixels>) -> P {
        let at = at - self.bounds.origin;
        add(self.offset, mul([f32::from(at.x) as f64, f32::from(at.y) as f64], 1. / self.zoom))
    }

    pub fn area(&self) -> Rect {
        Rect { min: self.offset, max: self.from_screen(self.bounds.bottom_right()) }
    }

    fn fill(&self, steps: &[Step], color: Hsla, window: &mut Window) {
        let options = FillOptions { fill_rule: FillRule::NonZero };
        self.trace(PathBuilder::fill().with_style(PathStyle::Fill(options)), steps, color, window);
    }

    fn stroke(&self, steps: &[Step], width: f64, dashes: &[f64], color: Hsla, window: &mut Window) {
        let options = StrokeOptions {
            line_width: ((width * self.zoom) as f32).max(0.5),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        let mut builder = PathBuilder::stroke(px(1.)).with_style(PathStyle::Stroke(options));
        if !dashes.is_empty() {
            let dashes: Vec<Pixels> = dashes.iter().map(|d| px((d * self.zoom) as f32)).collect();
            builder = builder.dash_array(&dashes);
        }
        self.trace(builder, steps, color, window);
    }

    fn trace(&self, mut builder: PathBuilder, steps: &[Step], color: Hsla, window: &mut Window) {
        for step in steps {
            match *step {
                Step::Move(p) => builder.move_to(self.to_screen(p)),
                Step::Line(p) => builder.line_to(self.to_screen(p)),
                Step::Curve(a, b, p) => builder.cubic_bezier_to(self.to_screen(p), self.to_screen(a), self.to_screen(b)),
                Step::Close => builder.close(),
            }
        }
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    }
}

fn turned(steps: Vec<Step>, about: P, angle: f64) -> Vec<Step> {
    if angle == 0. {
        return steps;
    }
    let turn = |p| rotate(p, about, angle);
    let each = |step| match step {
        Step::Move(p) => Step::Move(turn(p)),
        Step::Line(p) => Step::Line(turn(p)),
        Step::Curve(a, b, p) => Step::Curve(turn(a), turn(b), turn(p)),
        Step::Close => Step::Close,
    };
    steps.into_iter().map(each).collect()
}

/// Paints everything that is in view, in order.
pub fn paint(elements: &[Rc<Element>], files: &Files, view: &View, page: Hsla, window: &mut Window, cx: &mut App) {
    let area = view.area();
    let arrows: Vec<&str> = elements.iter().filter(|e| e.is_linear()).map(|e| e.id.as_str()).collect();
    for element in elements {
        let rect = element.extent().grow(element.stroke_width * 3. + 20.);
        if (0..2).any(|i| rect.max[i] < area.min[i] || rect.min[i] > area.max[i]) {
            continue;
        }
        if element.container_id.as_deref().is_some_and(|id| arrows.contains(&id)) {
            // A label on a line interrupts it.
            let rect = element.rect().grow(3.);
            window.paint_quad(fill(Bounds::from_corners(view.to_screen(rect.min), view.to_screen(rect.max)), page));
        }
        paint_element(element, files, view, window, cx);
    }
}

fn paint_element(element: &Element, files: &Files, view: &View, window: &mut Window, cx: &mut App) {
    // Sticky notes are bright paper in the dark too.
    let dark = Theme::get(cx).dark && !element.is_sticky();
    let ink = color(&element.stroke_color, dark, element.opacity);
    let back = color(&element.background_color, dark, element.opacity);
    let (rect, width) = (element.rect(), element.stroke_width);
    let turn = |steps| turned(steps, rect.center(), element.angle);
    match &element.kind {
        Kind::Text => {
            if let Some(ink) = ink {
                paint_text(element, view, ink, window, cx);
            }
            return;
        }
        Kind::Freedraw => {
            let Some(ink) = ink else { return };
            let at = [element.x, element.y];
            let points: Vec<P> = element.points.iter().flatten().map(|p| add(at, *p)).collect();
            let pressures = element.pressures.as_deref().filter(|_| element.simulate_pressure != Some(true));
            return view.fill(&turn(brush(&points, pressures.unwrap_or(&[]), width * 4.25)), ink, window);
        }
        Kind::Image | Kind::Other(_) => {
            let picture = element.file().and_then(|id| files.get(id)).filter(|_| element.kind == Kind::Image);
            if picture.is_some_and(|picture| picture.paint(element, view, window, cx)) {
                return;
            }
            let name = if let Kind::Other(name) = &element.kind { name } else { "picture" };
            let edge = turn(Hand::steady().polygon(&rect.corners(), 0.));
            let theme = Theme::get(cx).clone();
            view.stroke(&edge, 1., &[4., 4.], theme.faint, window);
            let note = Element { font_family: Some(2), font_size: Some(14.), ..Default::default() };
            let line = note.shape(&format!("{name} (not shown)"), view.zoom, theme.faint, window, cx);
            let at = view.to_screen(add(rect.min, [8., 6.]));
            line.paint(at, px((18. * view.zoom) as f32), TextAlign::Left, None, window, cx).ok();
            return;
        }
        _ => {}
    }

    if element.is_sticky() && element.angle == 0. && element.opacity > 50. {
        let shadow = |y: f64, blur: f64, strength: f32| BoxShadow {
            color: black().opacity(strength),
            offset: point(px(0.), px((y * view.zoom) as f32)),
            blur_radius: px((blur * view.zoom) as f32),
            spread_radius: px(0.),
            inset: false,
        };
        let area = Bounds::from_corners(view.to_screen(rect.min), view.to_screen(rect.max));
        window.paint_drop_shadows(area, Corners::default(), &[shadow(6., 14., 0.16), shadow(1., 3., 0.14)]);
    }

    let hand = &mut Hand::of(element);
    let points: Vec<P> = element.points.iter().flatten().map(|p| add([element.x, element.y], *p)).collect();
    if element.is_linear() && points.len() < 2 {
        return;
    }
    let closed = element.kind == Kind::Line && points.len() > 2 && length(sub(points[0], points[points.len() - 1])) < 1.;
    if let Some(back) = back.filter(|_| element.is_box() || closed) {
        let edge = match element.kind {
            Kind::Ellipse => Hand::steady().ellipse(rect),
            Kind::Line => Hand::steady().through(&points, element.is_curved()),
            _ => Hand::steady().polygon(&element.vertices(), element.radius()),
        };
        if element.fill_style == "solid" {
            view.fill(&turn(edge), back, window);
        } else {
            let edge = flatten(&edge);
            let mut lines = hatch(&edge, -PI / 4., width * 4., hand);
            if element.fill_style == "cross-hatch" {
                lines.extend(hatch(&edge, PI / 4., width * 4., hand));
            }
            view.stroke(&turn(lines), width / 2., &[], back, window);
        }
    }
    let Some(ink) = ink else { return };
    let dashes = match element.stroke_style.as_str() {
        "dashed" => vec![8., 8. + width],
        "dotted" => vec![0.1, 5. + width],
        _ => vec![],
    };
    // A sketched line is drawn twice, one that is dashed would lose its gaps.
    let passes = if hand.rough > 0. && dashes.is_empty() { 2 } else { 1 };
    let mut steps = Vec::new();
    for _ in 0..passes {
        steps.extend(match element.kind {
            Kind::Ellipse => hand.ellipse(rect),
            Kind::Line | Kind::Arrow => hand.through(&points, element.is_curved()),
            _ => hand.polygon(&element.vertices(), element.radius()),
        });
    }
    view.stroke(&turn(steps), width, &dashes, ink, window);
    if element.is_linear() {
        let mut path = match element.is_curved() {
            true => flatten(&curve(&points, false)),
            false => points,
        };
        for head in [&element.end_arrowhead, &element.start_arrowhead] {
            if let Some(head) = head {
                let (edge, solid) = arrowhead(head, &path, width, hand);
                match solid {
                    true => view.fill(&turn(edge), ink, window),
                    false => view.stroke(&turn(edge), width, &[], ink, window),
                }
            }
            path.reverse();
        }
    }
}

/// The tip at the end of `path`, and whether it is filled.
fn arrowhead(name: &str, path: &[P], width: f64, hand: &mut Hand) -> (Vec<Step>, bool) {
    let tip = path[path.len() - 1];
    let whole: f64 = path.windows(2).map(|pair| length(sub(pair[1], pair[0]))).sum();
    let size = (12. + width * 4.).min(whole / 2.);
    // Looking back a little, so that the last bit of a curve does not turn it.
    let from = path.iter().rev().find(|p| length(sub(**p, tip)) >= size * 0.8).unwrap_or(&path[0]);
    let back = mul(sub(*from, tip), size / length(sub(*from, tip)).max(1e-9));
    let wing = |angle: f64| add(tip, rotate(back, [0., 0.], angle));
    match name {
        "triangle" | "triangle_outline" => {
            let (a, b) = (wing(0.42), wing(-0.42));
            (vec![Step::Move(tip), Step::Line(a), Step::Line(b), Step::Close], name == "triangle")
        }
        "dot" | "circle" | "circle_outline" => {
            let (center, r) = (add(tip, mul(back, 0.3)), size * 0.3);
            let rect = Rect { min: center, max: center }.grow(r);
            (Hand::steady().ellipse(rect), name != "circle_outline")
        }
        "bar" => {
            let side = mul([back[1], -back[0]], 0.5);
            (vec![Step::Move(add(tip, side)), Step::Line(sub(tip, side))], false)
        }
        _ => {
            let (a, b) = (wing(0.42), wing(-0.42));
            (vec![Step::Move(a), hand.line(a, tip), Step::Move(b), hand.line(b, tip)], false)
        }
    }
}

fn paint_text(element: &Element, view: &View, ink: Hsla, window: &mut Window, cx: &mut App) {
    let height = element.line();
    // Too small to read, and nothing the glyph cache should be filled with.
    if element.text_size() * view.zoom < 1.5 {
        return;
    }
    let text = element.text.as_deref().unwrap_or("");
    for (i, line) in text.split('\n').enumerate() {
        let shaped = element.shape(line, view.zoom, ink, window, cx);
        let width = f64::from(f32::from(shaped.width())) / view.zoom;
        let start = element.line_start(i, width);
        if element.angle == 0. {
            let height = px((height * view.zoom) as f32);
            shaped.paint(view.to_screen(start), height, TextAlign::Left, None, window, cx).ok();
        } else {
            let steps = letters(element, line, start);
            view.fill(&turned(steps, element.rect().center(), element.angle), ink, window);
        }
    }
}

/// A line of text as shapes, since letters themselves cannot be painted at an angle.
fn letters(element: &Element, line: &str, start: P) -> Vec<Step> {
    struct Pen<'a> {
        steps: &'a mut Vec<Step>,
        at: P,
        scale: f64,
        last: P,
    }
    impl Pen<'_> {
        fn place(&self, x: f32, y: f32) -> P {
            add(self.at, [x as f64 * self.scale, -y as f64 * self.scale])
        }
    }
    impl ttf_parser::OutlineBuilder for Pen<'_> {
        fn move_to(&mut self, x: f32, y: f32) {
            self.last = self.place(x, y);
            self.steps.push(Step::Move(self.last));
        }
        fn line_to(&mut self, x: f32, y: f32) {
            self.last = self.place(x, y);
            self.steps.push(Step::Line(self.last));
        }
        fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
            let (c, to) = (self.place(a, b), self.place(x, y));
            self.steps.push(Step::Curve(mix(self.last, c, 2. / 3.), mix(to, c, 2. / 3.), to));
            self.last = to;
        }
        fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
            self.last = self.place(x, y);
            self.steps.push(Step::Curve(self.place(a, b), self.place(c, d), self.last));
        }
        fn close(&mut self) {
            self.steps.push(Step::Close);
        }
    }
    let hand = !matches!(element.font_family, Some(2 | 3 | 6 | 7 | 8));
    let data = if hand { crate::assets::HAND } else { crate::assets::SANS };
    let mut steps = Vec::new();
    let Ok(face) = ttf_parser::Face::parse(data, 0) else { return steps };
    let scale = element.text_size() / face.units_per_em() as f64;
    let (up, down) = (face.ascender() as f64 * scale, -face.descender() as f64 * scale);
    let mut at = add(start, [0., (element.line() - up - down) / 2. + up]);
    for c in line.chars() {
        let Some(glyph) = face.glyph_index(c) else {
            at[0] += element.text_size() / 2.;
            continue;
        };
        face.outline_glyph(glyph, &mut Pen { steps: &mut steps, at, scale, last: at });
        at[0] += face.glyph_hor_advance(glyph).unwrap_or(0) as f64 * scale;
    }
    steps
}

// ---- in notes -------------------------------------------------------------

/// A drawing as notes show it.
pub struct Preview {
    pub scene: Scene,
    area: Rect,
}

impl Preview {
    pub fn size(&self) -> (f32, f32) {
        let [w, h] = self.area.size();
        (w as f32, h as f32)
    }

    pub fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let theme = Theme::get(cx).clone();
        if self.scene.elements.is_empty() {
            window.paint_quad(outline(bounds, theme.border, BorderStyle::Dashed).corner_radii(px(6.)));
            return;
        }
        let zoom = f64::from(bounds.size.width / px(self.size().0));
        let view = View { bounds, offset: self.area.min, zoom };
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            paint(&self.scene.elements, &self.scene.files, &view, theme.bg, window, cx)
        });
    }
}

/// The drawing in a file, read again only after the file changed.
pub fn preview(path: &FilePath) -> Option<Rc<Preview>> {
    type Known = HashMap<PathBuf, (Option<SystemTime>, Option<Rc<Preview>>)>;
    thread_local!(static KNOWN: RefCell<Known> = RefCell::default());
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let known = KNOWN.with_borrow(|known| known.get(path).filter(|(time, _)| *time == modified).cloned());
    if let Some((_, preview)) = known {
        return preview;
    }
    let scene = std::fs::read_to_string(path).ok().and_then(|text| Scene::parse(&text));
    let preview = scene.map(|scene| {
        let area = scene.extent().map(|area| area.grow(12.)).unwrap_or(Rect { min: [0., 0.], max: [260., 80.] });
        Rc::new(Preview { scene, area })
    });
    KNOWN.with_borrow_mut(|known| known.insert(path.to_path_buf(), (modified, preview.clone())));
    preview
}

/// The element that shows a drawing in a note.
pub fn embed(path: &FilePath) -> impl IntoElement + use<> {
    let preview = preview(path);
    canvas(|_, _, _| {}, move |bounds, _, window, cx| {
        if let Some(preview) = &preview {
            preview.paint(bounds, window, cx);
        }
    })
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test; // gpui exports a `test` macro of its own

    #[test]
    fn files_keep_what_we_do_not_know() {
        let text = r##"{"type":"excalidraw","version":2,"source":"x","elements":[
            {"id":"a","type":"rectangle","x":1,"y":2,"width":30,"height":40,"index":"a0","customData":{"k":1},"boundElements":null},
            {"id":"b","type":"image","x":0,"y":0,"width":5,"height":5,"fileId":"f1"},
            {"id":"c","type":"arrow","x":0,"y":0,"points":[[0,0],[5,5]],"endArrowhead":null,
             "startBinding":{"elementId":"a","focus":0.2,"gap":3}},
            {"id":"d","type":"text","text":"gone","isDeleted":true}],
            "appState":{"theme":"dark"},"files":{"f1":{"dataURL":"data:"}}}"##;
        let scene = Scene::parse(text).unwrap();
        assert_eq!(scene.elements.len(), 3);
        assert_eq!(scene.elements[1].kind, Kind::Image);
        let again: Value = serde_json::from_str(&scene.to_text()).unwrap();
        assert_eq!(again["elements"][0]["customData"]["k"], 1);
        assert_eq!(again["elements"][1]["type"], "image");
        assert_eq!(again["elements"][1]["fileId"], "f1");
        assert_eq!(again["elements"][2]["startBinding"]["focus"], 0.2);
        assert!(again["elements"][2].as_object().unwrap()["endArrowhead"].is_null());
        assert_eq!(again["files"]["f1"]["dataURL"], "data:");
        assert_eq!(again["appState"]["theme"], "dark");
        assert!(Scene::parse("").unwrap().elements.is_empty());
        for bad in ["{", "[]", "{}", "{\"elements\":[3]}", "hello"] {
            assert!(Scene::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn shapes_know_what_is_on_them() {
        let mut shape = Element { width: 100., height: 60., ..Element::new(Kind::Ellipse) };
        assert_eq!(shape.hit([50., 30.], 4.), Some(false));
        assert_eq!(shape.hit([0., 30.], 4.), Some(true));
        assert_eq!(shape.hit([3., 3.], 4.), None);
        shape.background_color = "#ffffff".into();
        assert_eq!(shape.hit([50., 30.], 4.), Some(true));
        shape.kind = Kind::Rectangle;
        shape.angle = PI / 2.;
        assert_eq!(shape.hit([50., -15.], 1.), Some(true));
        assert_eq!(shape.hit([5., 30.], 1.), None);
    }

    #[test]
    fn arrows_stop_at_the_edge() {
        for kind in [Kind::Rectangle, Kind::Ellipse, Kind::Diamond] {
            let shape = Element { width: 100., height: 100., ..Element::new(kind) };
            let end = dock(&shape, [300., 50.]).unwrap();
            assert!((end[0] - 100. - GAP).abs() < 0.5 && (end[1] - 50.).abs() < 0.5, "{end:?}");
            assert!(dock(&shape, [50., 40.]).is_none());
        }
    }
}
