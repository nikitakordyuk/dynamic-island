//! The clipboard history (`specs/clipboard-notifications-privacy`): the last
//! texts and pictures copied while the Clipboard add-on is on, newest first.
//!
//! It lives in memory only and holds what may be private: nothing here can be
//! serialized, and `Debug` prints sizes, never contents, so an entry can't
//! slip into a file or the log. Windows' side is `services::clip_watch`.

use crate::notifications::clean;
use std::fmt;
use std::sync::Arc;

/// Entries kept; past this the oldest goes.
pub const MAX_ENTRIES: usize = 30;
/// Bytes kept (texts, pictures, thumbnails); past this the oldest go.
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
/// The preview line is made from this many characters of the text at most.
const PREVIEW_FROM: usize = 400;

/// A copied picture, as PNG.
#[derive(PartialEq, Eq)]
pub struct Picture {
    pub png: Vec<u8>,
    pub w: u32,
    pub h: u32,
    /// Bytes of the thumbnail the app keeps beside it.
    pub thumb_bytes: usize,
}

#[derive(Clone)]
pub enum Content {
    Text(Arc<str>),
    Picture(Arc<Picture>),
}

impl Content {
    fn bytes(&self) -> usize {
        match self {
            Content::Text(t) => t.len(),
            Content::Picture(p) => p.png.len() + p.thumb_bytes,
        }
    }

    fn same(&self, other: &Content) -> bool {
        match (self, other) {
            (Content::Text(a), Content::Text(b)) => a == b,
            (Content::Picture(a), Content::Picture(b)) => a.png == b.png,
            _ => false,
        }
    }
}

impl fmt::Debug for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Content::Text(t) => write!(f, "text, {} bytes", t.len()),
            Content::Picture(p) => write!(f, "picture, {}x{}, {} bytes", p.w, p.h, p.png.len()),
        }
    }
}

#[derive(Debug)]
pub struct Entry {
    pub id: u64,
    pub content: Content,
    /// When it was last copied (monotonic seconds).
    pub at: f64,
    line: Line,
}

/// The row's words (its own type so `Debug` can hide them).
struct Line {
    text: String,
    more: String,
}

impl fmt::Debug for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("...")
    }
}

impl Entry {
    /// The row's line: the text's beginning on one line, or what the picture is.
    pub fn title(&self) -> &str {
        &self.line.text
    }

    /// How much more there is: "12 lines", "3400 characters" (empty: the
    /// line says it all).
    pub fn more(&self) -> &str {
        &self.line.more
    }
}

fn line(c: &Content) -> Line {
    match c {
        Content::Text(t) => {
            let text = clean(&t.chars().take(PREVIEW_FROM).collect::<String>());
            let lines = t.trim_end().lines().count();
            let chars = t.chars().count();
            let more = if lines > 1 {
                format!("{lines} lines")
            } else if chars > 60 {
                format!("{chars} characters")
            } else {
                String::new()
            };
            Line { text: if text.is_empty() { "Blank text".into() } else { text }, more }
        }
        Content::Picture(p) => Line { text: "Picture".into(), more: format!("{} \u{d7} {}", p.w, p.h) },
    }
}

/// The entries, newest first.
#[derive(Debug, Default)]
pub struct History {
    list: Vec<Entry>,
    next: u64,
}

impl History {
    pub fn list(&self) -> &[Entry] {
        &self.list
    }

    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.list.iter().find(|e| e.id == id)
    }

    /// Something was copied at `at`. The same thing again moves its entry to
    /// the top. Returns the entry's id (None: too big to keep at all).
    pub fn add(&mut self, content: Content, at: f64) -> Option<u64> {
        if let Some(i) = self.list.iter().position(|e| e.content.same(&content)) {
            let id = self.list[i].id;
            self.touch(id, at);
            return Some(id);
        }
        if content.bytes() > MAX_BYTES {
            return None;
        }
        self.next += 1;
        let line = line(&content);
        self.list.insert(0, Entry { id: self.next, content, at, line });
        self.list.truncate(MAX_ENTRIES);
        while self.bytes() > MAX_BYTES {
            self.list.pop();
        }
        Some(self.next)
    }

    /// `id` was copied again: to the top.
    pub fn touch(&mut self, id: u64, at: f64) {
        if let Some(i) = self.list.iter().position(|e| e.id == id) {
            let mut e = self.list.remove(i);
            e.at = at;
            self.list.insert(0, e);
        }
    }

    pub fn remove(&mut self, id: u64) {
        self.list.retain(|e| e.id != id);
    }

    /// Forget a text wherever it is (a token the app took off the clipboard).
    pub fn forget_text(&mut self, text: &str) {
        self.list.retain(|e| !matches!(&e.content, Content::Text(t) if t.trim() == text.trim()));
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }

    fn bytes(&self) -> usize {
        self.list.iter().map(|e| e.content.bytes()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Content {
        Content::Text(s.into())
    }

    fn picture(n: u8, size: usize) -> Content {
        Content::Picture(Arc::new(Picture { png: vec![n; size], w: 1920, h: 1080, thumb_bytes: 100 }))
    }

    fn titles(h: &History) -> Vec<&str> {
        h.list().iter().map(|e| e.title()).collect()
    }

    #[test]
    fn newest_first_and_the_same_thing_once() {
        let mut h = History::default();
        let a = h.add(text("one"), 1.0);
        h.add(text("two"), 2.0);
        assert_eq!(titles(&h), ["two", "one"]);
        assert_eq!(h.add(text("one"), 3.0), a, "the same entry");
        assert_eq!(titles(&h), ["one", "two"]);
        assert_eq!(h.list()[0].at, 3.0);
        h.add(picture(1, 10), 4.0);
        h.add(picture(2, 10), 5.0);
        h.add(picture(1, 10), 6.0);
        assert_eq!(h.list().len(), 4);
    }

    #[test]
    fn the_oldest_go_past_either_limit() {
        let mut h = History::default();
        for i in 0..40 {
            h.add(text(&format!("text {i}")), i as f64);
        }
        assert_eq!(h.list().len(), MAX_ENTRIES);
        assert_eq!(h.list()[0].title(), "text 39");
        for i in 0..5 {
            h.add(picture(i, 20 * 1024 * 1024), 50.0);
        }
        assert_eq!(h.list().len(), 3, "three of 20 MB fit in 64");
        assert!(h.bytes() <= MAX_BYTES);
        assert_eq!(h.add(picture(9, MAX_BYTES), 60.0), None, "one that can never fit pushes nothing out");
        assert_eq!(h.list().len(), 3);
    }

    #[test]
    fn a_row_says_what_was_copied_on_one_line() {
        let mut h = History::default();
        h.add(text("fn main() {\r\n    run();\r\n}\r\n"), 0.0);
        let e = &h.list()[0];
        assert_eq!((e.title(), e.more()), ("fn main() { run(); }", "3 lines"));
        h.add(text(" \n "), 0.0);
        assert_eq!(h.list()[0].title(), "Blank text");
        h.add(text(&"x".repeat(5000)), 0.0);
        assert_eq!(h.list()[0].more(), "5000 characters");
        h.add(picture(1, 5), 0.0);
        assert_eq!((h.list()[0].title(), h.list()[0].more()), ("Picture", "1920 \u{d7} 1080"));
    }

    #[test]
    fn remove_forget_and_clear() {
        let mut h = History::default();
        let a = h.add(text("keep"), 0.0).unwrap();
        let b = h.add(text("drop"), 0.0).unwrap();
        h.add(text("  secret-token \n"), 0.0);
        h.remove(b);
        h.forget_text("secret-token");
        assert_eq!(h.list().iter().map(|e| e.id).collect::<Vec<_>>(), [a]);
        h.clear();
        assert!(h.list().is_empty() && h.get(a).is_none());
    }

    #[test]
    fn debug_never_shows_what_was_copied() {
        let mut h = History::default();
        h.add(text("hunter2"), 0.0);
        assert!(!format!("{h:?}").contains("hunter2"), "{h:?}");
    }
}
