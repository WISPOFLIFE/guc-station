//! The short messages that slide in at the bottom right: what's downloading,
//! what's been saved, and what went wrong.

use std::path::{Path, PathBuf};

/// More than this and the oldest make room.
const AT_ONCE: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Still going. Stays until it's replaced by how it went.
    Busy,
    Done,
    /// Worth reading, though nothing went wrong.
    Note,
    Failed,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub id: u64,
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    /// The folder to offer opening.
    pub folder: Option<PathBuf>,
    /// On its way out, and gone once it has slid off.
    pub leaving: bool,
}

impl Toast {
    fn new(kind: Kind, title: impl Into<String>, detail: impl Into<String>) -> Self {
        Toast { id: 0, kind, title: title.into(), detail: detail.into(), folder: None, leaving: false }
    }

    pub fn busy(title: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::new(Kind::Busy, title, detail)
    }

    pub fn done(title: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::new(Kind::Done, title, detail)
    }

    pub fn note(title: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::new(Kind::Note, title, detail)
    }

    pub fn failed(title: impl Into<String>, why: impl Into<String>) -> Self {
        Self::new(Kind::Failed, title, why)
    }

    /// A file that's now on this computer.
    pub fn saved(path: &Path) -> Self {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let folder = path.parent().map(Path::to_path_buf);
        let place = folder.as_deref().and_then(Path::file_name).map(|f| format!("In {}", f.to_string_lossy())).unwrap_or_default();
        Toast { folder, ..Self::done(format!("Saved {name}"), place) }
    }

    /// Seconds it stays. Failures stay until they're closed, so they can't be missed.
    pub fn life(&self) -> Option<f32> {
        match self.kind {
            Kind::Busy | Kind::Failed => None,
            Kind::Done => Some(5.0),
            Kind::Note => Some(10.0),
        }
    }
}

#[derive(Debug, Default)]
pub struct Toasts {
    shown: Vec<Toast>,
    last_id: u64,
}

impl Toasts {
    /// Oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &Toast> {
        self.shown.iter()
    }

    pub fn is_busy(&self) -> bool {
        self.shown.iter().any(|t| t.kind == Kind::Busy)
    }

    /// Shows a toast, and gives back the id to replace it by.
    pub fn show(&mut self, toast: Toast) -> u64 {
        self.last_id += 1;
        self.shown.push(Toast { id: self.last_id, ..toast });
        let staying = self.shown.iter().filter(|t| !t.leaving).count();
        if staying > AT_ONCE {
            // Something still going isn't dropped: how it went has yet to be said.
            if let Some(oldest) = self.shown.iter_mut().find(|t| !t.leaving && t.kind != Kind::Busy) {
                oldest.leaving = true;
            }
        }
        self.last_id
    }

    /// Turns a busy toast into how it went, or shows that anew if it was closed meanwhile.
    pub fn replace(&mut self, id: u64, toast: Toast) {
        match self.shown.iter_mut().find(|t| t.id == id && !t.leaving) {
            Some(old) => *old = Toast { id, ..toast },
            None => {
                self.show(toast);
            }
        }
    }

    pub fn close(&mut self, id: u64) {
        if let Some(t) = self.shown.iter_mut().find(|t| t.id == id) {
            t.leaving = true;
        }
    }

    /// It has slid off the window.
    pub fn gone(&mut self, id: u64) {
        self.shown.retain(|t| t.id != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(t: &Toasts) -> Vec<&str> {
        t.iter().filter(|t| !t.leaving).map(|t| t.title.as_str()).collect()
    }

    #[test]
    fn each_download_is_answered_in_its_own_toast() {
        let mut t = Toasts::default();
        let a = t.show(Toast::busy("Downloading a", ""));
        let b = t.show(Toast::busy("Downloading b", ""));
        t.replace(b, Toast::failed("Download failed", "No connection"));
        assert!(t.is_busy());
        t.replace(a, Toast::saved(Path::new("C:/Files/Course/a.pdf")));
        assert!(!t.is_busy());
        assert_eq!(titles(&t), ["Saved a.pdf", "Download failed"]);
        let saved = t.iter().next().unwrap();
        assert_eq!((saved.detail.as_str(), saved.folder.as_deref()), ("In Course", Some(Path::new("C:/Files/Course"))));
    }

    #[test]
    fn closing_a_busy_toast_still_says_how_it_went() {
        let mut t = Toasts::default();
        let id = t.show(Toast::busy("Downloading a", ""));
        t.close(id);
        t.replace(id, Toast::failed("Download failed", ""));
        assert_eq!(titles(&t), ["Download failed"]);
        t.gone(id);
        assert_eq!(t.iter().count(), 1);
    }

    #[test]
    fn the_oldest_make_room_but_not_ones_still_going() {
        let mut t = Toasts::default();
        t.show(Toast::busy("going", ""));
        for i in 0..AT_ONCE {
            t.show(Toast::done(i.to_string(), ""));
        }
        assert_eq!(titles(&t), ["going", "1", "2", "3"]);
    }
}
