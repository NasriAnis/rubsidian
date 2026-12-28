//! LaTeX formulas: RaTeX lays them out, gpui paints the result as a tinted SVG.
use gpui::*;
use ratex_layout::{LayoutOptions, layout, to_display_list};
use ratex_svg::{SvgOptions, render_to_svg};
use ratex_types::{DisplayList, MathStyle};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

/// Math is drawn slightly larger than the text font so their letters match in height.
const SCALE: f64 = 1.13;
/// Room around the SVG for strokes that overhang their box, in SVG units.
const PADDING: f64 = 4.;
const UNITS: f64 = 40.;

#[derive(Debug)]
pub struct Formula {
    list: DisplayList,
    name: SharedString,
    svg: OnceCell<String>,
}

thread_local! {
    static CACHE: RefCell<HashMap<(String, bool), Option<Rc<Formula>>>> = RefCell::default();
}

impl Formula {
    /// `None` when `tex` is not valid (yet). `display` picks the roomier block style.
    pub fn new(tex: &str, display: bool) -> Option<Rc<Formula>> {
        CACHE.with_borrow_mut(|cache| {
            if cache.len() > 20_000 {
                cache.clear();
            }
            let count = cache.len();
            let key = (tex.trim().to_string(), display);
            if let Some(known) = cache.get(&key) {
                return known.clone();
            }
            // Half-typed input reaches this on every keystroke; a bug in the
            // typesetter must not take the editor down with it.
            let list = catch_unwind(AssertUnwindSafe(|| {
                let nodes = ratex_parser::parse(&key.0).ok()?;
                let style = if display { MathStyle::Display } else { MathStyle::Text };
                Some(to_display_list(&layout(&nodes, &LayoutOptions { style, ..Default::default() })))
            }));
            let list = list.ok().flatten().filter(|l| [l.width, l.height, l.depth].iter().all(|v| v.is_finite()));
            let name = format!("math/{count}/{display}/{}", key.0).into();
            let formula = list.map(|list| Rc::new(Formula { list, name, svg: OnceCell::new() }));
            cache.insert(key, formula.clone());
            formula
        })
    }

    pub fn width(&self, font_size: Pixels) -> Pixels {
        font_size * (self.list.width * SCALE) as f32
    }

    /// Extent above the baseline.
    pub fn ascent(&self, font_size: Pixels) -> Pixels {
        font_size * (self.list.height * SCALE) as f32
    }

    /// Extent below the baseline.
    pub fn descent(&self, font_size: Pixels) -> Pixels {
        font_size * (self.list.depth * SCALE) as f32
    }

    /// Text that takes up as much room as the formula. Text layout then wraps and
    /// positions formulas like words; the letters themselves are never visible.
    pub fn placeholder(&self, mono: bool) -> String {
        let width = (self.list.width * SCALE).max(0.1);
        if mono {
            return "m".repeat((width / 0.6).ceil() as usize);
        }
        // Advances of the bundled font, in em.
        const M: f64 = 0.876;
        const REST: [(char, f64); 3] = [('n', 0.5908), ('r', 0.3765), ('l', 0.2422)];
        let whole = ((width - 2.) / M).max(0.) as usize;
        let left = width - whole as f64 * M;
        let mut best = (f64::MAX, [0; 4]);
        for i in 0..256usize {
            let n = [i & 3, i >> 2 & 3, i >> 4 & 3, i >> 6 & 3];
            let sum = n[0] as f64 * M + (0..3).map(|k| n[k + 1] as f64 * REST[k].1).sum::<f64>();
            let off = (sum - left).abs();
            if sum > 0. && off < best.0 {
                best = (off, n);
            }
        }
        let mut text = "m".repeat(whole + best.1[0]);
        for (k, (letter, _)) in REST.iter().enumerate() {
            text.extend(std::iter::repeat_n(*letter, best.1[k + 1]));
        }
        text
    }

    /// Paints with the left end of the baseline at `origin`.
    pub fn paint(&self, origin: Point<Pixels>, font_size: Pixels, color: Hsla, window: &mut Window, cx: &App) {
        if self.list.items.is_empty() {
            return;
        }
        let svg = self.svg.get_or_init(|| {
            let options = SvgOptions { font_size: UNITS, padding: PADDING, embed_glyphs: true, ..Default::default() };
            render_to_svg(&self.list, &options)
        });
        let pad = font_size * (PADDING / UNITS * SCALE) as f32;
        let bounds = Bounds::new(
            origin - point(pad, self.ascent(font_size) + pad),
            size(
                self.width(font_size) + pad * 2.,
                self.ascent(font_size) + self.descent(font_size) + pad * 2.,
            ),
        );
        let unit = TransformationMatrix::unit();
        window.paint_svg(bounds, self.name.clone(), Some(svg.as_bytes()), unit, color, cx).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test; // gpui exports a `test` macro of its own

    #[test]
    fn survives_half_typed_input() {
        let tex = r"\displaystyle\int_{-a}^{a}\frac{f(x)}{\sqrt{2}}\,dx=\begin{cases}1&x\ge0\\0&\text{é}\end{cases}\left(\binom{n}{k}\right)";
        for (end, _) in tex.char_indices() {
            Formula::new(&tex[..end], end % 2 == 0);
        }
        assert!(Formula::new(tex, true).is_some());
        assert!(Formula::new(r"\frac{", false).is_none());
    }

    #[test]
    fn placeholders_match_the_width() {
        for tex in ["x", r"\frac{2\pi}{k}", r"a_n=\frac{1}{\pi}\int_{-\pi}^{\pi}f(x)\cos(nx)\,dx"] {
            let formula = Formula::new(tex, false).unwrap();
            let advance = |c| match c { 'm' => 0.876, 'n' => 0.5908, 'r' => 0.3765, _ => 0.2422 };
            let width: f64 = formula.placeholder(false).chars().map(advance).sum();
            assert!((width - formula.list.width * SCALE).abs() < 0.08, "{tex}");
        }
    }
}
