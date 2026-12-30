//! PDF files. PDFium does the reading and drawing on a thread of its own, because it can only
//! do one thing at a time and a page may take a while; `PdfView` is the scrolling column of
//! pages. Only the strips of pages near the screen are drawn and kept.
use crate::settings::PdfPlace;
use crate::theme::Theme;
use crate::ui::{Grab, bind, scrollbar};
use futures_channel::oneshot;
use gpui::{prelude::*, *};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, OnceLock, mpsc};

// ---- the thread that PDFium runs on ---------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Failure {
    /// The PDFium library is not next to the program.
    NoLibrary,
    Password,
    Unreadable,
}

/// A character of a page and its place, as fractions of the page's width and height.
#[derive(Clone, Copy)]
struct Glyph {
    c: char,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

/// A character's page and index in it.
type Spot = (usize, usize);

enum Job {
    /// Answers with the size of every page in points.
    Open { id: u64, path: PathBuf, reply: oneshot::Sender<Result<Vec<(f32, f32)>, Failure>> },
    /// Draws a strip of a page that is `size` pixels large as a whole.
    Strip { id: u64, page: usize, size: (i32, i32), rows: Range<i32>, reply: oneshot::Sender<Option<Vec<u8>>> },
    Glyphs { id: u64, page: usize, reply: oneshot::Sender<Vec<Glyph>> },
    Text { id: u64, range: Range<Spot>, reply: oneshot::Sender<String> },
    Close { id: u64 },
}

fn library_name() -> &'static str {
    match () {
        _ if cfg!(windows) => "pdfium.dll",
        _ if cfg!(target_os = "macos") => "libpdfium.dylib",
        _ => "libpdfium.so",
    }
}

/// Where the library may be, all relative to the program: never the folder it was started in.
fn library() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    let folder = program.parent()?;
    let mut places = vec![
        folder.to_path_buf(),
        folder.join("../lib/rubsidian"),
        folder.join("../Frameworks"),
        folder.join("../../vendor/pdfium"),
    ];
    if cfg!(debug_assertions) {
        places.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/pdfium"));
    }
    places.into_iter().map(|place| place.join(library_name())).find(|file| file.is_file())
}

fn send(job: Job) {
    static THREAD: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
    let thread = THREAD.get_or_init(|| {
        let (sender, jobs) = mpsc::channel();
        std::thread::Builder::new().name("pdf".into()).spawn(move || work(jobs)).expect("a thread can start");
        sender
    });
    thread.send(job).ok();
}

fn work(jobs: mpsc::Receiver<Job>) {
    use pdfium_render::prelude::*;

    struct Open {
        /// The page used last. Before `document`, which has to outlive it.
        page: Option<(usize, PdfPage<'static>)>,
        document: PdfDocument<'static>,
    }

    impl Open {
        fn page(&mut self, index: usize) -> Option<&PdfPage<'static>> {
            if self.page.as_ref().is_none_or(|(at, _)| *at != index) {
                self.page = None;
                self.page = Some((index, self.document.pages().get(index as i32).ok()?));
            }
            self.page.as_ref().map(|(_, page)| page)
        }

        fn strip(&mut self, page: usize, size: (i32, i32), rows: Range<i32>) -> Option<Vec<u8>> {
            let mut bitmap = PdfBitmap::empty(size.0, rows.len() as i32, PdfBitmapFormat::BGRA).ok()?;
            let config = PdfRenderConfig::new()
                .set_fixed_size(size.0, size.1)
                .set_origin(0, -rows.start)
                .set_reverse_byte_order(false) // Blue first, as gpui wants it.
                .set_clear_color(PdfColor::WHITE);
            self.page(page)?.render_into_bitmap_with_config(&mut bitmap, &config).ok()?;
            Some(bitmap.as_raw_bytes())
        }

        fn glyphs(&mut self, index: usize) -> Vec<Glyph> {
            // Pages can be turned; asking for places in a large picture takes that into account.
            const SIDE: i32 = 100_000;
            let config = PdfRenderConfig::new().set_fixed_size(SIDE, SIDE);
            let Some(page) = self.page(index) else { return vec![] };
            let Ok(text) = page.text() else { return vec![] };
            let place = |x, y| {
                let (x, y) = page.points_to_pixels(x, y, &config).ok()?;
                Some((x as f32 / SIDE as f32, y as f32 / SIDE as f32))
            };
            text.chars()
                .iter()
                .filter_map(|char| {
                    let c = char.unicode_char()?;
                    let corners = char.loose_bounds().ok().filter(|_| !c.is_control()).and_then(|bounds| {
                        Some((place(bounds.left(), bounds.top())?, place(bounds.right(), bounds.bottom())?))
                    });
                    let ((x1, y1), (x2, y2)) = corners.unwrap_or_default();
                    Some(Glyph { c, left: x1.min(x2), top: y1.min(y2), right: x1.max(x2), bottom: y1.max(y2) })
                })
                .collect()
        }

        fn text(&mut self, range: Range<Spot>) -> String {
            let mut out = String::new();
            for page in range.start.0..=range.end.0.min(self.document.pages().len().max(1) as usize - 1) {
                let glyphs = self.glyphs(page);
                let to = if page == range.end.0 { range.end.1.min(glyphs.len()) } else { glyphs.len() };
                let from = if page == range.start.0 { range.start.1.min(to) } else { 0 };
                if page > range.start.0 {
                    out.push('\n');
                }
                out.extend(glyphs[from..to].iter().map(|glyph| glyph.c));
            }
            tidy(&out)
        }
    }

    let load = || {
        let bindings = Pdfium::bind_to_library(library()?);
        let bindings = bindings.inspect_err(|error| eprintln!("rubsidian: could not load PDFium: {error:?}")).ok()?;
        // It is needed for as long as the program runs.
        Some(&*Box::leak(Box::new(Pdfium::new(bindings))))
    };
    let mut pdfium: Option<&'static Pdfium> = None;
    let mut files: HashMap<u64, Open> = HashMap::new();
    for job in jobs {
        match job {
            Job::Open { id, path, reply } => {
                pdfium = pdfium.or_else(load);
                let opened = match pdfium {
                    None => Err(Failure::NoLibrary),
                    // From memory, so that nothing happens to it when the file changes.
                    Some(pdfium) => std::fs::read(path).map_err(|_| Failure::Unreadable).and_then(|bytes| {
                        pdfium.load_pdf_from_byte_vec(bytes, None).map_err(|error| match error {
                            PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => Failure::Password,
                            _ => Failure::Unreadable,
                        })
                    }),
                };
                let sizes = opened.and_then(|document| {
                    let sizes = document.pages().page_sizes().map_err(|_| Failure::Unreadable)?;
                    let sizes: Vec<_> = sizes.iter().map(|size| (size.width().value, size.height().value)).collect();
                    let usable = |(w, h): &(f32, f32)| w.is_finite() && h.is_finite() && *w > 0. && *h > 0.;
                    if sizes.is_empty() || !sizes.iter().all(usable) {
                        return Err(Failure::Unreadable);
                    }
                    files.insert(id, Open { page: None, document });
                    Ok(sizes)
                });
                reply.send(sizes).ok();
            }
            // When a reply is no longer wanted, there is no need to work it out.
            Job::Strip { id, page, size, rows, reply } if !reply.is_canceled() => {
                reply.send(files.get_mut(&id).and_then(|file| file.strip(page, size, rows))).ok();
            }
            Job::Glyphs { id, page, reply } if !reply.is_canceled() => {
                reply.send(files.get_mut(&id).map(|file| file.glyphs(page)).unwrap_or_default()).ok();
            }
            Job::Text { id, range, reply } => {
                reply.send(files.get_mut(&id).map(|file| file.text(range)).unwrap_or_default()).ok();
            }
            Job::Close { id } => {
                files.remove(&id);
            }
            _ => {}
        }
    }
}

/// Text as it should be pasted: plain line ends, and words whole that were split over two lines.
fn tidy(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    // PDFium marks the hyphens that only divide words with this character.
    text.replace("\u{2}\n", "").replace('\u{2}', "").replace('\0', "")
}

// ---- the view -------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    ZoomIn,
    ZoomOut,
    /// Back to the width of the window.
    Fit,
    Copy,
    SelectAll,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Top,
    Bottom,
}

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = pdf, no_json)]
pub struct Act(pub Op);

pub fn bind_keys(cx: &mut App) {
    let keys = [
        ("secondary-=", Op::ZoomIn),
        ("secondary-+", Op::ZoomIn),
        ("secondary--", Op::ZoomOut),
        ("secondary-0", Op::Fit),
        ("secondary-c", Op::Copy),
        ("secondary-a", Op::SelectAll),
        ("up", Op::Up),
        ("down", Op::Down),
        ("pageup", Op::PageUp),
        ("pagedown", Op::PageDown),
        ("shift-space", Op::PageUp),
        ("space", Op::PageDown),
        ("home", Op::Top),
        ("end", Op::Bottom),
    ];
    let keys: Vec<_> = keys.map(|(key, op)| bind(key, Act(op), "Pdf", cx)).into();
    cx.bind_keys(keys);
}

/// Space around the pages.
const MARGIN: f32 = 24.;
const GAP: f32 = 14.;
/// How wide pages get on their own; further only by zooming.
const WIDEST: f32 = 900.;
const ZOOM: std::ops::RangeInclusive<f32> = 0.25..=5.;
/// Height of a strip, and the most a page may measure, in pixels.
const STRIP: i32 = 1024;
const MOST_PIXELS: f32 = 12_000.;

/// A strip of a page, for a page that is this many pixels wide.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Piece {
    page: usize,
    strip: i32,
    width: i32,
}

enum State {
    /// Not on screen so far, so not worth reading yet.
    Waiting,
    Reading,
    Ready,
    Failed(Failure),
}

pub struct PdfView {
    pub focus: FocusHandle,
    id: u64,
    path: PathBuf,
    state: State,
    /// Page sizes in points.
    sizes: Vec<(f32, f32)>,
    /// Pages on screen, from the top left of the whole column. Empty until the width is known.
    places: Vec<Bounds<Pixels>>,
    zoom: f32,
    view: Size<Pixels>,
    scroll: ScrollHandle,
    grab: Grab,
    /// Where the column of pages is in the window.
    origin: Point<Pixels>,
    pieces: HashMap<Piece, Arc<RenderImage>>,
    /// Strips that could not be drawn; not to be tried over and over.
    failed: HashSet<Piece>,
    glyphs: HashMap<usize, Rc<Vec<Glyph>>>,
    /// Where to go once pages have places.
    pending: Option<PdfPlace>,
    selected: Option<(Spot, Spot)>,
    dragging: bool,
    busy: Option<Task<()>>,
    _release: Subscription,
}

impl PdfView {
    pub fn new(path: PathBuf, cx: &mut Context<Self>) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        PdfView {
            focus: cx.focus_handle(),
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            path,
            state: State::Waiting,
            sizes: vec![],
            places: vec![],
            zoom: 1.,
            view: Size::default(),
            scroll: ScrollHandle::new(),
            grab: Default::default(),
            origin: Point::default(),
            pieces: HashMap::new(),
            failed: HashSet::new(),
            glyphs: HashMap::new(),
            pending: None,
            selected: None,
            dragging: false,
            busy: None,
            _release: cx.on_release(|this, cx| {
                this.busy = None;
                this.drop_pieces(|_| false, cx);
                send(Job::Close { id: this.id });
            }),
        }
    }

    pub fn page_count(&self) -> usize {
        self.sizes.len()
    }

    /// The page at the upper part of the screen, from 0. At the end, that is the last one.
    pub fn current_page(&self) -> usize {
        let (down, most) = (-self.scroll.offset().y, self.extent().height - self.view.height);
        if most > px(1.) && down >= most - px(1.) {
            return self.places.len().saturating_sub(1);
        }
        self.page_at(self.view.height / 3. + down)
    }

    /// 1 when pages are as large as on paper.
    pub fn scale(&self) -> Option<f32> {
        Some(f32::from(self.places.first()?.size.width) / (self.sizes[0].0 * 96. / 72.))
    }

    /// Whether everything on screen has been drawn.
    pub fn settled(&self) -> bool {
        !matches!(self.state, State::Waiting | State::Reading) && self.busy.is_none()
    }

    pub fn failure(&self) -> Option<Failure> {
        if let State::Failed(failure) = self.state { Some(failure) } else { None }
    }

    /// Gives memory back while something else is on screen.
    pub fn rest(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.state, State::Reading) {
            self.busy = None;
        }
        self.dragging = false;
        self.drop_pieces(|_| false, cx);
    }

    fn drop_pieces(&mut self, keep: impl Fn(&Piece) -> bool, cx: &mut App) {
        self.pieces.retain(|piece, image| {
            let kept = keep(piece);
            if !kept {
                cx.drop_image(image.clone(), None);
            }
            kept
        });
    }

    // ---- layout -----------------------------------------------------------

    fn arrange(&mut self) {
        self.places.clear();
        if self.sizes.is_empty() || self.view.width <= px(0.) {
            return;
        }
        let widest = self.sizes.iter().fold(0f32, |most, size| most.max(size.0));
        let room = (f32::from(self.view.width) - 2. * MARGIN).clamp(100., WIDEST);
        let scale = room * self.zoom / widest;
        let across = (widest * scale + 2. * MARGIN).max(f32::from(self.view.width));
        let mut top = GAP;
        for (w, h) in &self.sizes {
            let (w, h) = (w * scale, h * scale);
            self.places.push(Bounds::new(point(px((across - w) / 2.), px(top)), size(px(w), px(h))));
            top += h + GAP;
        }
    }

    fn extent(&self) -> Size<Pixels> {
        let right = self.places.iter().map(|place| place.right()).fold(px(0.), Pixels::max);
        let bottom = self.places.last().map_or(px(0.), |place| place.bottom());
        // Leaves the corner with the page number clear of the last line.
        size(right + px(MARGIN), bottom + px(GAP + 26.))
    }

    fn page_at(&self, y: Pixels) -> usize {
        self.places.partition_point(|place| place.bottom() < y).min(self.places.len().saturating_sub(1))
    }

    fn scroll_to(&self, offset: Point<Pixels>) {
        let most = self.extent() - self.view;
        let within = |at: Pixels, most: Pixels| at.max(-most.max(px(0.))).min(px(0.));
        self.scroll.set_offset(point(within(offset.x, most.width), within(offset.y, most.height)));
    }

    pub fn go_to(&mut self, page: usize, cx: &mut Context<Self>) {
        match self.places.get(page.min(self.places.len().saturating_sub(1))) {
            Some(place) => self.scroll_to(point(self.scroll.offset().x, px(GAP) - place.top())),
            None => self.pending = Some(PdfPlace { page, zoom: self.zoom, ..Default::default() }),
        }
        cx.notify();
    }

    /// Where the reader is, for `go_back_to`.
    pub fn place(&self) -> Option<PdfPlace> {
        if self.pending.is_some() || self.places.is_empty() {
            return self.pending.clone();
        }
        let offset = self.scroll.offset();
        let page = self.page_at(-offset.y);
        let shown = self.places[page];
        Some(PdfPlace {
            page,
            down: (-offset.y - shown.top()) / shown.size.height,
            across: -offset.x / self.extent().width,
            zoom: self.zoom,
        })
    }

    /// Returns to a place from before, once the pages are there.
    pub fn go_back_to(&mut self, place: PdfPlace, cx: &mut Context<Self>) {
        cx.notify();
        if place.zoom.is_finite() {
            self.zoom = place.zoom.clamp(*ZOOM.start(), *ZOOM.end());
        }
        self.arrange();
        let Some(shown) = self.places.get(place.page.min(self.places.len().saturating_sub(1))) else {
            self.pending = Some(place);
            return;
        };
        let down = shown.top() + shown.size.height * place.down;
        self.scroll_to(point(-self.extent().width * place.across, -down));
    }

    /// Changes the zoom so that what is at `focus`, a point in the view, stays there.
    fn zoom_to(&mut self, zoom: f32, focus: Point<Pixels>, cx: &mut Context<Self>) {
        let zoom = zoom.clamp(*ZOOM.start(), *ZOOM.end());
        if self.places.is_empty() || zoom == self.zoom {
            return;
        }
        let at = focus - self.scroll.offset();
        let page = self.page_at(at.y);
        let old = self.places[page];
        let (x, y) = ((at.x - old.left()) / old.size.width, (at.y - old.top()) / old.size.height);
        self.zoom = zoom;
        self.arrange();
        let new = self.places[page];
        self.scroll_to(focus - new.origin - point(new.size.width * x, new.size.height * y));
        cx.notify();
    }

    pub fn perform(&mut self, op: Op, cx: &mut Context<Self>) {
        let (middle, offset) = (point(self.view.width / 2., self.view.height / 3.), self.scroll.offset());
        let by = |y: Pixels| point(offset.x, offset.y + y);
        match op {
            Op::ZoomIn => self.zoom_to(self.zoom * 1.25, middle, cx),
            Op::ZoomOut => self.zoom_to(self.zoom / 1.25, middle, cx),
            Op::Fit => self.zoom_to(1., middle, cx),
            Op::Copy => self.copy(cx),
            Op::SelectAll if !self.sizes.is_empty() => {
                self.selected = Some(((0, 0), (self.sizes.len() - 1, usize::MAX)));
            }
            Op::SelectAll => {}
            Op::Up => self.scroll_to(by(px(60.))),
            Op::Down => self.scroll_to(by(px(-60.))),
            Op::Left => self.scroll_to(point(offset.x + px(60.), offset.y)),
            Op::Right => self.scroll_to(point(offset.x - px(60.), offset.y)),
            Op::PageUp => self.scroll_to(by(self.view.height * 0.9)),
            Op::PageDown => self.scroll_to(by(self.view.height * -0.9)),
            Op::Top => self.scroll_to(point(offset.x, px(0.))),
            Op::Bottom => self.scroll_to(point(offset.x, -self.extent().height)),
        }
        cx.notify();
    }

    // ---- text -------------------------------------------------------------

    /// The nearest place between two characters to a point in the window, and whether it is on text.
    fn spot_at(&self, position: Point<Pixels>) -> Option<(Spot, bool)> {
        let at = position - self.origin;
        let page = self.page_at(at.y);
        let (place, glyphs) = (self.places.get(page)?, self.glyphs.get(&page)?);
        let (x, y) = ((at.x - place.left()) / place.size.width, (at.y - place.top()) / place.size.height);
        let away = |at: f32, from: f32, to: f32| (from - at).max(at - to).max(0.);
        let shape = place.size.height / place.size.width;
        // Being on the right line counts for more than being close.
        let (index, glyph, far) = glyphs
            .iter()
            .enumerate()
            .filter(|(_, glyph)| glyph.right > glyph.left)
            .map(|(i, glyph)| {
                (i, glyph, away(x, glyph.left, glyph.right) + 10. * shape * away(y, glyph.top, glyph.bottom))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))?;
        let after = x > (glyph.left + glyph.right) / 2.;
        Some(((page, index + after as usize), far < 0.01))
    }

    fn selection(&self) -> Option<Range<Spot>> {
        let (from, to) = self.selected?;
        (from != to).then(|| from.min(to)..from.max(to))
    }

    pub fn has_selection(&self) -> bool {
        self.selection().is_some()
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(range) = self.selection() else { return };
        let (reply, text) = oneshot::channel();
        send(Job::Text { id: self.id, range, reply });
        cx.spawn(async move |_, cx| {
            if let Ok(text) = text.await
                && !text.is_empty()
            {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
            }
        })
        .detach();
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        cx.stop_propagation();
        cx.notify();
        let Some((spot, _)) = self.spot_at(event.position) else {
            self.selected = None;
            return;
        };
        let (page, index) = spot;
        let glyphs = self.glyphs[&page].clone();
        // The characters around the click that go together.
        let around = |together: &dyn Fn(char) -> bool| {
            let from = glyphs[..index].iter().rposition(|glyph| !together(glyph.c)).map_or(0, |i| i + 1);
            let to = glyphs[index..].iter().position(|glyph| !together(glyph.c)).map_or(glyphs.len(), |i| index + i);
            Some(((page, from), (page, to)))
        };
        self.dragging = event.click_count == 1;
        self.selected = match (event.click_count, self.selected) {
            (1, Some((from, _))) if event.modifiers.shift => Some((from, spot)),
            (1, _) => Some((spot, spot)),
            (2, _) => around(&|c| c.is_alphanumeric() || c == '_' || c == '\''),
            _ => around(&|c| c != '\n' && c != '\r'),
        };
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.dragging {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.dragging = false;
            return;
        }
        // Dragging past the edge moves on through the pages.
        let y = event.position.y - self.scroll.bounds().top();
        let beyond = y.min(px(0.)) + (y - self.view.height).max(px(0.));
        if beyond != px(0.) {
            let offset = self.scroll.offset();
            self.scroll_to(point(offset.x, offset.y - beyond.min(px(80.)).max(px(-80.)) / 2.));
        }
        if let (Some((spot, _)), Some((_, to))) = (self.spot_at(event.position), &mut self.selected) {
            *to = spot;
        }
        cx.notify();
    }

    /// Boxes behind the selected characters of a page, a box for each line.
    fn marks(&self, page: usize) -> Vec<Bounds<Pixels>> {
        let (Some(range), Some(glyphs)) = (self.selection(), self.glyphs.get(&page)) else { return vec![] };
        if page < range.start.0 || page > range.end.0 {
            return vec![];
        }
        let to = if page == range.end.0 { range.end.1.min(glyphs.len()) } else { glyphs.len() };
        let from = if page == range.start.0 { range.start.1.min(to) } else { 0 };
        let mut lines: Vec<Glyph> = Vec::new();
        for glyph in glyphs[from..to].iter().filter(|glyph| glyph.right > glyph.left) {
            match lines.last_mut() {
                Some(line)
                    if glyph.top < (line.top + line.bottom) / 2.
                        && glyph.bottom > (line.top + line.bottom) / 2.
                        && glyph.left > line.left - 0.01
                        && glyph.left < line.right + 0.05 =>
                {
                    line.right = line.right.max(glyph.right);
                    line.top = line.top.min(glyph.top);
                    line.bottom = line.bottom.max(glyph.bottom);
                }
                _ => lines.push(*glyph),
            }
        }
        let place = self.places[page];
        let at = |x: f32, y: f32| place.origin + point(place.size.width * x, place.size.height * y);
        lines.iter().map(|line| Bounds::from_corners(at(line.left, line.top), at(line.right, line.bottom))).collect()
    }

    // ---- drawing ----------------------------------------------------------

    /// Size of a page in pixels. Beyond a point it is stretched instead.
    fn pixels(&self, page: usize, factor: f32) -> (i32, i32) {
        let size = self.places[page].size;
        let factor = factor.min(MOST_PIXELS / f32::from(size.width.max(size.height)));
        let side = |side: Pixels| ((f32::from(side) * factor).round() as i32).max(1);
        (side(size.width), side(size.height))
    }

    /// Strips to have at hand: what is on screen first, then what is around it.
    fn wanted(&self, factor: f32) -> (Vec<Piece>, usize) {
        let top = -self.scroll.offset().y;
        let between = |from: Pixels, to: Pixels| {
            let mut found = Vec::new();
            for page in self.page_at(from)..self.places.len() {
                let place = self.places[page];
                if place.top() > to {
                    break;
                }
                let (width, height) = self.pixels(page, factor);
                let row = |y: Pixels| (((y - place.top()) / place.size.height).clamp(0., 1.) * height as f32) as i32;
                let last = (height - 1) / STRIP;
                found.extend((row(from) / STRIP..=(row(to) / STRIP).min(last)).map(|strip| Piece { page, strip, width }));
            }
            found
        };
        let mut pieces = between(top, top + self.view.height);
        let seen = pieces.len();
        let more = between((top - self.view.height / 2.).max(px(0.)), top + self.view.height * 1.75);
        for piece in more {
            if !pieces.contains(&piece) {
                pieces.push(piece);
            }
        }
        (pieces, seen)
    }

    /// Asks for the next thing that is missing. One at a time, so that scrolling past pages
    /// quickly does not leave a queue of them to draw.
    fn fetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        if let State::Waiting = self.state {
            self.state = State::Reading;
            let (reply, sizes) = oneshot::channel();
            send(Job::Open { id: self.id, path: self.path.clone(), reply });
            self.busy = Some(cx.spawn(async move |this, cx| {
                let sizes = sizes.await.unwrap_or(Err(Failure::Unreadable));
                this.update(cx, |this, cx| {
                    this.busy = None;
                    match sizes {
                        Ok(sizes) => {
                            this.sizes = sizes;
                            this.state = State::Ready;
                            this.arrange();
                            if let Some(place) = this.pending.take() {
                                this.go_back_to(place, cx);
                            }
                        }
                        Err(failure) => this.state = State::Failed(failure),
                    }
                    cx.notify();
                })
                .ok();
            }));
            return;
        }
        if self.places.is_empty() {
            return;
        }
        let factor = window.scale_factor();
        let (wanted, seen) = self.wanted(factor);
        let missing = |piece: &&Piece| !self.pieces.contains_key(piece) && !self.failed.contains(piece);
        // Until the pages on screen are there, stretched ones from before the zoom stand in.
        if !wanted[..seen].iter().any(|piece| missing(&piece)) {
            let keep: HashSet<Piece> = wanted.iter().copied().collect();
            self.drop_pieces(|piece| keep.contains(piece), cx);
        }
        let missing = |piece: &&Piece| !self.pieces.contains_key(piece) && !self.failed.contains(piece);
        let next = wanted[..seen].iter().find(missing).copied();
        let unread = wanted[..seen].iter().map(|piece| piece.page).find(|page| !self.glyphs.contains_key(page));
        if let (None, Some(page)) = (next, unread) {
            let (reply, glyphs) = oneshot::channel();
            send(Job::Glyphs { id: self.id, page, reply });
            self.busy = Some(cx.spawn(async move |this, cx| {
                let glyphs = glyphs.await.unwrap_or_default();
                this.update(cx, |this, cx| {
                    this.busy = None;
                    if this.glyphs.len() > 60 {
                        this.glyphs.clear();
                    }
                    this.glyphs.insert(page, Rc::new(glyphs));
                    cx.notify();
                })
                .ok();
            }));
            return;
        }
        let Some(piece) = next.or_else(|| wanted[seen..].iter().find(missing).copied()) else { return };
        let size = self.pixels(piece.page, factor);
        let rows = piece.strip * STRIP..((piece.strip + 1) * STRIP).min(size.1);
        let height = rows.len() as u32;
        let (reply, bytes) = oneshot::channel();
        send(Job::Strip { id: self.id, page: piece.page, size, rows, reply });
        self.busy = Some(cx.spawn(async move |this, cx| {
            let bytes = bytes.await.ok().flatten();
            this.update(cx, |this, cx| {
                this.busy = None;
                match bytes.and_then(|bytes| image::RgbaImage::from_raw(size.0 as u32, height, bytes)) {
                    Some(picture) => {
                        let image = Arc::new(RenderImage::new(vec![image::Frame::new(picture)]));
                        if let Some(old) = this.pieces.insert(piece, image) {
                            cx.drop_image(old, None);
                        }
                    }
                    None => {
                        this.failed.insert(piece);
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn prepaint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.origin = bounds.origin;
        let view = self.scroll.bounds().size;
        if view != self.view && view.width > px(0.) {
            // Stay at the same page when the window or a sidebar changes size.
            let place = self.place();
            self.pending = None;
            self.view = view;
            self.arrange();
            if let Some(place) = place {
                self.go_back_to(place, cx);
            }
            cx.notify();
            // The new sizes show from the next frame on.
            let this = cx.entity();
            window.on_next_frame(move |_, cx| this.update(cx, |_, cx| cx.notify()));
        }
        self.fetch(window, cx);
    }

    fn paint(&self, window: &mut Window, cx: &App) {
        let theme = Theme::get(cx);
        let factor = window.scale_factor();
        let top = -self.scroll.offset().y;
        // Whole pixels keep the text crisp and the strips without seams.
        let whole = |at: Pixels| px((f32::from(at) * factor).round() / factor);
        for page in self.page_at(top)..self.places.len() {
            let place = self.places[page];
            if place.top() > top + self.view.height {
                break;
            }
            let origin = (self.origin + place.origin).map(whole);
            let (width, height) = self.pixels(page, factor);
            let area = Bounds::new(origin, place.size);
            window.paint_quad(fill(area, white()).border_widths(px(1.)).border_color(theme.border));
            let mut pieces: Vec<_> = self.pieces.iter().filter(|(piece, _)| piece.page == page).collect();
            pieces.sort_by_key(|(piece, _)| piece.width == width);
            for (piece, image) in pieces {
                let pixels = image.size(0);
                let (scale, rows) = match piece.width == width {
                    true => (place.size.width / width as f32, height),
                    false => (place.size.width / piece.width as f32, i32::MAX),
                };
                let from = piece.strip * STRIP;
                let tall = pixels.height.0.min(rows - from);
                let at = origin + point(px(0.), scale * from as f32);
                let bounds = Bounds::new(at, size(place.size.width, scale * tall as f32));
                window.paint_image(bounds, bounds, Corners::default(), image.clone(), 0, false).ok();
            }
            for mark in self.marks(page) {
                window.paint_quad(fill(Bounds::new(self.origin + mark.origin, mark.size), theme.selection));
            }
        }
    }
}

impl Render for PdfView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let note = match self.state {
            State::Failed(Failure::NoLibrary) => Some("PDF support is missing: the PDFium library is not next to Rubsidian"),
            State::Failed(Failure::Password) => Some("This PDF is locked with a password"),
            State::Failed(Failure::Unreadable) => Some("This PDF cannot be read"),
            State::Waiting | State::Reading => Some("Opening…"),
            State::Ready => None,
        };
        let extent = self.extent();
        let (before, during) = (cx.entity(), cx.entity());
        let pages = canvas(
            move |bounds, window, cx| {
                before.update(cx, |this, cx| this.prepaint(bounds, window, cx));
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            },
            move |_, hitbox, window, cx| {
                let this = during.read(cx);
                let on_text = this.spot_at(window.mouse_position()).is_some_and(|(_, on)| on);
                let cursor = if on_text || this.dragging { CursorStyle::IBeam } else { CursorStyle::Arrow };
                window.set_cursor_style(cursor, &hitbox);
                this.paint(window, cx);
                let (view, last) = (during.downgrade(), std::cell::Cell::new(on_text));
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        view.update(cx, |this, cx| {
                            this.mouse_move(event, cx);
                            let on = hitbox.is_hovered(window) && this.spot_at(event.position).is_some_and(|(_, on)| on);
                            if last.replace(on) != on {
                                cx.notify();
                            }
                        })
                        .ok();
                    }
                });
                let view = during.downgrade();
                window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                    view.update(cx, |this, _| this.dragging = false).ok();
                });
            },
        );
        div()
            .size_full()
            .relative()
            .bg(theme.panel)
            .key_context("Pdf")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, act: &Act, _, cx| this.perform(act.0, cx)))
            .child(
                div()
                    // Another PDF in the same place is not to take over how far this one is scrolled.
                    .id(("pages", self.id as usize))
                    .size_full()
                    .overflow_scroll()
                    .track_scroll(&self.scroll)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                    .child(
                        div()
                            .min_w_full()
                            .min_h_full()
                            .w(extent.width)
                            .h(extent.height)
                            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                                if event.modifiers.secondary(cx) {
                                    cx.stop_propagation();
                                    let turns = f32::from(event.delta.pixel_delta(px(20.)).y) / 100.;
                                    let focus = event.position - this.scroll.bounds().origin;
                                    this.zoom_to(this.zoom * turns.clamp(-0.5, 0.5).exp(), focus, cx);
                                }
                            }))
                            .child(pages.size_full()),
                    ),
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
            .child(scrollbar(self.scroll.clone(), self.grab.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::tidy;

    #[test]
    fn copied_text_is_tidy() {
        assert_eq!(tidy("one\r\ntwo hy\u{2}\r\nphen a-b\0"), "one\ntwo hyphen a-b");
    }
}
