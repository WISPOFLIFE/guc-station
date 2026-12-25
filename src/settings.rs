//! Preferences on disk, plus the folder where raw portal pages are saved.

use crate::theme::AppTheme;
use guc::academic::{self, CourseGrades, Mark};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: AppTheme,
    /// Where CMS files and mail attachments are saved. None until the user
    /// has picked one, which they're asked to do after first signing in.
    pub download_dir: Option<PathBuf>,
    /// Start in the tray when you sign in to Windows.
    pub start_on_boot: bool,
    /// Windows notifications for new mail, grades and portal notifications.
    pub notifications: bool,
    /// Ask GitHub about once a day whether a newer version is out.
    pub auto_update_check: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: AppTheme::default(), download_dir: None, start_on_boot: true, notifications: true, auto_update_check: true }
    }
}

/// What Windows notifications have already covered, so each new mail, grade
/// or portal notification is announced once, even across restarts.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    /// False until the first check of each, which records what's there
    /// without announcing it.
    pub mail_primed: bool,
    pub notifications_primed: bool,
    pub mail: Vec<String>,
    pub notifications: Vec<String>,
    /// Whose grades these are. The first check for someone records what's
    /// there without announcing it.
    pub grades_of: Option<String>,
    /// By course and name.
    pub grades: BTreeMap<String, SeenGrade>,
    /// When GitHub was last asked about updates automatically (Unix seconds).
    pub update_checked_at: u64,
    /// The newest version already announced, so each is announced once.
    pub update_announced: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeenGrade {
    pub parts: usize,
    pub score: String,
}

/// Something to tell the user about a grade.
#[derive(Debug, PartialEq)]
pub enum GradeNews {
    /// Newly published, or more of it was marked.
    New(Mark),
    /// Published before, with another score.
    Changed(Mark),
}

impl Seen {
    /// Records someone's grades and returns what's new since the last time.
    pub fn note_grades(&mut self, username: &str, grades: &[CourseGrades]) -> Vec<GradeNews> {
        // No courses at all is more likely a hiccup than an answer.
        if grades.is_empty() {
            return Vec::new();
        }
        let username = username.to_lowercase();
        let first_time = self.grades_of.as_ref() != Some(&username);
        if first_time {
            self.grades_of = Some(username);
            self.grades.clear();
        }
        let mut news = Vec::new();
        for mark in academic::marks(grades) {
            let now = SeenGrade { parts: mark.parts, score: mark.score.clone() };
            // One that disappears for a while stays recorded, so it isn't new when it's back.
            match self.grades.insert(format!("{}|{}", mark.course, mark.name), now.clone()) {
                Some(before) if before == now => {}
                Some(before) if before.parts >= now.parts => news.push(GradeNews::Changed(mark)),
                _ => news.push(GradeNews::New(mark)),
            }
        }
        if first_time { Vec::new() } else { news }
    }

    const KEEP: usize = 400;
    /// Automatic update checks are at least this far apart.
    pub const UPDATE_EVERY_SECS: u64 = 24 * 60 * 60;

    /// A day has passed since the last automatic check, or the clock went back.
    pub fn update_check_due(&self, now: u64) -> bool {
        now < self.update_checked_at || now - self.update_checked_at >= Self::UPDATE_EVERY_SECS
    }

    pub fn load() -> Self {
        std::fs::read_to_string(data_dir().join("seen.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&mut self) {
        for list in [&mut self.mail, &mut self.notifications] {
            let extra = list.len().saturating_sub(Self::KEEP);
            list.drain(..extra);
        }
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(json) = serde_json::to_string(self) {
            let _ = std::fs::write(dir.join("seen.json"), json);
        }
    }
}

/// The folder suggested on first start: Downloads/GUC Station.
pub fn default_download_dir() -> PathBuf {
    dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from(".")).join(FOLDER_NAME)
}

pub const FOLDER_NAME: &str = "GUC Station";

/// The GUC Station folder inside a location the user picked. Picking a
/// folder that's already called GUC Station uses it as it is.
pub fn station_folder(picked: &std::path::Path) -> PathBuf {
    let named = picked.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(FOLDER_NAME));
    if named { picked.to_path_buf() } else { picked.join(FOLDER_NAME) }
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn data_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join("GUC Station")
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read_to_string(data_dir().join("settings.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn downloads(&self) -> PathBuf {
        self.download_dir.clone().unwrap_or_else(default_download_dir)
    }

    pub fn save(&self) {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(dir.join("settings.json"), json);
        }
    }
}

pub fn save_page(name: &str, html: &str) -> std::io::Result<PathBuf> {
    let dir = data_dir().join("pages");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.html", name.to_lowercase()));
    std::fs::write(&path, html)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn picked_location_gets_its_own_folder() {
        assert_eq!(station_folder(Path::new("D:/Uni")), Path::new("D:/Uni").join("GUC Station"));
        assert_eq!(station_folder(Path::new("D:/Uni/guc station")), Path::new("D:/Uni/guc station"));
        let old: Settings = serde_json::from_str(r#"{"theme":"Dark"}"#).unwrap();
        assert!(old.download_dir.is_none(), "settings from before this option still load");
        assert!(old.start_on_boot && old.notifications && old.auto_update_check, "background options default to on");
    }

    /// A course with (quiz, score, out of) rows.
    fn course(name: &str, midterm: Option<&str>, rows: &[(&str, Option<f32>, f32)]) -> CourseGrades {
        let quizzes = rows
            .iter()
            .map(|(name, score, max)| academic::Quiz { name: name.to_string(), element: "Question1".into(), score: *score, max: Some(*max), staff: String::new() })
            .collect();
        CourseGrades { course: name.into(), quizzes, midterm: midterm.map(str::to_string) }
    }

    fn said(news: Vec<GradeNews>) -> Vec<String> {
        news.into_iter()
            .map(|n| match n {
                GradeNews::New(m) => format!("new {} {} {}", m.course, m.name, m.shown),
                GradeNews::Changed(m) => format!("changed {} {} {}", m.course, m.name, m.shown),
            })
            .collect()
    }

    #[test]
    fn announces_each_grade_once() {
        let mut seen = Seen::default();
        let before = [course("A", None, &[("Quiz 1", Some(8.0), 10.0), ("Quiz 2", None, 10.0)]), course("B", None, &[])];
        assert!(seen.note_grades("sara", &before).is_empty(), "what's already there isn't news");
        assert!(seen.note_grades("Sara", &before).is_empty());

        let after = [course("A", Some("82.50"), &[("Quiz 1", Some(8.0), 10.0), ("Quiz 2", Some(0.0), 10.0)]), course("B", None, &[("Quiz 1", Some(4.5), 5.0)])];
        assert_eq!(said(seen.note_grades("sara", &after)), ["new A Midterm 82.5%", "new A Quiz 2 0 / 10", "new B Quiz 1 4.5 / 5"]);
        assert!(seen.note_grades("sara", &after).is_empty(), "only once");

        // Across a restart too.
        let mut seen: Seen = serde_json::from_str(&serde_json::to_string(&seen).unwrap()).unwrap();
        assert!(seen.note_grades("sara", &after).is_empty());
    }

    #[test]
    fn a_quiz_is_one_grade_however_many_questions() {
        let mut seen = Seen::default();
        seen.note_grades("sara", &[course("A", None, &[("Quiz 1", Some(3.0), 5.0), ("Quiz 1", None, 5.0)])]);
        let marked = [course("A", None, &[("Quiz 1", Some(3.0), 5.0), ("Quiz 1", Some(4.0), 5.0)])];
        assert_eq!(said(seen.note_grades("sara", &marked)), ["new A Quiz 1 7 / 10"]);
        let regraded = [course("A", None, &[("Quiz 1", Some(5.0), 5.0), ("Quiz 1", Some(4.0), 5.0)])];
        assert_eq!(said(seen.note_grades("sara", &regraded)), ["changed A Quiz 1 9 / 10"]);
    }

    #[test]
    fn hiccups_and_other_accounts_arent_news() {
        let mut seen = Seen::default();
        let hers = [course("A", None, &[("Quiz 1", Some(8.0), 10.0)])];
        // An empty answer doesn't count as the first look.
        assert!(seen.note_grades("sara", &[]).is_empty() && seen.grades_of.is_none());
        seen.note_grades("sara", &hers);
        assert!(seen.note_grades("sara", &[]).is_empty());
        assert!(seen.note_grades("sara", &[course("A", None, &[])]).is_empty(), "taken down for a while");
        assert!(seen.note_grades("sara", &hers).is_empty(), "and back");
        assert!(seen.note_grades("mona", &[course("C", Some("50"), &[])]).is_empty(), "someone else signed in");
        let old: Seen = serde_json::from_str(r#"{"mail_primed":true}"#).unwrap();
        assert!(old.grades_of.is_none(), "files from before this still load");
    }

    #[test]
    fn update_checks_are_a_day_apart() {
        let mut seen = Seen::default();
        assert!(seen.update_check_due(1_000_000), "never checked");
        seen.update_checked_at = 1_000_000;
        assert!(!seen.update_check_due(1_000_000 + 60 * 60));
        assert!(seen.update_check_due(1_000_000 + Seen::UPDATE_EVERY_SECS));
        assert!(seen.update_check_due(999_000), "clock moved back");
        let old: Seen = serde_json::from_str(r#"{"mail_primed":true}"#).unwrap();
        assert!(old.update_announced.is_none() && old.update_check_due(1_000_000), "files from before this still load");
    }
}
