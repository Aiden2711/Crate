//! Which lines were changed since the document was opened, for the bars beside them.

/// Lines `start..end` that were changed, and whether they have been saved since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    pub start: usize,
    pub end: usize,
    pub saved: bool,
}

/// Marks in order, apart from each other.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineMarks(Vec<Mark>);

impl LineMarks {
    pub fn all(&self) -> &[Mark] {
        &self.0
    }

    /// Whether a line was changed, and if so whether it is saved.
    pub fn get(&self, line: usize) -> Option<bool> {
        let after = self.0.partition_point(|m| m.start <= line);
        self.0[..after].last().filter(|m| line < m.end).map(|m| m.saved)
    }

    /// Lines `start..old_end` became the changed lines `start..new_end`, and those below moved.
    pub fn replace(&mut self, start: usize, old_end: usize, new_end: usize) {
        let mut out: Vec<Mark> = Vec::with_capacity(self.0.len() + 2);
        let mut push = |mark: Mark| match out.last_mut() {
            _ if mark.start >= mark.end => {}
            Some(last) if last.end == mark.start && last.saved == mark.saved => last.end = mark.end,
            _ => out.push(mark),
        };
        self.0.iter().filter(|m| m.start < start).for_each(|m| push(Mark { end: m.end.min(start), ..*m }));
        push(Mark { start, end: new_end, saved: false });
        for m in self.0.iter().filter(|m| m.end > old_end) {
            push(Mark { start: m.start.max(old_end) - old_end + new_end, end: m.end - old_end + new_end, saved: m.saved });
        }
        self.0 = out;
    }

    pub fn save(&mut self) {
        let lines = std::mem::take(&mut self.0);
        for m in lines {
            match self.0.last_mut() {
                Some(last) if last.end == m.start => last.end = m.end,
                _ => self.0.push(Mark { saved: true, ..m }),
            }
        }
    }

    /// The first line of the nearest changed stretch below or above `line`.
    pub fn next(&self, line: usize, down: bool) -> Option<usize> {
        if down {
            self.0.iter().map(|m| m.start).find(|&s| s > line)
        } else {
            self.0.iter().rev().find(|m| m.end <= line).map(|m| m.start)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_follow_their_lines() {
        let mut marks = LineMarks::default();
        marks.replace(5, 6, 6);
        assert_eq!((marks.get(4), marks.get(5), marks.get(6)), (None, Some(false), None));
        marks.save();
        // Two lines more above move it down; deleting them brings it back.
        marks.replace(1, 2, 4);
        assert_eq!((marks.get(5), marks.get(7), marks.get(2)), (None, Some(true), Some(false)));
        assert_eq!((marks.next(0, true), marks.next(2, true), marks.next(9, false)), (Some(1), Some(7), Some(7)));
        marks.replace(1, 4, 2);
        assert_eq!(marks.all(), [Mark { start: 1, end: 2, saved: false }, Mark { start: 5, end: 6, saved: true }]);
        marks.replace(0, 9, 1);
        assert_eq!(marks.all(), [Mark { start: 0, end: 1, saved: false }]);
    }
}
