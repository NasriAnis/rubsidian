//! More `impl Editor`: finding and replacing text in a note.
use crate::editor::Editor;
use crate::vim::matches;
use gpui::Context;
use std::ops::Range;

/// What the find bar looks for in a note.
#[derive(Default)]
pub(crate) struct Finding {
    query: String,
    pub(crate) places: Vec<Range<usize>>,
    /// The one that is shown.
    pub(crate) now: Option<usize>,
    /// Where looking started.
    from: usize,
}

impl Finding {
    /// Looks again, after the text changed.
    pub(crate) fn update(&mut self, text: &str) {
        let at = self.now.and_then(|now| self.places.get(now)).map_or(self.from, |place| place.start);
        self.places = matches(text, &self.query, false);
        self.go(at);
    }

    /// To the first place from `at` on, or from the start.
    fn go(&mut self, at: usize) {
        let next = self.places.iter().position(|place| place.start >= at);
        self.now = next.or((!self.places.is_empty()).then_some(0));
    }
}

impl Editor {
    /// Starts looking for something, from where the reader is.
    pub fn find_open(&mut self, cx: &mut Context<Self>) {
        let from = if self.reading { self.top() } else { self.selected.start };
        self.finding = Some(Finding { from, ..Default::default() });
        cx.notify();
    }

    pub fn find(&mut self, query: &str, cx: &mut Context<Self>) {
        let Some(finding) = &mut self.finding else { return };
        finding.query = query.to_string();
        finding.now = None;
        finding.update(&self.text);
        self.find_show(cx);
    }

    /// The same, without going there: for a note that the find bar moves on to.
    pub fn find_in_background(&mut self, query: &str, cx: &mut Context<Self>) {
        let reveal = self.reveal;
        self.find_open(cx);
        self.find(query, cx);
        self.reveal = reveal;
    }

    fn find_show(&mut self, cx: &mut Context<Self>) {
        if let Some(place) = self.find_place() {
            self.reveal = Some(place.start);
        }
        cx.notify();
    }

    pub(crate) fn find_place(&self) -> Option<Range<usize>> {
        let finding = self.finding.as_ref()?;
        finding.places.get(finding.now?).cloned()
    }

    /// Which place is shown, counted from one, and how many there are.
    pub fn found(&self) -> (usize, usize) {
        self.finding.as_ref().map_or((0, 0), |f| (f.now.map_or(0, |now| now + 1), f.places.len()))
    }

    pub fn find_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(finding) = &mut self.finding {
            let count = finding.places.len().max(1);
            finding.now = finding.now.map(|now| if forward { now + 1 } else { now + count - 1 } % count);
        }
        self.find_show(cx);
    }

    /// Stops looking. With `select`, the place that was shown is selected.
    pub fn find_close(&mut self, select: bool, cx: &mut Context<Self>) {
        let place = self.find_place();
        if self.finding.take().is_some()
            && let Some(place) = place
            && select
            && !self.reading
        {
            if self.vim_typing() && self.can_replace(&place) {
                self.selected = place;
                self.reversed = false;
            } else {
                self.vim_visit(place.start, cx);
            }
        }
        cx.notify();
    }

    /// Whether a place can be replaced: in tables, only what is within a cell.
    fn can_replace(&self, place: &Range<usize>) -> bool {
        let (from, to) = (self.cell_at(place.start), self.cell_at(place.end));
        match (from, to) {
            (Some(from), Some(to)) => {
                from.column == to.column && from.text.start <= place.start && place.end <= from.text.end
            }
            // The row under the header is not text.
            _ => self.table_at(self.line_of(place.start)).is_none(),
        }
    }

    /// Replaces the place that is shown and goes to the next. Says whether it could.
    pub fn replace_found(&mut self, new: &str, cx: &mut Context<Self>) -> bool {
        let Some(place) = self.find_place().filter(|place| !self.reading && self.can_replace(place)) else {
            self.find_step(true, cx);
            return false;
        };
        let end = self.input(place, new, false, cx).end;
        self.suggest = None;
        if let Some(finding) = &mut self.finding {
            finding.go(end);
        }
        self.find_show(cx);
        true
    }

    /// Replaces every place, as one step to undo. Returns how many.
    pub fn replace_all_found(&mut self, new: &str, cx: &mut Context<Self>) -> usize {
        let Some(finding) = self.finding.as_ref().filter(|_| !self.reading) else { return 0 };
        let places: Vec<_> = finding.places.iter().filter(|place| self.can_replace(place)).cloned().collect();
        let (Some(first), Some(last)) = (places.first().cloned(), places.last().cloned()) else { return 0 };
        if places.iter().any(|place| self.cell_at(place.start).is_some()) {
            // Tables have to stay whole, so one after the other.
            let group = self.history.borrow_mut().group();
            let before = self.vim.group.replace(group);
            for place in places.iter().rev() {
                self.input(place.clone(), new, false, cx);
            }
            self.vim.group = before;
        } else {
            let mut text = String::new();
            let mut at = first.start;
            for place in &places {
                text.push_str(&self.text[at..place.start]);
                text.push_str(new);
                at = place.end;
            }
            self.replace(first.start..last.end, &text, false, cx);
        }
        self.suggest = None;
        let at = self.snap(first.start);
        self.selected = at..at;
        self.find_show(cx);
        places.len()
    }
}
