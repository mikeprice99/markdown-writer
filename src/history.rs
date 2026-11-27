//! Undo and redo for one document.
//!
//! The app looks at the text once a frame and records each change, wherever
//! it came from: typing, the toolbar, list and table keys, find and replace.
//! Typing is grouped into words, so one undo takes back a word rather than a
//! letter; any other change is a step of its own.

/// The most steps kept.
const LIMIT: usize = 1000;
/// A pause in typing this long (seconds) starts a new step.
const PAUSE: f64 = 1.5;

#[derive(Clone, Debug, PartialEq)]
pub struct Snap {
    pub text: String,
    /// Selection as (anchor, cursor) character indices.
    pub sel: (usize, usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Typing {
    Insert { space: bool },
    Delete,
}

pub struct History {
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    /// The document as last seen.
    now: Snap,
    /// The step being typed into, which more typing can join.
    typing: Option<Typing>,
    last_edit: f64,
}

impl History {
    pub fn new(text: &str) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            now: Snap { text: text.to_string(), sel: (0, 0) },
            typing: None,
            last_edit: 0.0,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Record the document as it is now. Call once a frame.
    pub fn observe(&mut self, text: &str, sel: (usize, usize), time: f64) {
        if text == self.now.text {
            // Only the cursor moved: remember it, so undo puts it back, and
            // let the next letter start a new step.
            if sel != self.now.sel {
                self.now.sel = sel;
                self.typing = None;
            }
            return;
        }
        let kind = typing(&self.now.text, text);
        let joins = match (self.typing, kind) {
            (Some(prev), Some(k)) if time - self.last_edit < PAUSE => match (prev, k) {
                (Typing::Delete, Typing::Delete) => true,
                // A space after a word starts the next word's step.
                (Typing::Insert { space: a }, Typing::Insert { space: b }) => a || !b,
                _ => false,
            },
            _ => false,
        };
        let next = Snap { text: text.to_string(), sel };
        let before = std::mem::replace(&mut self.now, next);
        if !joins {
            self.undo.push(before);
            if self.undo.len() > LIMIT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.typing = kind;
        self.last_edit = time;
    }

    /// Step back. Returns the document to show.
    pub fn undo(&mut self) -> Option<Snap> {
        let prev = self.undo.pop()?;
        self.redo.push(std::mem::replace(&mut self.now, prev.clone()));
        self.typing = None;
        Some(prev)
    }

    /// Step forward again after an undo.
    pub fn redo(&mut self) -> Option<Snap> {
        let next = self.redo.pop()?;
        self.undo.push(std::mem::replace(&mut self.now, next.clone()));
        self.typing = None;
        Some(next)
    }
}

/// Whether going from `a` to `b` is one letter typed or deleted.
fn typing(a: &str, b: &str) -> Option<Typing> {
    let pre = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[floor(a, pre)..], &b[floor(b, pre)..]);
    let suf = a.bytes().rev().zip(b.bytes().rev()).take_while(|(x, y)| x == y).count();
    let suf = suf.min(a.len()).min(b.len());
    let (a, b) = (&a[..ceil(a, a.len() - suf)], &b[..ceil(b, b.len() - suf)]);
    let one = |s: &str| s.chars().count() == 1;
    match (a.is_empty(), b.is_empty()) {
        (true, false) if one(b) => Some(Typing::Insert { space: b.chars().all(char::is_whitespace) }),
        (false, true) if one(a) => Some(Typing::Delete),
        _ => None,
    }
}

fn floor(s: &str, mut i: usize) -> usize {
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil(s: &str, mut i: usize) -> usize {
    while !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_text(h: &mut History, text: &mut String, s: &str, t: &mut f64) {
        for c in s.chars() {
            text.push(c);
            *t += 0.1;
            let n = text.chars().count();
            h.observe(text, (n, n), *t);
        }
    }

    #[test]
    fn typing_undoes_a_word_at_a_time() {
        let mut h = History::new("");
        let (mut text, mut t) = (String::new(), 0.0);
        type_text(&mut h, &mut text, "hello big world", &mut t);
        assert_eq!(h.undo().unwrap().text, "hello big");
        assert_eq!(h.undo().unwrap().text, "hello");
        assert_eq!(h.undo().unwrap().text, "");
        assert!(h.undo().is_none());
        assert_eq!(h.redo().unwrap().text, "hello");
        assert_eq!(h.redo().unwrap().text, "hello big");
    }

    #[test]
    fn other_changes_are_steps_of_their_own() {
        let mut h = History::new("word");
        h.observe("word", (0, 4), 1.0);
        h.observe("**word**", (2, 6), 1.1);
        h.observe("# **word**", (4, 8), 1.2);
        let s = h.undo().unwrap();
        assert_eq!(s, Snap { text: "**word**".into(), sel: (2, 6) });
        let s = h.undo().unwrap();
        assert_eq!(s, Snap { text: "word".into(), sel: (0, 4) });
    }

    #[test]
    fn a_pause_or_moving_the_cursor_starts_a_new_step() {
        let mut h = History::new("");
        h.observe("a", (1, 1), 0.0);
        h.observe("ab", (2, 2), 5.0);
        h.observe("ab", (0, 0), 5.1);
        h.observe("cab", (1, 1), 5.2);
        assert_eq!(h.undo().unwrap().text, "ab");
        assert_eq!(h.undo().unwrap().text, "a");
    }

    #[test]
    fn deleting_groups_and_a_new_change_clears_redo() {
        let mut h = History::new("abc");
        h.observe("abc", (3, 3), 0.0);
        h.observe("ab", (2, 2), 0.1);
        h.observe("a", (1, 1), 0.2);
        assert_eq!(h.undo().unwrap().text, "abc");
        assert!(h.can_redo());
        h.observe("abcd", (4, 4), 0.3);
        assert!(!h.can_redo());
    }

    #[test]
    fn one_letter_changes_in_unicode_text() {
        assert!(matches!(typing("café", "cafée"), Some(Typing::Insert { space: false })));
        assert!(matches!(typing("naïve", "nave"), Some(Typing::Delete)));
        assert!(typing("é", "è").is_none());
        assert!(typing("ab", "a\n- ").is_none());
    }
}
