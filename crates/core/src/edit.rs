//! A single-line text field without the drawing. Positions count characters, not bytes.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextBox {
    pub text: String,
    pub caret: usize,
    /// The other end of the selection.
    pub anchor: usize,
    /// Active IME composition range in `text`: `(start, len)` in characters.
    pub preedit: Option<(usize, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
}

fn clean_line(s: &str) -> String {
    s.trim_end_matches(['\r', '\n']).replace("\r\n", " ").chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

impl TextBox {
    pub fn new(text: &str) -> Self {
        let n = text.chars().count();
        Self { text: text.into(), caret: n, anchor: n, preedit: None }
    }
    pub fn len(&self) -> usize {
        self.text.chars().count()
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub fn set(&mut self, text: &str) {
        *self = Self::new(text);
    }
    pub fn selection(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }
    pub fn selected(&self) -> String {
        let (a, b) = self.selection();
        self.text.chars().skip(a).take(b - a).collect()
    }
    /// The text before a position, for measuring.
    pub fn before(&self, at: usize) -> String {
        self.text.chars().take(at).collect()
    }
    fn replace(&mut self, a: usize, b: usize, with: &str) {
        let tail: String = self.text.chars().skip(b).collect();
        self.text = self.before(a) + with + &tail;
        self.caret = a + with.chars().count();
        self.anchor = self.caret;
    }
    pub fn preedit_range(&self) -> Option<(usize, usize)> {
        self.preedit.filter(|&(_, n)| n > 0).map(|(a, n)| (a, a + n))
    }
    pub fn set_preedit(&mut self, s: &str, cursor: usize) {
        let (a, b) = match self.preedit.take() {
            Some((start, len)) => (start, start + len),
            None => self.selection(),
        };
        let clean = clean_line(s);
        const MOST: usize = 2000;
        let clean: String = clean.chars().take(MOST.saturating_sub(self.len() - (b - a))).collect();
        let n = clean.chars().count();
        self.replace(a, b, &clean);
        if n > 0 {
            self.preedit = Some((a, n));
            self.caret = a + cursor.min(n);
            self.anchor = self.caret;
        }
    }
    pub fn commit_preedit(&mut self, s: &str) {
        if let Some((start, len)) = self.preedit.take() {
            self.anchor = start;
            self.caret = start + len;
        }
        self.insert(s);
    }
    pub fn cancel_preedit(&mut self) -> bool {
        let Some((start, len)) = self.preedit.take() else { return false };
        self.replace(start, start + len, "");
        true
    }
    pub fn finish_preedit(&mut self) {
        if let Some((start, len)) = self.preedit.take() {
            self.caret = (start + len).min(self.len());
            self.anchor = self.caret;
        }
    }
    pub fn insert(&mut self, s: &str) {
        if self.preedit.is_some() {
            self.finish_preedit();
        }
        // One line only: pasted line breaks become spaces.
        let clean = clean_line(s);
        let (a, b) = self.selection();
        // Nothing that is typed here is longer; a whole log pasted by mistake is.
        const MOST: usize = 2000;
        let clean: String = clean.chars().take(MOST.saturating_sub(self.len() - (b - a))).collect();
        self.replace(a, b, &clean);
    }
    fn to(&self, m: Move) -> usize {
        let c: Vec<char> = self.text.chars().collect();
        let mut i = self.caret;
        match m {
            Move::Left => i.saturating_sub(1),
            Move::Right => (i + 1).min(c.len()),
            Move::Start => 0,
            Move::End => c.len(),
            Move::WordLeft => {
                while i > 0 && c[i - 1].is_whitespace() {
                    i -= 1;
                }
                while i > 0 && !c[i - 1].is_whitespace() {
                    i -= 1;
                }
                i
            }
            Move::WordRight => {
                while i < c.len() && !c[i].is_whitespace() {
                    i += 1;
                }
                while i < c.len() && c[i].is_whitespace() {
                    i += 1;
                }
                i
            }
        }
    }
    pub fn go(&mut self, m: Move, select: bool) {
        if self.preedit.is_some() {
            self.finish_preedit();
        }
        let (a, b) = self.selection();
        self.caret = match m {
            // Arrow keys drop a selection at its edge.
            Move::Left if !select && a != b => a,
            Move::Right if !select && a != b => b,
            _ => self.to(m),
        };
        if !select {
            self.anchor = self.caret;
        }
    }
    pub fn place(&mut self, at: usize, select: bool) {
        self.preedit = None;
        self.caret = at.min(self.len());
        if !select {
            self.anchor = self.caret;
        }
    }
    pub fn select_all(&mut self) {
        self.preedit = None;
        (self.anchor, self.caret) = (0, self.len());
    }
    /// Delete the selection, or what `m` jumps over.
    pub fn delete(&mut self, m: Move) {
        if self.preedit.is_some() {
            self.finish_preedit();
        }
        let (a, b) = self.selection();
        if a != b {
            return self.replace(a, b, "");
        }
        let t = self.to(m);
        self.replace(t.min(self.caret), t.max(self.caret), "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typing_and_deleting_polish() {
        let mut t = TextBox::default();
        for s in ["ż", "ó", "ł", "w", "\n"] {
            t.insert(s);
        }
        assert_eq!((t.text.as_str(), t.caret), ("żółw", 4));
        t.delete(Move::Left);
        t.go(Move::Start, false);
        t.delete(Move::Right);
        assert_eq!((t.text.as_str(), t.caret), ("ół", 0));
    }
    #[test]
    fn selections() {
        let mut t = TextBox::new("one two three");
        t.go(Move::WordLeft, true);
        assert_eq!(t.selected(), "three");
        t.insert("3");
        assert_eq!(t.text, "one two 3");
        t.select_all();
        t.go(Move::Left, false);
        assert_eq!((t.caret, t.selected().as_str()), (0, ""));
        t.go(Move::WordRight, false);
        assert_eq!(t.caret, 4);
        t.delete(Move::WordRight);
        assert_eq!(t.text, "one 3");
        t.insert("a\r\nb");
        assert_eq!(t.text, "one a b3");
    }
    #[test]
    fn ime_preedit_and_commit() {
        let mut t = TextBox::new("gõ ");
        t.set_preedit("tiê", 3);
        assert_eq!((t.text.as_str(), t.caret, t.preedit_range()), ("gõ tiê", 6, Some((3, 6))));
        t.set_preedit("tiếng", 5);
        assert_eq!((t.text.as_str(), t.caret, t.preedit_range()), ("gõ tiếng", 8, Some((3, 8))));
        t.commit_preedit("tiếng");
        assert_eq!((t.text.as_str(), t.caret, t.preedit_range()), ("gõ tiếng", 8, None));
        t.set_preedit("vi", 2);
        assert!(t.cancel_preedit());
        assert_eq!((t.text.as_str(), t.caret, t.preedit_range()), ("gõ tiếng", 8, None));
    }
}
