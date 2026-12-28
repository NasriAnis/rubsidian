//! Editing inside tables. The grid always stays on screen, so the caret only ever
//! rests in cells and edits never touch the pipes between them.
use crate::editor::{Editor, Mode, Move, TableOp};
use crate::markdown::{self, Block};
use gpui::Context;
use std::ops::Range;

/// A table cell and the document range of its text.
pub struct Cell {
    pub line: usize,
    pub column: usize,
    pub text: Range<usize>,
}

/// Text made safe for a cell that already contains `before`.
fn for_cell(text: &str, before: &str) -> String {
    let mut out = String::new();
    let mut escaped = before.ends_with('\\');
    for c in text.replace("\r\n", "\n").chars() {
        match c {
            '\n' | '\r' | '\t' => out.push(' '),
            '|' if !escaped => out.push_str("\\|"),
            c => out.push(c),
        }
        escaped = c == '\\' && !escaped;
    }
    out
}

/// Lays rows out with their pipes aligned. The second row is the rule.
fn format_rows(mut rows: Vec<Vec<String>>, indent: &str) -> String {
    let columns = rows[0].len();
    for (i, row) in rows.iter_mut().enumerate() {
        while row.len() < columns {
            row.push(if i == 1 { "---".into() } else { String::new() });
        }
    }
    let width = |column: usize| {
        let cells = rows.iter().enumerate().filter(|(i, _)| *i != 1).filter_map(|(_, row)| row.get(column));
        cells.map(|cell| cell.chars().count()).max().unwrap_or(0).max(3)
    };
    let widths: Vec<usize> = (0..rows.iter().map(Vec::len).max().unwrap_or(0)).map(width).collect();
    let lines: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let cells = row.iter().zip(&widths).map(|(cell, width)| {
                if i != 1 {
                    return format!(" {cell}{} |", " ".repeat(width - cell.chars().count()));
                }
                let left = if cell.starts_with(':') { ":" } else { "-" };
                let right = if cell.len() > 1 && cell.ends_with(':') { ":" } else { "-" };
                format!(" {left}{}{right} |", "-".repeat(width - 2))
            });
            format!("{indent}|{}", cells.collect::<String>())
        })
        .collect();
    lines.join("\n")
}

impl Editor {
    /// Lines of the table around `line`, and its number of columns.
    fn table_at(&self, line: usize) -> Option<(Range<usize>, usize)> {
        let ctx = self.contexts.get(line).filter(|_| self.mode == Mode::Document)?;
        let Block::Table { columns } = ctx.block else { return None };
        Some((ctx.group.clone(), columns))
    }

    pub(crate) fn on_table_rule(&self, line: usize) -> bool {
        self.table_at(line).is_some_and(|(group, _)| line == group.start + 1)
    }

    fn cell_range(&self, line: usize, column: usize) -> Range<usize> {
        let (start, src) = (self.starts[line], self.line_text(line));
        let cell = markdown::slots(src).get(column).map_or(src.len()..src.len(), |s| markdown::trim_cell(src, s));
        start + cell.start..start + cell.end
    }

    /// The cell `offset` belongs to. Nothing outside tables and on the rule row.
    pub(crate) fn cell_at(&self, offset: usize) -> Option<Cell> {
        let line = self.line_of(offset);
        let (_, columns) = self.table_at(line).filter(|_| !self.on_table_rule(line))?;
        let slots = markdown::slots(self.line_text(line));
        let at = offset - self.starts[line];
        let column = slots.iter().position(|s| at <= s.end).unwrap_or(slots.len()).min(columns - 1);
        let mut text = self.cell_range(line, column);
        // Spaces being typed at the end of a cell belong to it.
        if slots.get(column).is_some_and(|s| s.start <= at && at <= s.end) {
            text.end = text.end.max(offset);
        }
        Some(Cell { line, column, text })
    }

    /// The nearest place to `offset` where the caret may rest.
    pub(crate) fn snap(&self, offset: usize) -> usize {
        let line = self.line_of(offset);
        if self.on_table_rule(line) && line != self.line_of(self.head()) {
            let (group, columns) = self.table_at(line).unwrap();
            return self.cell_range(group.start, columns - 1).end;
        }
        self.cell_at(offset).map_or(offset, |cell| offset.clamp(cell.text.start, cell.text.end))
    }

    /// The table row after or before `line`.
    fn next_row(&self, line: usize, forward: bool) -> Option<usize> {
        let (group, _) = self.table_at(line)?;
        let step = |line: usize| if forward { Some(line + 1) } else { line.checked_sub(1) };
        let mut next = step(line)?;
        if next == group.start + 1 {
            next = step(next)?;
        }
        group.contains(&next).then_some(next)
    }

    fn next_cell(&self, cell: &Cell, forward: bool) -> Option<(usize, usize)> {
        let (_, columns) = self.table_at(cell.line)?;
        match forward {
            true if cell.column + 1 < columns => Some((cell.line, cell.column + 1)),
            true => Some((self.next_row(cell.line, true)?, 0)),
            false if cell.column > 0 => Some((cell.line, cell.column - 1)),
            false => Some((self.next_row(cell.line, false)?, columns - 1)),
        }
    }

    /// Where a sideways move from within `cell` ends up.
    pub(crate) fn cell_target(&self, cell: &Cell, to: Move, plain: usize) -> usize {
        let head = self.head();
        let Range { start, end } = cell.text;
        match to {
            Move::Home => start,
            Move::End => end,
            Move::Left | Move::WordLeft if head > start => plain.max(start),
            Move::Right | Move::WordRight if head < end => plain.min(end),
            Move::Left | Move::WordLeft => match self.next_cell(cell, false) {
                Some((line, column)) => self.cell_range(line, column).end,
                None => self.starts[self.table_at(cell.line).unwrap().0.start].saturating_sub(1),
            },
            _ => match self.next_cell(cell, true) {
                Some((line, column)) => self.cell_range(line, column).start,
                None => self.line_end(self.table_at(cell.line).unwrap().0.end - 1).saturating_add(1).min(self.text.len()),
            },
        }
    }

    /// A table at the very end or start of a note leaves no line to move on to; adds one.
    pub(crate) fn leave_table(&mut self, to: Move, target: usize, cx: &mut Context<Self>) -> bool {
        let Some(cell) = self.cell_at(self.head()) else { return false };
        let last = self.next_row(cell.line, true).is_none();
        let first = self.next_row(cell.line, false).is_none();
        let forward = match to {
            Move::Down => last,
            Move::Right => last && self.next_cell(&cell, true).is_none() && self.head() >= cell.text.end,
            _ => false,
        };
        if forward && target == self.text.len() && self.table_at(cell.line).unwrap().0.end == self.starts.len() {
            self.replace(target..target, "\n", false, cx);
            return true;
        }
        if to == Move::Up && first && target == 0 && cell.line == 0 {
            self.replace(0..0, "\n", false, cx);
            self.set_head(0, false, cx);
            return true;
        }
        false
    }

    /// Puts the caret at the end of a cell, adding cells the source line lacks.
    fn go_cell(&mut self, line: usize, column: usize, cx: &mut Context<Self>) {
        let src = self.line_text(line);
        let have = markdown::slots(src).len();
        if column >= have {
            let closed = src.trim_end().ends_with('|');
            let add = format!("{}{}", if closed { "" } else { " |" }, "  |".repeat(column + 1 - have));
            let end = self.line_end(line);
            self.replace(end..end, &add, false, cx);
        }
        let end = self.cell_range(line, column).end;
        self.goal_x = None;
        self.set_head(end, false, cx);
        self.suggest = None;
    }

    /// Tab and Shift+Tab. Tab in the last cell starts a new row.
    pub(crate) fn tab_cell(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        let Some(cell) = self.cell_at(self.head()) else { return false };
        match self.next_cell(&cell, forward) {
            Some((line, column)) => self.go_cell(line, column, cx),
            None if forward => self.add_row(cell.line, 0, cx),
            None => {}
        }
        true
    }

    /// Enter: down a row, adding one at the end.
    pub(crate) fn enter_cell(&mut self, cx: &mut Context<Self>) -> bool {
        let line = self.line_of(self.head());
        if self.on_table_rule(line) && self.head() == self.line_end(line) {
            self.add_row(line, 0, cx);
            return true;
        }
        let Some(cell) = self.cell_at(self.head()) else { return false };
        match self.next_row(cell.line, true) {
            Some(line) => self.go_cell(line, cell.column, cx),
            None => self.add_row(cell.line, cell.column, cx),
        }
        true
    }

    /// An empty row whose pipes line up with those of the rule.
    fn blank_row(&self, line: usize) -> String {
        let (group, columns) = self.table_at(line).unwrap();
        let slots = markdown::slots(self.line_text(group.start + 1));
        let widths = (0..columns).map(|i| slots.get(i).map_or(2, |s| s.len().max(2)));
        widths.fold("|".to_string(), |row, width| row + &" ".repeat(width) + "|")
    }

    fn add_row(&mut self, after: usize, column: usize, cx: &mut Context<Self>) {
        let (group, _) = self.table_at(after).unwrap();
        let after = after.max(group.start + 1);
        let row = format!("\n{}", self.blank_row(after));
        let end = self.line_end(after);
        self.replace(end..end, &row, false, cx);
        self.go_cell(after + 1, column, cx);
    }

    pub(crate) fn table_op(&mut self, op: TableOp, cx: &mut Context<Self>) {
        let Some(cell) = self.cell_at(self.head()) else { return };
        let (group, columns) = self.table_at(cell.line).unwrap();
        let header = cell.line == group.start;
        match op {
            TableOp::RowBelow => self.add_row(cell.line, cell.column, cx),
            TableOp::RowAbove if header => self.add_row(cell.line, cell.column, cx),
            TableOp::RowAbove => {
                let row = format!("{}\n", self.blank_row(cell.line));
                let start = self.starts[cell.line];
                self.replace(start..start, &row, false, cx);
                self.go_cell(cell.line, cell.column, cx);
            }
            TableOp::DeleteRow if header => {}
            TableOp::DeleteRow => {
                let next = self.next_row(cell.line, true).map(|_| cell.line);
                let next = next.or(self.next_row(cell.line, false)).unwrap_or(group.start);
                self.replace(self.starts[cell.line] - 1..self.line_end(cell.line), "", false, cx);
                self.go_cell(next, cell.column, cx);
            }
            TableOp::DeleteColumn if columns > 1 => {
                self.edit_columns(group, |row, _| {
                    if cell.column < row.len() {
                        row.remove(cell.column);
                    }
                }, cx);
                self.go_cell(cell.line, cell.column.min(columns - 2), cx);
            }
            TableOp::DeleteColumn | TableOp::Delete => {
                let range = self.starts[group.start]..self.line_end(group.end - 1);
                self.replace(range, "", false, cx);
            }
            TableOp::ColumnLeft | TableOp::ColumnRight => {
                let at = cell.column + (op == TableOp::ColumnRight) as usize;
                self.edit_columns(group, |row, rule| {
                    if at <= row.len() {
                        row.insert(at, if rule { "---".into() } else { String::new() });
                    }
                }, cx);
                self.go_cell(cell.line, at, cx);
            }
        }
    }

    fn edit_columns(&mut self, group: Range<usize>, edit: impl Fn(&mut Vec<String>, bool), cx: &mut Context<Self>) {
        let header = self.line_text(group.start);
        let indent = header[..header.len() - header.trim_start().len()].to_string();
        let mut rows = Vec::new();
        for line in group.clone() {
            let src = self.line_text(line);
            let mut row: Vec<String> =
                markdown::slots(src).iter().map(|s| src[markdown::trim_cell(src, s)].to_string()).collect();
            edit(&mut row, line == group.start + 1);
            rows.push(row);
        }
        let range = self.starts[group.start]..self.line_end(group.end - 1);
        self.replace(range, &format_rows(rows, &indent), false, cx);
    }

    pub(crate) fn insert_table(&mut self, cx: &mut Context<Self>) {
        if self.cell_at(self.head()).is_some() {
            return;
        }
        // On a line of its own, with an empty line on both sides.
        let line = self.line_of(self.head());
        let end = self.line_end(line);
        let blank = |line: Option<usize>| {
            line.filter(|l| *l < self.starts.len()).is_none_or(|l| self.line_text(l).trim().is_empty())
        };
        let before = match (blank(Some(line)), blank(line.checked_sub(1))) {
            (true, true) => "",
            (true, false) => "\n",
            _ => "\n\n",
        };
        let after = if line + 1 == self.starts.len() || !blank(Some(line + 1)) { "\n" } else { "" };
        let table = "|     |     |\n| --- | --- |\n|     |     |";
        self.replace(end..end, &format!("{before}{table}{after}"), false, cx);
        self.go_cell(line + before.len(), 0, cx);
    }

    /// Replaces `range` on behalf of the user. A table that is only partly covered keeps
    /// its pipes and rows; just the text in its cells goes. Returns where `new` ended up.
    pub(crate) fn input(&mut self, range: Range<usize>, new: &str, typing: bool, cx: &mut Context<Self>) -> Range<usize> {
        let mut range = range;
        if self.reading {
            return range;
        }
        let mut from = self.cell_at(range.start);
        // Without a leading pipe, emptying the first cell would shift the whole row.
        if let Some(cell) = &from
            && !self.line_text(cell.line).trim_start().starts_with('|')
        {
            let start = self.starts[cell.line];
            self.replace(start..start, "| ", false, cx);
            range = range.start + 2..range.end + 2;
            self.selected = range.clone();
            from = self.cell_at(range.start);
        }
        let mut to = self.cell_at(range.end);
        let group = |cell: &Option<Cell>| cell.as_ref().and_then(|c| self.table_at(c.line)).map(|t| t.0);
        let (first, last) = (group(&from), group(&to));
        let same_cell = matches!((&from, &to), (Some(a), Some(b)) if (a.line, a.column) == (b.line, b.column));
        if first != last {
            // Selections that run through a whole table take the table with them.
            if let (Some(cell), Some(group)) = (&from, &first)
                && cell.line == group.start
                && range.start <= self.cell_range(cell.line, 0).start
            {
                range.start = self.starts[group.start];
                from = None;
            }
            if let (Some(cell), Some(group)) = (&to, &last)
                && cell.line + 1 == group.end
                && self.next_cell(cell, true).is_none()
                && range.end >= self.cell_range(cell.line, cell.column).end
            {
                range.end = self.line_end(cell.line);
                to = None;
            }
        }
        let new = match &from {
            Some(cell) => for_cell(new, &self.text[cell.text.start.min(range.start)..range.start]),
            None => new.replace("\r\n", "\n"),
        };
        let mut kept = String::new();
        if !same_cell && (from.is_some() || to.is_some()) {
            let guarded = |line: usize| {
                let group = self.table_at(line).map(|t| t.0);
                group.is_some() && (from.is_some() && group == first || to.is_some() && group == last)
            };
            let lines = self.line_of(range.start)..=self.line_of(range.end);
            for line in lines.clone() {
                let end = self.line_end(line).min(range.end);
                let mut at = self.starts[line].max(range.start);
                if guarded(line) {
                    if !self.on_table_rule(line) {
                        let src = self.line_text(line);
                        for slot in markdown::slots(src) {
                            let cell = markdown::trim_cell(src, &slot);
                            let (start, stop) = (self.starts[line] + cell.start, self.starts[line] + cell.end);
                            if at < start.min(end) {
                                kept.push_str(&self.text[at..start.min(end)]);
                            }
                            at = at.max(stop);
                        }
                    }
                    if at < end {
                        kept.push_str(&self.text[at..end]);
                    }
                }
                if line < *lines.end() && (guarded(line) || guarded(line + 1)) {
                    kept.push('\n');
                }
            }
        }
        let placed = range.start..range.start + new.len();
        self.replace(range, &(new + &kept), typing, cx);
        if !kept.is_empty() {
            self.selected = placed.end..placed.end;
            self.reveal = Some(placed.end);
        }
        placed
    }

    /// The text to delete for a Backspace or Delete that would reach `other`.
    pub(crate) fn erase_range(&mut self, other: usize, cx: &mut Context<Self>) -> Range<usize> {
        let head = self.head();
        if let Some(cell) = self.cell_at(head) {
            let other = other.clamp(cell.text.start, cell.text.end);
            return head.min(other)..head.max(other);
        }
        let line = self.line_of(head);
        if self.line_of(other) != line && self.table_at(self.line_of(other)).is_some() {
            // Joining text onto a row would break the table; an empty line can go.
            if self.line_text(line).is_empty() {
                return if other < head { head - 1..head } else { head..head + 1 };
            }
            if other < head {
                self.set_head(other, false, cx);
            }
            return self.head()..self.head();
        }
        head.min(other)..head.max(other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test; // gpui exports a `test` macro of its own

    #[test]
    fn text_is_escaped_for_cells() {
        assert_eq!(for_cell("a|b\nc", ""), "a\\|b c");
        assert_eq!(for_cell("a\\|b", ""), "a\\|b");
        assert_eq!(for_cell("|", "x\\"), "|");
    }

    #[test]
    fn rows_line_up() {
        let row = |cells: &[&str]| cells.iter().map(|c| c.to_string()).collect::<Vec<_>>();
        let text = format_rows(vec![row(&["é", "long"]), row(&[":-", "-:"]), row(&["x"])], "");
        assert_eq!(text, "| é   | long |\n| :-- | ---: |\n| x   |      |");
    }
}
