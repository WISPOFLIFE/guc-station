#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod desktop;
mod equal_row;
mod icons;
mod motion;
mod notice;
#[cfg(windows)]
mod pdf;
/// Elsewhere the viewer explains itself and the file can still be downloaded.
#[cfg(not(windows))]
mod pdf {
    #[derive(Debug)]
    pub struct Document {
        pub pages: Vec<(f32, f32)>,
    }
    pub fn open(_: &[u8]) -> Result<Document, String> {
        Err("Viewing PDFs inside the app needs Windows. Download the file instead.".into())
    }
    pub fn render(_: &Document, _: usize, _: u32) -> Result<Vec<u8>, String> {
        Err(String::new())
    }
}
mod screens;
mod settings;
mod skeleton;
mod theme;
mod toast;
mod tools;
mod update;
mod views;

use guc::academic::{self, CourseAttendance, CourseGrades, Evaluation};
use guc::announcement;
use guc::client::{Credentials, GucClient};
use guc::mail::{self, Folder};
use guc::page::{self, Choice, Page, Target};
use guc::portal::{self, Section};
use guc::creds;
use iced::widget::{scrollable, text_editor};
use iced::{Size, Subscription, Task, Theme, window};
use settings::Settings;
use toast::{Toast, Toasts};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use url::Url;

pub const MAIL_PAGE_SIZE: u32 = 40;
/// How often the app checks for new mail and portal notifications.
const POLL_EVERY: std::time::Duration = std::time::Duration::from_secs(5 * 60);
/// How often grades are fetched again, in seconds. It takes a request per course.
const GRADES_EVERY: u64 = 60 * 60;
/// Sooner when the last try failed, e.g. because the PC had just woken up.
const GRADES_RETRY: u64 = 10 * 60;
/// The first time waits a little, out of the way of signing in.
const GRADES_FIRST: u64 = 30;
/// How often to see whether that's due. Going by the clock keeps it right when the PC sleeps.
const GRADES_TICK: std::time::Duration = std::time::Duration::from_secs(60);
/// How often to see whether a day has passed since the last update check.
const UPDATE_TICK: std::time::Duration = std::time::Duration::from_secs(60 * 60);
/// The first automatic update check waits a little after start, out of the way of signing in.
const FIRST_UPDATE_CHECK: std::time::Duration = std::time::Duration::from_secs(2 * 60);
/// More new items than this at once become one summary notification.
const TOASTS_AT_ONCE: usize = 3;

fn initial_size() -> Size {
    Size::new(1280.0, 820.0)
}

fn main() -> iced::Result {
    // Opening GUC Station again brings the running copy's window forward instead.
    if !desktop::claim_instance() {
        return Ok(());
    }
    update::clean_up();
    motion::set_still(!desktop::animations_on());
    // Kept until the app quits; dropping it removes the icon.
    let _tray = desktop::tray();
    // Started with Windows: stay in the tray, unless there's no saved sign-in to use.
    let visible = !(desktop::started_in_background() && creds::load().is_some());
    iced::application("GUC Station", App::update, App::view)
        .theme(App::theme)
        .font(include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/IBMPlexSans-Medium.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf").as_slice())
        .default_font(theme::REGULAR)
        .window(window::Settings {
            size: initial_size(),
            min_size: Some(Size::new(960.0, 640.0)),
            icon: window::icon::from_file_data(include_bytes!("../assets/brand/app-icon-256.png"), None).ok(),
            visible,
            // Closing hides the window; the app keeps running in the tray.
            exit_on_close_request: false,
            ..Default::default()
        })
        .subscription(App::subscription)
        .antialiasing(true)
        .run_with(App::new)
}

/// Shared handle to the signed-in HTTP client.
#[derive(Clone)]
pub struct Client(Arc<GucClient>);

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Client({})", self.0.username())
    }
}

#[derive(Debug, Clone, Default)]
pub enum Load<T> {
    #[default]
    Idle,
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Load<T> {
    pub fn is_loading(&self) -> bool {
        matches!(self, Load::Loading)
    }

    pub fn ready(&self) -> Option<&T> {
        match self {
            Load::Ready(v) => Some(v),
            _ => None,
        }
    }
}

impl<T> From<Result<T, String>> for Load<T> {
    fn from(r: Result<T, String>) -> Self {
        match r {
            Ok(v) => Load::Ready(v),
            Err(e) => Load::Failed(e),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Section(Section),
    Cms,
    Mail,
    Gpa,
    GradeCalc,
    Settings,
}

#[derive(Default)]
pub struct LoginForm {
    pub login: String,
    pub password: String,
    pub remember: bool,
    pub busy: bool,
    pub error: Option<String>,
}

pub struct CmsState {
    pub home: Load<Page>,
    pub courses: Vec<academic::CmsCourse>,
    /// Every season's courses, this one's included.
    pub all: Load<Vec<academic::CmsCourse>>,
    pub course: Option<(String, Load<Page>)>,
    pub weeks: Vec<academic::CmsWeek>,
    /// What staff wrote at the top of the course page, and its images.
    pub announcement: Vec<announcement::Block>,
    pub images: HashMap<Url, Load<ShownImage>>,
    /// Whether a long announcement is shown whole.
    pub announcement_open: bool,
    pub filter: String,
    /// Content type filter, e.g. "Lecture slides"; None shows everything.
    pub kind: Option<String>,
}

impl CmsState {
    /// The courses that aren't on the home page any more, by season.
    pub fn previous(&self) -> Vec<(&str, Vec<&academic::CmsCourse>)> {
        let mut seasons: Vec<(&str, Vec<&academic::CmsCourse>)> = Vec::new();
        let all = self.all.ready().into_iter().flatten();
        for c in all.filter(|c| !self.courses.iter().any(|now| now.url == c.url)) {
            match seasons.last_mut() {
                Some((season, courses)) if *season == c.season => courses.push(c),
                _ => seasons.push((&c.season, vec![c])),
            }
        }
        seasons
    }
}

pub struct MailState {
    pub folder: Folder,
    pub offset: u32,
    pub list: Load<(Vec<mail::Summary>, u32)>,
    pub open_id: Option<String>,
    pub open: Load<mail::Message>,
    /// The open message's body, in a read-only editor so it can be selected and copied.
    pub body: text_editor::Content,
    pub images: Load<Vec<ShownImage>>,
    /// Images in the open message that couldn't be downloaded or decoded.
    pub images_failed: usize,
    /// What's typed in the search box, and the search the list currently shows.
    pub query: String,
    pub active_query: String,
    /// A message being written. It's kept while the user reads other mail,
    /// until it's sent or discarded; `composing` says whether it's on screen.
    pub draft: Option<Draft>,
    pub composing: bool,
}

pub struct Draft {
    pub kind: mail::Compose,
    /// The message being answered or forwarded: its id and change key.
    pub original: Option<(String, String)>,
    /// What the reply or forward is about, shown under the heading.
    pub about: String,
    pub to: String,
    pub cc: String,
    pub show_cc: bool,
    pub subject: String,
    pub body: text_editor::Content,
    pub attachments: Vec<mail::OutFile>,
    pub sending: bool,
    pub error: Option<String>,
    /// Discarding something typed takes a second click.
    pub confirm_discard: bool,
}

/// GUC's mail server turns away bigger messages, so the app stops before that.
pub const MAX_ATTACHMENTS_BYTES: usize = 10 * 1024 * 1024;

impl Draft {
    /// A new message, or a reply or forward with its recipients and subject filled in.
    pub fn new(kind: mail::Compose, original: Option<&mail::Message>, username: &str) -> Draft {
        use mail::Compose;
        let me = |m: &mail::Mailbox| mail::is_me(m, username);
        let (mut to, mut cc) = (Vec::new(), Vec::new());
        let (mut subject, mut about) = (String::new(), String::new());
        if let Some(m) = original {
            let from_me = m.sender.as_ref().is_some_and(me);
            match kind {
                Compose::Reply | Compose::ReplyAll => {
                    // Answering your own sent mail goes to the people it went to.
                    if from_me {
                        to.extend(m.to_list.iter().filter(|r| !me(r)).cloned());
                    } else {
                        to.extend(m.sender.clone());
                    }
                    if kind == Compose::ReplyAll {
                        if !from_me {
                            to.extend(m.to_list.iter().filter(|r| !me(r)).cloned());
                        }
                        cc.extend(m.cc_list.iter().filter(|r| !me(r)).cloned());
                    }
                    subject = prefixed("RE:", &[], &m.subject);
                    about = format!("Replying to {}", if m.from.is_empty() { "this message" } else { m.from.as_str() });
                }
                Compose::Forward => {
                    subject = prefixed("FW:", &["fwd:"], &m.subject);
                    about = format!("Forwarding \"{}\"", if m.subject.is_empty() { "(no subject)" } else { m.subject.as_str() });
                }
                Compose::New => {}
            }
        }
        // No one twice, and only addresses that can be typed back in.
        let mut seen = std::collections::HashSet::new();
        let mut keep = |list: Vec<mail::Mailbox>| -> String {
            list.into_iter()
                .filter(|r| r.is_smtp() && seen.insert(r.address.to_lowercase()))
                .map(|r| mail::address_text(&r))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let to = keep(to);
        let cc = keep(cc);
        Draft {
            kind,
            original: original.filter(|_| kind != Compose::New).map(|m| (m.id.clone(), m.change_key.clone())),
            about,
            to,
            show_cc: !cc.is_empty(),
            cc,
            subject,
            body: text_editor::Content::new(),
            attachments: Vec::new(),
            sending: false,
            error: None,
            confirm_discard: false,
        }
    }

    /// Whether the user has written or attached anything that discarding would lose.
    pub fn has_content(&self) -> bool {
        !self.body.text().trim().is_empty() || !self.attachments.is_empty() || (self.kind == mail::Compose::New && (!self.to.trim().is_empty() || !self.subject.trim().is_empty()))
    }

    pub fn attachments_size(&self) -> usize {
        self.attachments.iter().map(|f| f.bytes.len()).sum()
    }
}

/// "RE: Subject", without stacking prefixes on a thread that already has one.
fn prefixed(prefix: &str, also: &[&str], subject: &str) -> String {
    let lower = subject.trim_start().to_lowercase();
    if lower.starts_with(&prefix.to_lowercase()) || also.iter().any(|a| lower.starts_with(a)) {
        subject.to_string()
    } else if subject.is_empty() {
        prefix.to_string()
    } else {
        format!("{prefix} {subject}")
    }
}

pub const COMPOSE_TO: &str = "compose-to";

/// A mail or announcement image, with its handle made once so the renderer can cache it.
pub struct ShownImage {
    pub handle: iced::widget::image::Handle,
    pub width: u32,
    pub height: u32,
}

impl From<mail::MailImage> for ShownImage {
    fn from(i: mail::MailImage) -> Self {
        ShownImage { handle: iced::widget::image::Handle::from_bytes(i.bytes), width: i.width, height: i.height }
    }
}

impl ShownImage {
    /// Posters and flyers go above the text; signature logos stay below it.
    pub fn is_large(&self) -> bool {
        self.width >= 400 && self.height >= 300
    }
}

/// Where a viewed PDF came from, so Download saves it where the normal button would.
#[derive(Debug, Clone)]
pub enum PdfSource {
    Cms { url: Url, title: String, folder: String },
    Mail(mail::Attachment),
}

impl PdfSource {
    pub fn title(&self) -> String {
        match self {
            PdfSource::Cms { title, .. } => title.replace('_', " "),
            PdfSource::Mail(a) => a.name.clone(),
        }
    }
}

/// An open PDF. Only pages near the visible part are drawn, so long slide
/// decks stay light; drawn pages are kept as small PNGs.
pub struct PdfView {
    /// Tells this PDF's results apart from one opened before it.
    pub id: u64,
    pub source: PdfSource,
    pub doc: Load<Arc<pdf::Document>>,
    /// The file itself, kept for Download so it isn't fetched twice.
    pub bytes: Option<Arc<Vec<u8>>>,
    /// Drawn pages and the pixel width each was drawn at.
    pub pages: HashMap<usize, (iced::widget::image::Handle, u32)>,
    pub drawing: HashSet<usize>,
    pub failed: HashSet<usize>,
    /// 1.0 fits the page to the window, up to a comfortable reading width.
    pub zoom: f32,
    pub scroll: f32,
    pub view_height: f32,
    pub saving: bool,
}

pub const PDF_GAP: f32 = 14.0;
const PDF_ZOOMS: [f32; 7] = [0.5, 0.67, 0.8, 1.0, 1.25, 1.5, 2.0];
/// Pages wider than this at 100% are hard to read across.
const PDF_FIT_MAX: f32 = 1000.0;

pub fn pdf_scroll_id() -> scrollable::Id {
    scrollable::Id::new("pdf-pages")
}

impl PdfView {
    /// Page width on screen for a given space to fit into.
    pub fn page_width(&self, available: f32) -> f32 {
        (available.min(PDF_FIT_MAX) * self.zoom).max(160.0)
    }

    /// Each page's top and height on screen, in order.
    pub fn layout(&self, width: f32) -> Vec<(f32, f32)> {
        let Load::Ready(doc) = &self.doc else { return Vec::new() };
        let mut top = 0.0;
        doc.pages
            .iter()
            .map(|&(w, h)| {
                let height = width * h / w.max(1.0);
                let slot = (top, height);
                top += height + PDF_GAP;
                slot
            })
            .collect()
    }

    /// Pages on screen, plus some room either side so scrolling doesn't show blanks.
    pub fn visible(&self, width: f32) -> Vec<usize> {
        let (from, to) = (self.scroll - self.view_height * 0.5, self.scroll + self.view_height * 1.5);
        self.layout(width).iter().enumerate().filter(|(_, (top, h))| top + h >= from && *top <= to).map(|(i, _)| i).collect()
    }

    /// The page at the top third of the view, counting from 1.
    pub fn current_page(&self, width: f32) -> usize {
        let line = self.scroll + self.view_height * 0.3;
        let slots = self.layout(width);
        slots.iter().position(|(top, h)| top + h >= line).unwrap_or(slots.len().saturating_sub(1)) + 1
    }
}

pub struct Workspace {
    pub pdf: Option<PdfView>,
    pub next_pdf_id: u64,
    /// Where downloads are saved; the app keeps it in step with Settings.
    pub downloads: PathBuf,
    /// The theme in use, for colouring parts of a text; also kept in step.
    pub theme: theme::AppTheme,
    pub client: Client,
    pub screen: Screen,
    pub sections: HashMap<Section, Url>,
    pub pages: HashMap<Section, Load<Page>>,
    /// Pages left by following a link, for the Back button.
    pub history: HashMap<Section, Vec<Page>>,
    pub cms: CmsState,
    pub mail: MailState,
    pub gpa: tools::GpaCalc,
    pub calc: tools::GradeCalc,
    pub toasts: Toasts,
    /// Parsed from the schedule and exam pages when they load.
    pub schedule: Option<academic::Schedule>,
    pub exams: Option<Vec<academic::Exam>>,
    /// Every course's grades / attendance, gathered by picking each course in turn.
    pub grades: Load<Vec<CourseGrades>>,
    /// When `grades` was fetched, and when to do it again (Unix seconds).
    pub grades_at: Option<chrono::DateTime<chrono::Local>>,
    pub grades_due: u64,
    /// Being fetched, on the Grades page or in the background.
    pub grades_fetching: bool,
    pub attendance: Load<Vec<CourseAttendance>>,
    /// (courses, staff) evaluation status.
    pub evaluations: Load<(Vec<Evaluation>, Vec<Evaluation>)>,
    /// Transcript years fetched so far, by label ("2025-2026"). The portal
    /// throttles this page, so each year is fetched once per session.
    pub transcripts: HashMap<String, academic::Transcript>,
    pub transcript_year: Option<String>,
    /// The year being fetched right now.
    pub transcript_loading: Option<String>,
    /// Cumulative GPA, which every transcript page repeats.
    pub cumulative: Option<(String, f32)>,
    /// Set once the opening year turned out empty and we stepped back a year.
    pub transcript_stepped_back: bool,
    /// A popup opened from a portal page, e.g. one notification.
    pub detail: Option<Detail>,
    pub saving_pages: bool,
    pub size: Size,
}

pub struct Detail {
    pub title: String,
    pub by: String,
    pub date: String,
    pub body: text_editor::Content,
}

impl Detail {
    /// Builds a detail view from a popup's data-* attributes. The keys are the
    /// ones GUC's notification popup uses, with generic fallbacks.
    fn from_data(data: &[(String, String)]) -> Self {
        let get = |keys: &[&str]| {
            keys.iter().find_map(|k| data.iter().find(|(dk, _)| dk == k)).map(|(_, v)| v.clone()).unwrap_or_default()
        };
        let body = get(&["body_text", "body", "content", "description"]);
        let body = if body.contains('<') { mail::html_to_text(&body) } else { body };
        Detail {
            title: get(&["subject_text", "subject", "title"]),
            by: get(&["staff_full_name", "staff", "by"]),
            date: get(&["email_time", "date", "time"]),
            body: text_editor::Content::with_text(body.trim()),
        }
    }
}

pub fn content_scroll_id() -> scrollable::Id {
    scrollable::Id::new("content")
}

fn scroll_to_top() -> Task<Message> {
    scrollable::snap_to(content_scroll_id(), scrollable::RelativeOffset::START)
}

pub enum Session {
    SignedOut(LoginForm),
    SignedIn(Box<Workspace>),
}

/// The update pop-up, shown over whatever screen is open.
pub enum UpdateDialog {
    Checking,
    UpToDate,
    Available(update::Release),
    Installing(update::Release),
    Failed { title: &'static str, message: String },
}

pub struct App {
    pub update: Option<UpdateDialog>,
    /// A problem creating the chosen downloads folder, shown where it was chosen.
    pub folder_error: Option<String>,
    /// The folder dialog is open, so its buttons wait.
    pub picking_folder: bool,
    pub settings: Settings,
    pub session: Session,
    /// Current window size; layouts adapt to it.
    pub size: Size,
    /// Mail and notifications already announced in Windows.
    pub seen: settings::Seen,
    /// A newer version the automatic check found, opened from its notification.
    pub found_update: Option<update::Release>,
}

#[derive(Debug, Clone)]
pub enum Message {
    // Sign-in
    LoginChanged(String),
    PasswordChanged(String),
    RememberToggled(bool),
    SignIn,
    SignedIn(Result<(Client, Page), String>),
    SignOut,

    Navigate(Screen),
    Refresh,
    SectionLoaded(Section, Result<Page, String>),
    DropdownPicked(Section, String, Choice),
    Follow(Section, Target),
    Back(Section),
    SavePageHtml(Section),
    OpenInBrowser(String),
    CloseToast(u64),
    /// It has finished sliding off.
    ToastGone(u64),
    OpenFolder(PathBuf),

    CmsLoaded(Result<Page, String>),
    AllCoursesLoaded(Result<Vec<academic::CmsCourse>, String>),
    OpenCourse(String, Url),
    CourseLoaded(Result<Page, String>),
    CloseCourse,
    CmsFilter(String),
    CmsKind(Option<String>),
    /// Whose grades, in case someone else has signed in since.
    GradesLoaded(String, Result<Vec<CourseGrades>, String>),
    /// Time to see whether grades are due to be fetched again.
    CheckGrades,
    TranscriptYear(String),
    TranscriptLoaded(String, Result<Page, String>),
    AttendanceLoaded(Result<Vec<CourseAttendance>, String>),
    EvaluationsLoaded(Result<(Vec<Evaluation>, Vec<Evaluation>), String>),
    /// A CMS item: its URL and the title shown for it.
    OpenLink(Url, String),
    /// These three name the toast that said they were under way.
    Downloaded(u64, Result<PathBuf, String>),

    ViewPdf(PdfSource),
    PdfLoaded(u64, Result<(Arc<pdf::Document>, Arc<Vec<u8>>), String>),
    PdfDrawn(u64, usize, u32, Result<Vec<u8>, String>),
    PdfScrolled(f32, f32),
    /// -1 zooms out a step, 1 zooms in, 0 fits the window.
    PdfZoom(i32),
    PdfSave,
    PdfSaved(Result<PathBuf, String>),
    ClosePdf,
    MailFolder(Folder),
    MailPage(u32),
    MailQuery(String),
    MailSearch,
    MailClearSearch,
    MailLoaded(Result<(Vec<mail::Summary>, u32), String>),
    MailOpen(String),
    MailMessage(Result<mail::Message, String>),
    MailImages(String, Vec<mail::MailImage>, usize),
    SaveAttachment(mail::Attachment),
    AttachmentSaved(u64, Result<PathBuf, String>),
    MailBody(text_editor::Action),
    AnnouncementImage(Url, Option<mail::MailImage>),
    AnnouncementLink(Url),
    ToggleAnnouncement,
    ComposeStart(mail::Compose),
    ComposeResume,
    ComposeTo(String),
    ComposeCc(String),
    ComposeShowCc,
    ComposeSubject(String),
    ComposeBody(text_editor::Action),
    ComposeAttach,
    ComposeAttached(Result<Vec<mail::OutFile>, String>),
    ComposeRemove(usize),
    ComposeSend,
    ComposeSent(Result<(), String>),
    ComposeDiscard,
    DetailBody(text_editor::Action),
    CloseDetail,

    Gpa(tools::GpaMsg),
    GpaFromTranscript,
    Calc(tools::CalcMsg),
    SaveDiagnostics,
    DiagnosticsSaved(u64, Result<(usize, PathBuf), String>),

    ThemePicked(theme::AppTheme),
    CheckForUpdates,
    UpdateChecked(Result<Option<update::Release>, String>),
    InstallUpdate,
    UpdateInstalled(Result<PathBuf, String>),
    CloseUpdateDialog,
    /// Keeps the suggested downloads folder on first start.
    UseDownloadFolder(PathBuf),
    ChooseDownloadFolder,
    DownloadFolderPicked(Option<Result<PathBuf, String>>),
    OpenDownloadFolder,
    /// Advances the loading animation.
    Tick,
    Resized(Size),
    /// The window's close button: hide it and keep running in the tray.
    HideWindow(window::Id),
    Desktop(desktop::Wake),
    StartOnBootToggled(bool),
    NotificationsToggled(bool),
    AutoUpdateToggled(bool),
    /// Time to see whether an automatic update check is due.
    AutoCheckUpdates,
    AutoUpdateChecked(Result<Option<update::Release>, String>),
    /// Time to check for new mail and portal notifications.
    Poll,
    /// (notifications, inbox), each None when it couldn't be fetched.
    Polled(Option<Vec<(String, String, String)>>, Option<Vec<mail::Summary>>),
}

impl App {
    fn new() -> (Self, Task<Message>) {
        let settings = Settings::load();
        // Rewritten on every start, so the entry follows the exe if it moves.
        desktop::set_start_on_boot(settings.start_on_boot);
        let (form, task) = match creds::load() {
            Some((login, password)) => {
                let form = LoginForm { login: login.clone(), password: password.clone(), remember: true, busy: true, error: None };
                (form, sign_in(login, password))
            }
            None => (LoginForm { remember: true, ..Default::default() }, Task::none()),
        };
        let app = App {
            settings,
            session: Session::SignedOut(form),
            size: initial_size(),
            folder_error: None,
            picking_folder: false,
            update: None,
            seen: settings::Seen::load(),
            found_update: None,
        };
        let first_check = Task::perform(tokio::time::sleep(FIRST_UPDATE_CHECK), |_| Message::AutoCheckUpdates);
        (app, Task::batch([task, first_check]))
    }

    /// Brings the window back from the tray, minimised or not.
    fn show_window() -> Task<Message> {
        window::get_oldest().and_then(|id| {
            Task::batch([window::change_mode(id, window::Mode::Windowed), window::minimize(id, false), window::gain_focus(id)])
        })
    }

    /// Turns newly seen mail and notifications into Windows notifications.
    fn announce(&mut self, notes: Option<Vec<(String, String, String)>>, inbox: Option<Vec<mail::Summary>>) {
        let mut toasts = Vec::new();
        if let Some(notes) = notes {
            let fresh: Vec<_> = notes.into_iter().filter(|(key, ..)| !self.seen.notifications.contains(key)).collect();
            self.seen.notifications.extend(fresh.iter().map(|(key, ..)| key.clone()));
            if self.seen.notifications_primed {
                toasts.extend(summarise(
                    fresh.into_iter().map(|(_, headline, details)| (headline, details, desktop::Target::Notifications)).collect(),
                    |n| (format!("{n} new portal notifications"), "Open GUC Station to read them.".into(), desktop::Target::Notifications),
                ));
            }
            self.seen.notifications_primed = true;
        }
        if let Some(inbox) = inbox {
            let fresh: Vec<_> = inbox.into_iter().filter(|m| !self.seen.mail.contains(&m.id)).collect();
            self.seen.mail.extend(fresh.iter().map(|m| m.id.clone()));
            if self.seen.mail_primed {
                toasts.extend(summarise(
                    fresh
                        .into_iter()
                        .filter(|m| !m.is_read)
                        .map(|m| (m.from, if m.subject.is_empty() { "(no subject)".into() } else { m.subject }, desktop::Target::Mail(m.id)))
                        .collect(),
                    |n| (format!("{n} new emails"), "Open GUC Station to read them.".into(), desktop::Target::Mail(String::new())),
                ));
            }
            self.seen.mail_primed = true;
        }
        self.seen.save();
        if self.settings.notifications {
            desktop::notify(toasts);
        }
    }

    /// Tells you about grades that weren't there last time.
    fn announce_grades(&mut self, grades: &[CourseGrades], username: &str) {
        let news = self.seen.note_grades(username, grades);
        self.seen.save();
        if self.settings.notifications {
            desktop::notify(grade_toasts(news));
        }
    }

    fn theme(&self) -> Theme {
        self.settings.theme.build()
    }

    /// Ticks only while something is loading, so an idle app doesn't redraw.
    fn subscription(&self) -> Subscription<Message> {
        let busy = match &self.session {
            Session::SignedOut(form) => form.busy,
            Session::SignedIn(ws) => ws.is_busy(),
        } || matches!(self.update, Some(UpdateDialog::Checking | UpdateDialog::Installing(_)));
        let mut subs = vec![
            window::resize_events().map(|(_, size)| Message::Resized(size)),
            window::close_requests().map(Message::HideWindow),
            Subscription::run(desktop::events).map(Message::Desktop),
        ];
        if busy {
            subs.push(iced::time::every(std::time::Duration::from_millis(views::LOADER_FRAME_MS)).map(|_| Message::Tick));
        }
        if self.settings.notifications && matches!(self.session, Session::SignedIn(_)) {
            subs.push(iced::time::every(POLL_EVERY).map(|_| Message::Poll));
        }
        if matches!(self.session, Session::SignedIn(_)) {
            subs.push(iced::time::every(GRADES_TICK).map(|_| Message::CheckGrades));
        }
        if self.settings.auto_update_check {
            subs.push(iced::time::every(UPDATE_TICK).map(|_| Message::AutoCheckUpdates));
        }
        Subscription::batch(subs)
    }

    fn view(&self) -> iced::Element<'_, Message> {
        views::root(self)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => {
                views::advance_loader();
                return Task::none();
            }
            Message::Resized(size) => {
                self.size = size;
                if let Session::SignedIn(ws) = &mut self.session {
                    ws.size = size;
                }
                return Task::none();
            }
            Message::ThemePicked(choice) => {
                self.settings.theme = choice;
                self.settings.save();
                if let Session::SignedIn(ws) = &mut self.session {
                    ws.theme = choice;
                }
                return Task::none();
            }
            Message::HideWindow(id) => return window::change_mode(id, window::Mode::Hidden),
            Message::Desktop(desktop::Wake::Quit) => return iced::exit(),
            Message::Desktop(desktop::Wake::Show) => {
                desktop::acknowledge_show();
                return Self::show_window();
            }
            Message::Desktop(desktop::Wake::Open(target)) => {
                let show = Self::show_window();
                if let desktop::Target::Update = target {
                    return match self.found_update.clone() {
                        Some(release) if self.update.is_none() => {
                            self.update = Some(UpdateDialog::Available(release));
                            show
                        }
                        Some(_) => show,
                        None => Task::batch([show, self.update(Message::CheckForUpdates)]),
                    };
                }
                let Session::SignedIn(ws) = &mut self.session else { return show };
                let open = match target {
                    desktop::Target::Notifications => {
                        let go = ws.open(Screen::Section(Section::Notifications));
                        Task::batch([go, ws.load_section(Section::Notifications, true)])
                    }
                    // Already fetched: that's where the notification came from.
                    desktop::Target::Grades => ws.open(Screen::Section(Section::Grades)),
                    desktop::Target::Mail(id) => {
                        let go = ws.open(Screen::Mail);
                        let mut tasks = vec![go, ws.load_mail(true)];
                        if !id.is_empty() {
                            tasks.push(ws.update(Message::MailOpen(id)));
                        }
                        Task::batch(tasks)
                    }
                    desktop::Target::Update => Task::none(),
                };
                return Task::batch([show, open]);
            }
            Message::StartOnBootToggled(on) => {
                self.settings.start_on_boot = on;
                self.settings.save();
                desktop::set_start_on_boot(on);
                return Task::none();
            }
            Message::NotificationsToggled(on) => {
                self.settings.notifications = on;
                self.settings.save();
                return Task::none();
            }
            Message::AutoUpdateToggled(on) => {
                self.settings.auto_update_check = on;
                self.settings.save();
                return Task::none();
            }
            Message::AutoCheckUpdates => {
                let busy = matches!(self.update, Some(UpdateDialog::Checking | UpdateDialog::Installing(_)));
                let now = settings::unix_now();
                if !self.settings.auto_update_check || busy || !self.seen.update_check_due(now) {
                    return Task::none();
                }
                self.seen.update_checked_at = now;
                self.seen.save();
                return Task::perform(update::check(), Message::AutoUpdateChecked);
            }
            Message::AutoUpdateChecked(r) => {
                // A failed background check stays quiet; the button in Settings reports errors.
                if let Ok(Some(release)) = r {
                    let version = release.version.to_string();
                    if self.seen.update_announced.as_deref() != Some(version.as_str()) {
                        self.seen.update_announced = Some(version.clone());
                        self.seen.save();
                        desktop::notify(vec![(
                            format!("GUC Station {version} is available"),
                            "Click to see what's new and update.".into(),
                            desktop::Target::Update,
                        )]);
                    }
                    self.found_update = Some(release);
                }
                return Task::none();
            }
            Message::Poll => {
                return match &self.session {
                    Session::SignedIn(ws) => poll(ws.client.clone(), ws.sections[&Section::Notifications].clone()),
                    Session::SignedOut(_) => Task::none(),
                };
            }
            Message::Polled(notes, inbox) => {
                self.announce(notes, inbox);
                return Task::none();
            }
            Message::CheckForUpdates => {
                if !matches!(self.update, Some(UpdateDialog::Checking | UpdateDialog::Installing(_))) {
                    self.update = Some(UpdateDialog::Checking);
                    return Task::perform(update::check(), Message::UpdateChecked);
                }
                return Task::none();
            }
            Message::UpdateChecked(r) => {
                // Closed while checking: the answer isn't wanted any more.
                if matches!(self.update, Some(UpdateDialog::Checking)) {
                    self.update = Some(match r {
                        Ok(Some(release)) => UpdateDialog::Available(release),
                        Ok(None) => UpdateDialog::UpToDate,
                        Err(message) => UpdateDialog::Failed { title: "Couldn't check for updates", message },
                    });
                }
                return Task::none();
            }
            Message::InstallUpdate => {
                if let Some(UpdateDialog::Available(release)) = self.update.take() {
                    self.update = Some(UpdateDialog::Installing(release.clone()));
                    return Task::perform(update::update(release), Message::UpdateInstalled);
                }
                return Task::none();
            }
            Message::UpdateInstalled(r) => {
                let started = r.and_then(|exe| {
                    std::process::Command::new(&exe)
                        .spawn()
                        .map_err(|e| format!("The update is installed, but the app couldn't restart itself ({e}). Close it and open it again."))
                });
                match started {
                    Ok(_) => return iced::exit(),
                    Err(message) => self.update = Some(UpdateDialog::Failed { title: "Couldn't update", message }),
                }
                return Task::none();
            }
            Message::CloseUpdateDialog => {
                // An update in progress finishes first; closing mid-swap would leave things half done.
                if !matches!(self.update, Some(UpdateDialog::Installing(_))) {
                    self.update = None;
                }
                return Task::none();
            }
            Message::UseDownloadFolder(dir) => {
                self.picking_folder = true;
                return Task::perform(tools::create_download_folder(dir), |r| Message::DownloadFolderPicked(Some(r)));
            }
            Message::ChooseDownloadFolder => {
                if self.picking_folder {
                    return Task::none();
                }
                self.picking_folder = true;
                return Task::perform(tools::pick_download_folder(self.settings.downloads()), Message::DownloadFolderPicked);
            }
            Message::DownloadFolderPicked(r) => {
                self.picking_folder = false;
                match r {
                    None => {}
                    Some(Err(e)) => self.folder_error = Some(e),
                    Some(Ok(dir)) => {
                        let changed = self.settings.download_dir.is_some();
                        self.folder_error = None;
                        self.settings.download_dir = Some(dir.clone());
                        self.settings.save();
                        if let Session::SignedIn(ws) = &mut self.session {
                            if changed {
                                ws.toasts.show(Toast::done("Downloads folder changed", format!("New files go to {}. Ones saved before stay where they are.", dir.display())));
                            }
                            ws.downloads = dir;
                        }
                    }
                }
                return Task::none();
            }
            Message::OpenDownloadFolder => {
                let dir = self.settings.downloads();
                let _ = std::fs::create_dir_all(&dir);
                let _ = opener::open(&dir);
                return Task::none();
            }
            Message::OpenInBrowser(url) => {
                // mailto: and friends go to their own handler, not the browser.
                let _ = if url.starts_with("http") { opener::open_browser(url) } else { opener::open(url) };
                return Task::none();
            }
            Message::GradesLoaded(ref username, Ok(ref grades)) => {
                if matches!(&self.session, Session::SignedIn(ws) if ws.client.0.username() == username) {
                    self.announce_grades(grades, username);
                }
            }
            _ => {}
        }

        match &mut self.session {
            Session::SignedOut(form) => match message {
                Message::LoginChanged(v) => form.login = v,
                Message::PasswordChanged(v) => form.password = v,
                Message::RememberToggled(v) => form.remember = v,
                Message::SignIn if !form.busy && !form.login.trim().is_empty() && !form.password.is_empty() => {
                    form.busy = true;
                    form.error = None;
                    return sign_in(form.login.clone(), form.password.clone());
                }
                Message::SignedIn(Ok((client, home))) => {
                    if form.remember {
                        let _ = creds::save(&form.login, &form.password);
                    }
                    let mut ws = Workspace::new(client, &home, self.size, self.settings.downloads(), self.settings.theme);
                    let task = ws.open(Screen::Home);
                    // The first check right away, so mail that came while the PC was off is announced.
                    let check = if self.settings.notifications {
                        poll(ws.client.clone(), ws.sections[&Section::Notifications].clone())
                    } else {
                        Task::none()
                    };
                    self.session = Session::SignedIn(Box::new(ws));
                    return Task::batch([task, check]);
                }
                Message::SignedIn(Err(e)) => {
                    form.busy = false;
                    form.error = Some(e);
                    form.password.clear();
                }
                _ => {}
            },
            Session::SignedIn(ws) => {
                if let Message::SignOut = message {
                    creds::forget();
                    self.session = Session::SignedOut(LoginForm { remember: true, ..Default::default() });
                    return Task::none();
                }
                return ws.update(message);
            }
        }
        Task::none()
    }
}

impl Workspace {
    fn new(client: Client, home: &Page, size: Size, downloads: PathBuf, theme: theme::AppTheme) -> Self {
        Workspace {
            pdf: None,
            next_pdf_id: 0,
            downloads,
            theme,
            client,
            screen: Screen::Home,
            sections: portal::discover(Some(home)),
            pages: HashMap::new(),
            history: HashMap::new(),
            cms: CmsState { home: Load::Idle, courses: Vec::new(), all: Load::Idle, course: None, weeks: Vec::new(), announcement: Vec::new(), images: HashMap::new(), announcement_open: false, filter: String::new(), kind: None },
            mail: MailState { folder: Folder::Inbox, offset: 0, list: Load::Idle, open_id: None, open: Load::Idle, body: text_editor::Content::new(), images: Load::Idle, images_failed: 0, query: String::new(), active_query: String::new(), draft: None, composing: false },
            gpa: tools::GpaCalc::default(),
            calc: tools::GradeCalc::default(),
            toasts: Toasts::default(),
            schedule: None,
            exams: None,
            grades: Load::Idle,
            grades_at: None,
            grades_due: settings::unix_now() + GRADES_FIRST,
            grades_fetching: false,
            attendance: Load::Idle,
            evaluations: Load::Idle,
            transcripts: HashMap::new(),
            transcript_year: None,
            transcript_loading: None,
            cumulative: None,
            transcript_stepped_back: false,
            detail: None,
            saving_pages: false,
            size,
        }
    }

    /// Starts a message to a "mailto:" address, unless there's a draft it would replace.
    fn write_to(&mut self, mailto: &Url) -> Task<Message> {
        let go = self.open(Screen::Mail);
        if self.mail.draft.as_ref().is_some_and(Draft::has_content) {
            return Task::batch([go, self.update(Message::ComposeStart(mail::Compose::New))]);
        }
        let mut draft = Draft::new(mail::Compose::New, None, self.client.0.username());
        draft.to = percent_encoding::percent_decode_str(mailto.path()).decode_utf8_lossy().into_owned();
        if let Some((_, subject)) = mailto.query_pairs().find(|(name, _)| name.eq_ignore_ascii_case("subject")) {
            draft.subject = subject.into_owned();
        }
        self.mail.draft = Some(draft);
        self.mail.composing = true;
        go
    }

    /// Width available to a page's content.
    pub fn content_width(&self) -> f32 {
        self.size.width - views::SIDEBAR_WIDTH - views::PAGE_PADDING_X * 2.0 - views::SCROLLBAR_ROOM
    }

    /// How many columns of at least `min_width` fit on the page.
    pub fn columns(&self, min_width: f32) -> usize {
        (((self.content_width() + views::COLUMN_GAP) / (min_width + views::COLUMN_GAP)) as usize).max(1)
    }

    fn is_busy(&self) -> bool {
        self.pages.values().any(Load::is_loading)
            || self.grades.is_loading()
            || self.attendance.is_loading()
            || self.evaluations.is_loading()
            || self.cms.home.is_loading()
            || self.cms.all.is_loading()
            || self.cms.course.as_ref().is_some_and(|(_, load)| load.is_loading())
            || self.mail.list.is_loading()
            || self.mail.open.is_loading()
            || self.mail.images.is_loading()
            || self.mail.draft.as_ref().is_some_and(|d| d.sending)
            || self.transcript_loading.is_some()
            || self.toasts.is_busy()
    }

    pub fn page(&self, s: Section) -> &Load<Page> {
        static IDLE: Load<Page> = Load::Idle;
        self.pages.get(&s).unwrap_or(&IDLE)
    }

    /// Switches screen and starts whatever loads it needs that haven't run yet.
    fn open(&mut self, screen: Screen) -> Task<Message> {
        // Home shares this list, so a search can't outlive the mail page.
        if screen != Screen::Mail && !self.mail.active_query.is_empty() {
            self.mail.query.clear();
            self.mail.active_query.clear();
            self.mail.offset = 0;
            self.mail.list = Load::Idle;
        }
        self.screen = screen;
        self.detail = None;
        self.pdf = None;
        let load = match screen {
            Screen::Home => Task::batch([
                self.load_section(Section::Notifications, false),
                self.load_section(Section::Schedule, false),
                self.load_section(Section::Exams, false),
                self.load_mail(false),
            ]),
            Screen::Section(Section::Grades) => self.load_grades(false),
            Screen::Section(Section::Attendance) => self.load_attendance(false),
            Screen::Section(Section::CourseEvaluation | Section::StaffEvaluation) => self.load_evaluations(false),
            Screen::Section(s) => self.load_section(s, false),
            Screen::Cms => self.load_cms(false),
            Screen::Mail => self.load_mail(false),
            Screen::Gpa => self.load_section(Section::Transcript, false),
            // Grades load in the background so the calculator can fill a course in.
            Screen::GradeCalc => self.load_grades(false),
            Screen::Settings => Task::none(),
        };
        Task::batch([load, scroll_to_top()])
    }

    fn load_section(&mut self, s: Section, force: bool) -> Task<Message> {
        if !force && !matches!(self.page(s), Load::Idle | Load::Failed(_)) {
            return Task::none();
        }
        self.pages.insert(s, Load::Loading);
        let client = self.client.clone();
        let url = self.sections[&s].to_string();
        Task::perform(async move { page::fetch(&client.0, &url).await.map_err(|e| e.to_string()) }, move |r| {
            Message::SectionLoaded(s, r)
        })
    }

    fn load_grades(&mut self, force: bool) -> Task<Message> {
        if !force && !matches!(self.grades, Load::Idle | Load::Failed(_)) {
            return Task::none();
        }
        self.grades = Load::Loading;
        self.fetch_grades()
    }

    /// Doesn't touch what's on screen until the answer is here.
    fn fetch_grades(&mut self) -> Task<Message> {
        if self.grades_fetching {
            return Task::none();
        }
        self.grades_fetching = true;
        let (client, url) = (self.client.clone(), self.sections[&Section::Grades].to_string());
        let username = client.0.username().to_string();
        Task::perform(async move { academic::all_grades(&client.0, &url).await.map_err(|e| e.to_string()) }, move |r| Message::GradesLoaded(username.clone(), r))
    }

    fn grades_loaded(&mut self, r: Result<Vec<CourseGrades>, String>, now: u64) {
        self.grades_fetching = false;
        self.grades_due = now + if r.is_ok() { GRADES_EVERY } else { GRADES_RETRY };
        // A background check that went wrong leaves the grades from before.
        let kept = !self.grades.is_loading() && self.grades.ready().is_some_and(|old| !old.is_empty());
        if kept && r.as_ref().map_or(true, Vec::is_empty) {
            return;
        }
        if r.is_ok() {
            self.grades_at = Some(chrono::Local::now());
        }
        self.grades = r.into();
    }

    fn load_attendance(&mut self, force: bool) -> Task<Message> {
        if !force && !matches!(self.attendance, Load::Idle | Load::Failed(_)) {
            return Task::none();
        }
        self.attendance = Load::Loading;
        let (client, url) = (self.client.clone(), self.sections[&Section::Attendance].to_string());
        Task::perform(
            async move { academic::all_attendance(&client.0, &url).await.map_err(|e| e.to_string()) },
            Message::AttendanceLoaded,
        )
    }

    fn load_evaluations(&mut self, force: bool) -> Task<Message> {
        if !force && !matches!(self.evaluations, Load::Idle | Load::Failed(_)) {
            return Task::none();
        }
        self.evaluations = Load::Loading;
        let client = self.client.clone();
        let courses = self.sections[&Section::CourseEvaluation].to_string();
        let staff = self.sections[&Section::StaffEvaluation].to_string();
        Task::perform(
            async move {
                let c = academic::evaluation_status(&client.0, &courses).await.map_err(|e| e.to_string())?;
                let s = academic::evaluation_status(&client.0, &staff).await.map_err(|e| e.to_string())?;
                Ok((c, s))
            },
            Message::EvaluationsLoaded,
        )
    }

    /// Shows a transcript year, fetching it unless it is already cached.
    fn select_year(&mut self, label: String) -> Task<Message> {
        if self.transcripts.contains_key(&label) {
            self.transcript_year = Some(label);
            return Task::none();
        }
        let Some(base) = self.page(Section::Transcript).ready().cloned() else { return Task::none() };
        let Some((name, value)) = base.dropdowns.first().and_then(|d| {
            d.choices.iter().find(|c| c.label == label).map(|c| (d.name.clone(), c.value.clone()))
        }) else {
            return Task::none();
        };
        self.transcript_loading = Some(label.clone());
        let client = self.client.clone();
        Task::perform(
            async move { base.post_back(&client.0, &name, &[(name.clone(), value)]).await.map_err(|e| e.to_string()) },
            move |r| Message::TranscriptLoaded(label.clone(), r),
        )
    }

    /// Labels of the transcript's study years, newest first.
    pub fn transcript_years(&self) -> Vec<String> {
        self.page(Section::Transcript)
            .ready()
            .and_then(|p| p.dropdowns.first())
            .map(|d| d.choices.iter().filter(|c| !c.value.is_empty()).map(|c| c.label.clone()).collect())
            .unwrap_or_default()
    }

    fn load_cms(&mut self, force: bool) -> Task<Message> {
        if !force && !matches!(self.cms.home, Load::Idle | Load::Failed(_)) {
            return Task::none();
        }
        self.cms.home = Load::Loading;
        self.cms.all = Load::Loading;
        let (home, all) = (self.client.clone(), self.client.clone());
        Task::batch([
            Task::perform(async move { page::fetch(&home.0, portal::CMS_HOME).await.map_err(|e| e.to_string()) }, Message::CmsLoaded),
            Task::perform(
                async move { page::fetch(&all.0, portal::CMS_ALL_COURSES).await.map(|p| academic::cms_all_courses(&p)).map_err(|e| e.to_string()) },
                Message::AllCoursesLoaded,
            ),
        ])
    }

    /// Changes to the open draft. Nothing changes while it's being sent.
    fn edit_draft(&mut self, message: Message) -> Task<Message> {
        let Some(d) = &mut self.mail.draft else { return Task::none() };
        if d.sending {
            if let Message::ComposeBody(action) = message
                && !action.is_edit()
            {
                d.body.perform(action);
            }
            return Task::none();
        }
        if !matches!(message, Message::ComposeDiscard) {
            d.confirm_discard = false;
        }
        match message {
            Message::ComposeTo(v) => d.to = v,
            Message::ComposeCc(v) => d.cc = v,
            Message::ComposeShowCc => d.show_cc = true,
            Message::ComposeSubject(v) => d.subject = v,
            Message::ComposeBody(action) => d.body.perform(action),
            Message::ComposeRemove(i) => {
                if i < d.attachments.len() {
                    d.attachments.remove(i);
                }
            }
            Message::ComposeAttach => return Task::perform(tools::pick_attachments(), Message::ComposeAttached),
            Message::ComposeDiscard => {
                if d.confirm_discard || !d.has_content() {
                    self.mail.draft = None;
                    self.mail.composing = false;
                } else {
                    d.confirm_discard = true;
                }
            }
            Message::ComposeSend => {
                let recipients = mail::parse_addresses(&d.to).and_then(|to| Ok((to, mail::parse_addresses(&d.cc)?)));
                let (to, cc) = match recipients {
                    Ok((to, cc)) if to.is_empty() && cc.is_empty() => {
                        d.error = Some("Add who the message is to.".into());
                        return Task::none();
                    }
                    Ok(r) => r,
                    Err(e) => {
                        d.error = Some(e);
                        return Task::none();
                    }
                };
                d.error = None;
                d.sending = true;
                let out = mail::Outgoing {
                    kind: d.kind,
                    original: d.original.clone(),
                    to,
                    cc,
                    subject: d.subject.trim().to_string(),
                    body: d.body.text(),
                    attachments: d.attachments.clone(),
                };
                let client = self.client.clone();
                return Task::perform(async move { mail::send(&client.0, &out).await.map_err(|e| e.to_string()) }, Message::ComposeSent);
            }
            _ => {}
        }
        Task::none()
    }

    /// Space the PDF's pages fit into: the page area minus its padding.
    pub fn pdf_area(&self) -> f32 {
        (self.content_width() - 24.0).max(200.0)
    }

    /// Starts drawing the visible pages that aren't drawn sharp enough yet.
    fn draw_pdf_pages(&mut self) -> Task<Message> {
        let area = self.pdf_area();
        let Some(v) = &mut self.pdf else { return Task::none() };
        let Load::Ready(doc) = &v.doc else { return Task::none() };
        let width = v.page_width(area);
        // Drawn at 1.5x for sharp text on scaled displays.
        let pixels = (width * 1.5).clamp(400.0, 3000.0).round() as u32;
        let mut tasks = Vec::new();
        for page in v.visible(width) {
            let sharp = v.pages.get(&page).is_some_and(|(_, drawn)| *drawn as f32 >= pixels as f32 * 0.8);
            if sharp || v.drawing.contains(&page) || v.failed.contains(&page) {
                continue;
            }
            v.drawing.insert(page);
            let (doc, id) = (doc.clone(), v.id);
            tasks.push(Task::perform(
                async move { tokio::task::spawn_blocking(move || pdf::render(&doc, page, pixels)).await.unwrap_or_else(|e| Err(e.to_string())) },
                move |r| Message::PdfDrawn(id, page, pixels, r),
            ));
        }
        Task::batch(tasks)
    }

    fn load_mail(&mut self, force: bool) -> Task<Message> {
        if !force && !matches!(self.mail.list, Load::Idle | Load::Failed(_)) {
            return Task::none();
        }
        self.mail.list = Load::Loading;
        let (client, folder, offset, query) = (self.client.clone(), self.mail.folder, self.mail.offset, self.mail.active_query.clone());
        Task::perform(
            async move { mail::list(&client.0, folder, &query, offset, MAIL_PAGE_SIZE).await.map_err(|e| e.to_string()) },
            Message::MailLoaded,
        )
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Navigate(screen) => return self.open(screen),
            Message::Refresh => {
                return match self.screen {
                    Screen::Home => Task::batch([
                        self.load_section(Section::Notifications, true),
                        self.load_section(Section::Schedule, true),
                        self.load_section(Section::Exams, true),
                        self.load_mail(true),
                    ]),
                    Screen::Section(Section::Grades) => self.load_grades(true),
                    Screen::Section(Section::Attendance) => self.load_attendance(true),
                    Screen::Section(Section::CourseEvaluation | Section::StaffEvaluation) => self.load_evaluations(true),
                    Screen::Section(Section::Transcript) if self.transcript_year.is_some() => {
                        let year = self.transcript_year.clone().unwrap();
                        self.transcripts.remove(&year);
                        self.select_year(year)
                    }
                    Screen::Section(s) => {
                        self.history.remove(&s);
                        self.load_section(s, true)
                    }
                    Screen::Cms => match self.cms.course.clone() {
                        Some((title, Load::Ready(p))) => self.update(Message::OpenCourse(title, p.url)),
                        _ => self.load_cms(true),
                    },
                    Screen::Mail => self.load_mail(true),
                    Screen::Gpa => self.load_section(Section::Transcript, true),
                    _ => Task::none(),
                };
            }
            Message::SectionLoaded(s, r) => {
                if let Ok(p) = &r {
                    match s {
                        Section::Schedule => self.schedule = Some(academic::schedule(p)),
                        Section::Exams => self.exams = Some(academic::exams(p)),
                        _ => {}
                    }
                }
                let first_transcript = s == Section::Transcript && r.is_ok() && self.transcript_year.is_none() && self.transcript_loading.is_none();
                if let (Section::Transcript, Ok(p)) = (s, &r) {
                    self.cumulative = academic::transcript(p).cumulative.or(self.cumulative.take());
                }
                self.pages.insert(s, r.into());
                // Open on the current study year.
                if first_transcript {
                    return self.select_year(academic::study_year(chrono::Local::now().date_naive()));
                }
            }
            Message::TranscriptYear(label) => return self.select_year(label),
            Message::TranscriptLoaded(label, r) => {
                self.transcript_loading = None;
                match r {
                    Ok(p) => {
                        let t = academic::transcript(&p);
                        if t.cumulative.is_some() {
                            self.cumulative = t.cumulative.clone();
                        }
                        let empty = t.seasons.is_empty();
                        self.transcripts.insert(label.clone(), t);
                        self.transcript_year = Some(label.clone());
                        // The running year has no grades until it ends: show the last one that does.
                        if empty && !self.transcript_stepped_back {
                            self.transcript_stepped_back = true;
                            let years = self.transcript_years();
                            if let Some(prev) = years.iter().position(|y| *y == label).and_then(|i| years.get(i + 1)).cloned() {
                                return self.select_year(prev);
                            }
                        }
                    }
                    Err(e) => {
                        self.toasts.show(Toast::failed(format!("Couldn't load the {label} transcript"), e));
                    }
                }
            }
            Message::GradesLoaded(username, r) => {
                if username == self.client.0.username() {
                    self.grades_loaded(r, settings::unix_now());
                }
            }
            Message::CheckGrades => {
                if grades_are_due(self.grades_due, settings::unix_now()) {
                    return self.fetch_grades();
                }
            }
            Message::AttendanceLoaded(r) => self.attendance = r.into(),
            Message::EvaluationsLoaded(r) => self.evaluations = r.into(),
            Message::CmsKind(k) => self.cms.kind = k,
            Message::Follow(s, Target::Inline(data)) => {
                self.screen = Screen::Section(s);
                self.detail = Some(Detail::from_data(&data));
                return scroll_to_top();
            }
            Message::DetailBody(action) => {
                if let Some(d) = &mut self.detail {
                    if !action.is_edit() {
                        d.body.perform(action);
                    }
                }
            }
            Message::CloseDetail => self.detail = None,
            Message::Follow(s, target) => {
                if let Target::Href(url) = &target {
                    if url.host_str() != Some("apps.guc.edu.eg") {
                        let _ = opener::open_browser(url.as_str());
                        return Task::none();
                    }
                }
                let Some(current) = self.page(s).ready().cloned() else { return Task::none() };
                self.history.entry(s).or_default().push(current.clone());
                self.pages.insert(s, Load::Loading);
                self.screen = Screen::Section(s);
                let client = self.client.clone();
                return Task::perform(
                    async move { current.follow(&client.0, &target).await.map_err(|e| e.to_string()) },
                    move |r| Message::SectionLoaded(s, r),
                );
            }
            Message::Back(s) => {
                if let Some(prev) = self.history.get_mut(&s).and_then(Vec::pop) {
                    self.pages.insert(s, Load::Ready(prev));
                }
            }
            Message::DropdownPicked(s, name, choice) => {
                let Some(current) = self.page(s).ready().cloned() else { return Task::none() };
                self.pages.insert(s, Load::Loading);
                let client = self.client.clone();
                return Task::perform(
                    async move {
                        current.post_back(&client.0, &name, &[(name.clone(), choice.value)]).await.map_err(|e| e.to_string())
                    },
                    move |r| Message::SectionLoaded(s, r),
                );
            }
            Message::SavePageHtml(s) => {
                if let Some(p) = self.page(s).ready() {
                    let toast = match settings::save_page(&format!("{s:?}"), &p.html) {
                        Ok(path) => Toast::saved(&path),
                        Err(e) => Toast::failed("Couldn't save the page", e.to_string()),
                    };
                    self.toasts.show(toast);
                }
            }
            Message::CloseToast(id) => self.toasts.close(id),
            Message::ToastGone(id) => self.toasts.gone(id),
            Message::OpenFolder(folder) => {
                let _ = opener::open(folder);
            }

            Message::CmsLoaded(r) => {
                if let Ok(p) = &r {
                    self.cms.courses = academic::cms_courses(p);
                }
                self.cms.home = r.into();
            }
            Message::AllCoursesLoaded(r) => self.cms.all = r.into(),
            Message::OpenCourse(title, url) => {
                self.cms.course = Some((title, Load::Loading));
                self.cms.filter.clear();
                self.cms.kind = None;
                self.cms.weeks.clear();
                self.cms.announcement.clear();
                self.cms.images.clear();
                self.cms.announcement_open = false;
                let client = self.client.clone();
                return Task::perform(
                    async move { page::fetch(&client.0, url.as_str()).await.map_err(|e| e.to_string()) },
                    Message::CourseLoaded,
                );
            }
            Message::CourseLoaded(r) => {
                let mut task = Task::none();
                if let Ok(p) = &r {
                    self.cms.weeks = academic::cms_weeks(p);
                    self.cms.announcement = announcement::read(p);
                    let images: Vec<Url> = announcement::images(&self.cms.announcement).into_iter().filter(announcement::can_load).collect();
                    self.cms.images = images.iter().map(|url| (url.clone(), Load::Loading)).collect();
                    task = Task::batch(images.into_iter().map(|url| {
                        let client = self.client.clone();
                        Task::perform(async move { (announcement::image(&client.0, &url).await, url) }, |(image, url)| Message::AnnouncementImage(url, image))
                    }));
                }
                if let Some((_, load)) = &mut self.cms.course {
                    *load = r.into();
                }
                return task;
            }
            Message::AnnouncementImage(url, image) => {
                // Gone if another course was opened meanwhile.
                if let Some(load) = self.cms.images.get_mut(&url) {
                    *load = image.map(ShownImage::from).ok_or_else(String::new).into();
                }
            }
            Message::ToggleAnnouncement => self.cms.announcement_open = !self.cms.announcement_open,
            Message::AnnouncementLink(url) => {
                if url.scheme() == "mailto" {
                    return self.write_to(&url);
                }
                // Files on the CMS need your sign-in, which the browser may not have.
                if guc::client::check_host(&url).is_err() || !tools::is_file_link(&url) {
                    let _ = opener::open_browser(url.as_str());
                    return Task::none();
                }
                let title = tools::file_name(&url);
                if tools::is_pdf_name(url.path()) {
                    let folder = self.cms.course.as_ref().map(|(t, _)| t.clone()).unwrap_or_else(|| "Files".into());
                    return self.update(Message::ViewPdf(PdfSource::Cms { url, title, folder }));
                }
                return self.update(Message::OpenLink(url, title));
            }
            Message::CloseCourse => self.cms.course = None,
            Message::CmsFilter(f) => self.cms.filter = f,
            Message::OpenLink(url, title) => {
                if !tools::is_file_link(&url) {
                    let _ = opener::open_browser(url.as_str());
                    return Task::none();
                }
                let folder = self.cms.course.as_ref().map(|(t, _)| t.clone()).unwrap_or_else(|| "Files".into());
                let toast = self.toasts.show(Toast::busy("Downloading", tools::saved_name(&title, &url)));
                let client = self.client.clone();
                return Task::perform(tools::download(client, url, title, folder, self.downloads.clone()), move |r| Message::Downloaded(toast, r));
            }
            Message::Downloaded(toast, r) => {
                let outcome = match r {
                    Ok(path) => Toast::saved(&path),
                    Err(e) => Toast::failed("Download failed", e),
                };
                self.toasts.replace(toast, outcome);
            }

            Message::ViewPdf(source) => {
                self.next_pdf_id += 1;
                let id = self.next_pdf_id;
                self.pdf = Some(PdfView {
                    id,
                    source: source.clone(),
                    doc: Load::Loading,
                    bytes: None,
                    pages: HashMap::new(),
                    drawing: HashSet::new(),
                    failed: HashSet::new(),
                    zoom: 1.0,
                    scroll: 0.0,
                    view_height: self.size.height,
                    saving: false,
                });
                let client = self.client.clone();
                return Task::batch([
                    Task::perform(load_pdf(client, source), move |r| Message::PdfLoaded(id, r)),
                    scrollable::scroll_to(pdf_scroll_id(), scrollable::AbsoluteOffset { x: 0.0, y: 0.0 }),
                ]);
            }
            Message::PdfLoaded(id, r) => {
                let Some(v) = self.pdf.as_mut().filter(|v| v.id == id) else { return Task::none() };
                match r {
                    Ok((doc, bytes)) => {
                        v.doc = Load::Ready(doc);
                        v.bytes = Some(bytes);
                        return self.draw_pdf_pages();
                    }
                    Err(e) => v.doc = Load::Failed(e),
                }
            }
            Message::PdfDrawn(id, page, width, r) => {
                let Some(v) = self.pdf.as_mut().filter(|v| v.id == id) else { return Task::none() };
                v.drawing.remove(&page);
                match r {
                    Ok(png) => {
                        v.pages.insert(page, (iced::widget::image::Handle::from_bytes(png), width));
                    }
                    Err(_) => {
                        v.failed.insert(page);
                    }
                }
                // Scrolling may have moved on while this page was drawn.
                return self.draw_pdf_pages();
            }
            Message::PdfScrolled(offset, height) => {
                if let Some(v) = &mut self.pdf {
                    v.scroll = offset;
                    v.view_height = height;
                }
                return self.draw_pdf_pages();
            }
            Message::PdfZoom(step) => {
                let Some(v) = &mut self.pdf else { return Task::none() };
                let at = PDF_ZOOMS.iter().position(|z| (*z - v.zoom).abs() < 0.01).unwrap_or(3) as i32;
                let next = if step == 0 { 1.0 } else { PDF_ZOOMS[(at + step).clamp(0, PDF_ZOOMS.len() as i32 - 1) as usize] };
                // Keep the same spot in view.
                let y = v.scroll * next / v.zoom;
                v.zoom = next;
                v.scroll = y;
                return Task::batch([scrollable::scroll_to(pdf_scroll_id(), scrollable::AbsoluteOffset { x: 0.0, y }), self.draw_pdf_pages()]);
            }
            Message::PdfSave => {
                let Some(v) = &mut self.pdf else { return Task::none() };
                let Some(bytes) = v.bytes.clone() else { return Task::none() };
                v.saving = true;
                let (dir, name) = match &v.source {
                    PdfSource::Cms { url, title, folder } => (self.downloads.join(tools::folder_name(folder)), tools::saved_name(title, url)),
                    PdfSource::Mail(a) => (self.downloads.join("Mail"), tools::attachment_file_name(&a.name)),
                };
                return Task::perform(async move { tools::write_file(&dir, &name, &bytes).await }, Message::PdfSaved);
            }
            Message::PdfSaved(r) => {
                if let Some(v) = &mut self.pdf {
                    v.saving = false;
                }
                self.toasts.show(match r {
                    Ok(path) => Toast::saved(&path),
                    Err(e) => Toast::failed("Couldn't save the PDF", e),
                });
            }
            Message::ClosePdf => self.pdf = None,
            Message::MailFolder(f) => {
                self.mail.folder = f;
                self.mail.composing = false;
                self.mail.offset = 0;
                self.mail.open_id = None;
                self.mail.open = Load::Idle;
                self.mail.images = Load::Idle;
                return self.load_mail(true);
            }
            Message::MailQuery(q) => self.mail.query = q,
            Message::MailSearch => {
                self.mail.active_query = self.mail.query.trim().to_string();
                self.mail.offset = 0;
                return self.load_mail(true);
            }
            Message::MailClearSearch => {
                self.mail.query.clear();
                self.mail.active_query.clear();
                self.mail.offset = 0;
                return self.load_mail(true);
            }
            Message::MailPage(offset) => {
                self.mail.offset = offset;
                return self.load_mail(true);
            }
            Message::MailLoaded(r) => self.mail.list = r.into(),
            Message::MailOpen(id) => {
                self.mail.composing = false;
                self.mail.open_id = Some(id.clone());
                self.mail.open = Load::Loading;
                self.mail.images = Load::Idle;
                self.mail.images_failed = 0;
                let client = self.client.clone();
                return Task::perform(async move { mail::get(&client.0, &id).await.map_err(|e| e.to_string()) }, Message::MailMessage);
            }
            Message::MailMessage(r) => {
                // A slow reply for a message the user has since left.
                if r.as_ref().is_ok_and(|m| self.mail.open_id.as_deref() != Some(m.id.as_str())) {
                    return Task::none();
                }
                let mut task = Task::none();
                if let Ok(m) = &r {
                    self.mail.body = text_editor::Content::with_text(&m.body);
                    if m.attachments.iter().any(mail::Attachment::is_image) {
                        self.mail.images = Load::Loading;
                        let (client, id, attachments) = (self.client.clone(), m.id.clone(), m.attachments.clone());
                        task = Task::perform(async move { mail::images(&client.0, &attachments).await }, move |(shown, failed)| {
                            Message::MailImages(id.clone(), shown, failed)
                        });
                    }
                }
                self.mail.open = r.into();
                return task;
            }
            Message::SaveAttachment(attachment) => {
                let toast = self.toasts.show(Toast::busy("Downloading", tools::attachment_file_name(&attachment.name)));
                return Task::perform(tools::save_attachment(self.client.clone(), attachment, self.downloads.clone()), move |r| Message::AttachmentSaved(toast, r));
            }
            Message::AttachmentSaved(toast, r) => {
                let outcome = match r {
                    Ok(path) if tools::safe_to_open(&path) => {
                        let _ = opener::open(&path);
                        Toast::saved(&path)
                    }
                    Ok(path) => {
                        if let Some(folder) = path.parent() {
                            let _ = opener::open(folder);
                        }
                        let Toast { title, folder, .. } = Toast::saved(&path);
                        let why = "This type of file can run programs, so it wasn't opened. Only open it if you trust the sender.";
                        Toast { folder, ..Toast::note(title, why) }
                    }
                    Err(e) => Toast::failed("Download failed", e),
                };
                self.toasts.replace(toast, outcome);
            }
            Message::MailImages(id, shown, failed) => {
                if self.mail.open_id.as_deref() == Some(id.as_str()) {
                    self.mail.images_failed = failed;
                    self.mail.images = Load::Ready(
                        shown
                            .into_iter()
                            .map(ShownImage::from)
                            .collect(),
                    );
                }
            }
            Message::MailBody(action) => {
                if !action.is_edit() {
                    self.mail.body.perform(action);
                }
            }
            Message::ComposeStart(kind) => {
                if self.mail.draft.as_ref().is_some_and(Draft::has_content) {
                    self.mail.composing = true;
                    self.toasts.show(Toast::note("You have a draft open", "Send or discard it before starting another message."));
                    return Task::none();
                }
                let original = self.mail.open.ready().filter(|_| kind != mail::Compose::New);
                if kind != mail::Compose::New && original.is_none() {
                    return Task::none();
                }
                self.mail.draft = Some(Draft::new(kind, original, self.client.0.username()));
                self.mail.composing = true;
                if matches!(kind, mail::Compose::New | mail::Compose::Forward) {
                    return iced::widget::text_input::focus(COMPOSE_TO);
                }
            }
            Message::ComposeResume => self.mail.composing = self.mail.draft.is_some(),
            Message::ComposeSent(r) => match r {
                Ok(()) => {
                    self.mail.draft = None;
                    self.mail.composing = false;
                    self.toasts.show(Toast::done("Message sent", ""));
                    if self.mail.folder == Folder::Sent {
                        return self.load_mail(true);
                    }
                }
                Err(e) => {
                    if let Some(d) = &mut self.mail.draft {
                        d.sending = false;
                        d.error = Some(format!("Couldn't send it: {e}"));
                    }
                }
            },
            Message::ComposeAttached(r) => {
                if let Some(d) = &mut self.mail.draft {
                    match r {
                        Ok(files) if d.attachments_size() + files.iter().map(|f| f.bytes.len()).sum::<usize>() > MAX_ATTACHMENTS_BYTES => {
                            d.error = Some("Attachments can add up to 10 MB at most, or GUC's mail server turns the message away.".into());
                        }
                        Ok(files) => {
                            d.error = None;
                            d.attachments.extend(files);
                        }
                        Err(e) => d.error = Some(e),
                    }
                }
            }
            Message::ComposeTo(_)
            | Message::ComposeCc(_)
            | Message::ComposeShowCc
            | Message::ComposeSubject(_)
            | Message::ComposeBody(_)
            | Message::ComposeAttach
            | Message::ComposeRemove(_)
            | Message::ComposeSend
            | Message::ComposeDiscard => return self.edit_draft(message),

            Message::Gpa(m) => self.gpa.update(m),
            Message::GpaFromTranscript => {
                if let Some(t) = self.transcript_year.as_ref().and_then(|y| self.transcripts.get(y)) {
                    let courses: Vec<portal::GradedCourse> = t
                        .seasons
                        .iter()
                        .flat_map(|s| &s.courses)
                        .filter_map(|c| Some(portal::GradedCourse { name: c.name.clone(), hours: c.hours?, grade: c.numeric? }))
                        .collect();
                    if courses.is_empty() {
                        self.toasts.show(Toast::failed("Nothing to fill in", "No graded courses were found on the transcript for this year."));
                    } else {
                        self.gpa = tools::GpaCalc::from_courses(&courses);
                        self.screen = Screen::Gpa;
                    }
                }
            }
            Message::Calc(tools::CalcMsg::Fill(course)) => {
                if let Load::Ready(all) = &self.grades && let Some(g) = all.iter().find(|g| g.course == course) {
                    self.calc.fill_from(g);
                }
            }
            Message::Calc(m) => self.calc.update(m),
            Message::SaveDiagnostics => {
                self.saving_pages = true;
                let toast = self.toasts.show(Toast::busy("Saving pages", "This takes about a minute."));
                return Task::perform(tools::save_diagnostics(self.client.clone(), self.sections.clone()), move |r| Message::DiagnosticsSaved(toast, r));
            }
            Message::DiagnosticsSaved(toast, r) => {
                self.saving_pages = false;
                let outcome = match r {
                    Ok((n, dir)) => Toast { folder: Some(dir), ..Toast::done(format!("Saved {n} pages"), "") },
                    Err(e) => Toast::failed("Couldn't save the pages", e),
                };
                self.toasts.replace(toast, outcome);
            }
            _ => {}
        }
        Task::none()
    }
}

/// Fetches a PDF into memory and opens it. Nothing is written to disk.
async fn load_pdf(client: Client, source: PdfSource) -> Result<(Arc<pdf::Document>, Arc<Vec<u8>>), String> {
    let bytes = match &source {
        PdfSource::Cms { url, .. } => client.0.get(url.as_str()).await.map_err(|e| e.to_string())?.bytes,
        PdfSource::Mail(a) => mail::attachment_bytes(&client.0, &a.id).await.map_err(|e| e.to_string())?,
    };
    tokio::task::spawn_blocking(move || {
        let doc = pdf::open(&bytes)?;
        Ok((Arc::new(doc), Arc::new(bytes)))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The time has come, or the clock was set back so far that it wouldn't for long.
fn grades_are_due(due: u64, now: u64) -> bool {
    now >= due || due - now > GRADES_EVERY
}

fn grade_toasts(news: Vec<settings::GradeNews>) -> Vec<(String, String, desktop::Target)> {
    let toasts = news
        .into_iter()
        .map(|n| {
            let (what, mark) = match n {
                settings::GradeNews::New(m) => ("New grade", m),
                settings::GradeNews::Changed(m) => ("Grade changed", m),
            };
            let (code, name) = screens::course_title(&mark.course);
            let course = if name.is_empty() { code } else { name };
            (format!("{what}: {}", mark.name), format!("{course}: {}", mark.shown), desktop::Target::Grades)
        })
        .collect();
    summarise(toasts, |n| (format!("{n} new grades"), "Open GUC Station to see them.".into(), desktop::Target::Grades))
}

/// A few new items each get their own notification; more than that become one.
fn summarise(
    items: Vec<(String, String, desktop::Target)>,
    many: impl Fn(usize) -> (String, String, desktop::Target),
) -> Vec<(String, String, desktop::Target)> {
    if items.len() > TOASTS_AT_ONCE { vec![many(items.len())] } else { items }
}

/// Fetches the notifications page and the newest inbox mail without touching
/// what's on screen.
fn poll(client: Client, notifications: Url) -> Task<Message> {
    Task::perform(
        async move {
            let notes = page::fetch(&client.0, notifications.as_str()).await.ok().map(|p| views::notification_items(&p));
            let inbox = mail::list(&client.0, Folder::Inbox, "", 0, 25).await.ok().map(|(items, _)| items);
            (notes, inbox)
        },
        |(notes, inbox)| Message::Polled(notes, inbox),
    )
}

fn sign_in(login: String, password: String) -> Task<Message> {
    Task::perform(
        async move {
            let client = GucClient::new(Credentials::parse(&login, &password)).map_err(|e| e.to_string())?;
            let home = page::fetch(&client, portal::PORTAL_HOME).await.map_err(|e| e.to_string())?;
            Ok((Client(Arc::new(client)), home))
        },
        Message::SignedIn,
    )
}

#[cfg(test)]
mod cms_tests {
    use super::*;

    #[test]
    fn previous_courses_leave_out_this_seasons() {
        let course = |season: &str, season_id: u32, id: u32| academic::CmsCourse {
            code: format!("CSEN{id}"),
            name: format!("Course {id}"),
            season: season.into(),
            season_id,
            url: Url::parse(&format!("https://cms.guc.edu.eg/apps/student/CourseViewStn.aspx?id={id}&sid={season_id}")).unwrap(),
        };
        let mut ws = grade_tests::workspace();
        ws.cms.courses = vec![course("Winter 2026", 70, 1), course("Winter 2026", 70, 2)];
        assert!(ws.cms.previous().is_empty(), "nothing until it's loaded");
        let all = vec![course("Winter 2026", 70, 1), course("Winter 2026", 70, 2), course("Spring 2026", 69, 1), course("Spring 2026", 69, 4), course("Winter 2025", 68, 5)];
        let _ = ws.update(Message::AllCoursesLoaded(Ok(all)));
        let listed: Vec<_> = ws.cms.previous().into_iter().map(|(season, courses)| (season, courses.len())).collect();
        assert_eq!(listed, [("Spring 2026", 2), ("Winter 2025", 1)], "a course taken again keeps its old season");
    }
}

#[cfg(test)]
mod grade_tests {
    use super::*;

    pub fn workspace() -> Workspace {
        let client = Client(Arc::new(GucClient::new(Credentials::parse("sara.ali", "x")).unwrap()));
        let home = Page::parse(Url::parse(portal::PORTAL_HOME).unwrap(), String::new());
        Workspace::new(client, &home, Size::new(1200.0, 800.0), PathBuf::new(), theme::AppTheme::default())
    }

    fn course(score: f32) -> CourseGrades {
        let quiz = academic::Quiz { name: "Quiz 1".into(), element: "Question1".into(), score: Some(score), max: Some(10.0), staff: String::new() };
        CourseGrades { course: "MET 7th Semester - CSEN701 Embedded Systems".into(), quizzes: vec![quiz], midterm: None }
    }

    #[test]
    fn grades_refresh_every_hour_without_disturbing_the_page() {
        let mut ws = workspace();
        let start = settings::unix_now();
        assert!(!grades_are_due(ws.grades_due, start), "not while signing in");
        assert!(grades_are_due(ws.grades_due, start + 60));

        let _ = ws.fetch_grades();
        assert!(ws.grades_fetching && !ws.is_busy(), "nothing on screen says it's loading");
        ws.grades_loaded(Ok(vec![course(8.0)]), start);
        assert!(!grades_are_due(ws.grades_due, start + GRADES_EVERY - 1) && grades_are_due(ws.grades_due, start + GRADES_EVERY));
        assert!(grades_are_due(ws.grades_due, start - 5 * GRADES_EVERY), "clock set back");

        // Failing in the background keeps what's there, and tries again sooner.
        ws.grades_loaded(Err("offline".into()), start);
        assert!(ws.grades.ready().is_some() && grades_are_due(ws.grades_due, start + GRADES_RETRY));
        ws.grades_loaded(Ok(vec![]), start);
        assert_eq!(ws.grades.ready().unwrap().len(), 1);
        ws.grades_loaded(Ok(vec![course(9.0)]), start);
        assert_eq!(ws.grades.ready().unwrap()[0].quizzes[0].score, Some(9.0));

        // Asked for on the page, a failure shows.
        let _ = ws.load_grades(true);
        ws.grades_loaded(Err("offline".into()), start);
        assert!(matches!(ws.grades, Load::Failed(_)));
    }

    #[test]
    fn someone_elses_grades_are_ignored() {
        let mut ws = workspace();
        let _ = ws.update(Message::GradesLoaded("mona".into(), Ok(vec![course(8.0)])));
        assert!(ws.grades.ready().is_none());
        let _ = ws.update(Message::GradesLoaded("sara.ali".into(), Ok(vec![course(8.0)])));
        assert!(ws.grades.ready().is_some() && ws.grades_at.is_some());
    }

    #[test]
    fn grade_notifications_say_what_and_how_much() {
        let mark = |i: usize| academic::marks(&[course(i as f32)]).remove(0);
        let one = grade_toasts(vec![settings::GradeNews::New(mark(8))]);
        assert_eq!((one[0].0.as_str(), one[0].1.as_str()), ("New grade: Quiz 1", "Embedded Systems: 8 / 10"));
        assert_eq!(grade_toasts(vec![settings::GradeNews::Changed(mark(9))])[0].0, "Grade changed: Quiz 1");
        let many = grade_toasts((0..5).map(|i| settings::GradeNews::New(mark(i))).collect());
        assert_eq!((many.len(), many[0].0.as_str()), (1, "5 new grades"));
        assert!(grade_toasts(vec![]).is_empty());
    }
}

#[cfg(test)]
mod draft_tests {
    use super::*;
    use guc::mail::{Compose, Mailbox};

    fn person(name: &str, address: &str) -> Mailbox {
        Mailbox { name: name.into(), address: address.into(), routing: "SMTP".into() }
    }

    fn message(from: Mailbox, to: Vec<Mailbox>, cc: Vec<Mailbox>) -> mail::Message {
        mail::Message {
            id: "ID".into(),
            change_key: "CK".into(),
            subject: "Lab moved".into(),
            from: from.name.clone(),
            sender: Some(from),
            to: String::new(),
            to_list: to,
            cc_list: cc,
            received: String::new(),
            body: String::new(),
            links: vec![],
            attachments: vec![],
        }
    }

    #[test]
    fn replies_fill_in_recipients_without_the_user() {
        let me = person("Me", "Ahmed.Ali@student.guc.edu.eg");
        let ta = person("Dr. TA", "ta@guc.edu.eg");
        let other = person("Friend", "friend@student.guc.edu.eg");
        let m = message(ta.clone(), vec![me.clone(), other.clone()], vec![person("Head", "head@guc.edu.eg"), me.clone()]);

        let reply = Draft::new(Compose::Reply, Some(&m), "ahmed.ali");
        assert_eq!((reply.to.as_str(), reply.cc.as_str(), reply.subject.as_str()), ("Dr. TA <ta@guc.edu.eg>", "", "RE: Lab moved"));
        assert_eq!(reply.original, Some(("ID".into(), "CK".into())));

        let all = Draft::new(Compose::ReplyAll, Some(&m), "ahmed.ali");
        assert_eq!(all.to, "Dr. TA <ta@guc.edu.eg>, Friend <friend@student.guc.edu.eg>");
        assert_eq!(all.cc, "Head <head@guc.edu.eg>");
        assert!(all.show_cc);

        // Replying to your own sent mail goes to its recipients.
        let sent = message(me.clone(), vec![ta.clone(), ta.clone()], vec![]);
        assert_eq!(Draft::new(Compose::ReplyAll, Some(&sent), "ahmed.ali").to, "Dr. TA <ta@guc.edu.eg>");

        let fw = Draft::new(Compose::Forward, Some(&m), "ahmed.ali");
        assert_eq!((fw.to.as_str(), fw.subject.as_str()), ("", "FW: Lab moved"));
        assert!(!fw.has_content(), "an untouched forward can be discarded at once");
    }

    #[test]
    fn subject_prefixes_dont_stack() {
        assert_eq!(prefixed("RE:", &[], "Re: Lab moved"), "Re: Lab moved");
        assert_eq!(prefixed("FW:", &["fwd:"], "Fwd: x"), "Fwd: x");
        assert_eq!(prefixed("RE:", &[], ""), "RE:");
        assert_eq!(prefixed("RE:", &[], "Report"), "RE: Report");
    }

    #[test]
    fn new_drafts_count_typed_fields_as_content() {
        let mut d = Draft::new(Compose::New, None, "ahmed.ali");
        assert!(!d.has_content() && d.original.is_none());
        d.subject = "Hi".into();
        assert!(d.has_content());
    }
}
