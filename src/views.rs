//! Every screen. Views only read state and emit `Message`s.

use crate::icons::{self, Icon};
use crate::motion::{self, button};
use crate::screens;
use crate::skeleton;
use crate::theme::{self, AppTheme, Mood, tokens};
use crate::toast::{Kind, Toast, Toasts};
use crate::tools::{self, CalcMsg, GpaMsg};
use crate::update;
use crate::{App, COMPOSE_TO, Draft, UpdateDialog, LoginForm, Load, MAIL_PAGE_SIZE, Message, Screen, Session, Workspace};
use guc::mail::{Compose, Folder};
use guc::page::{Page, Table};
use guc::portal::{self, Section};
use iced::widget::{
    Column, Row, Space, center, image, mouse_area, opaque, stack, checkbox, column, container, horizontal_rule, horizontal_space, keyed_column, pick_list, text_editor,
    row, scrollable, text, text_input, tooltip,
};
use iced::{Alignment, Element, Length, Theme};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

type El<'a> = Element<'a, Message>;

/// Wide enough for the 198px logo to line up with the menu.
pub const SIDEBAR_WIDTH: f32 = 234.0;
pub const PAGE_PADDING_X: f32 = 28.0;
pub const SCROLLBAR_ROOM: f32 = 12.0;
pub const COLUMN_GAP: f32 = 14.0;
/// Below this content width, side-by-side pages stack.
pub(crate) const WIDE_PAGE: f32 = 900.0;
/// Reading width for mail and notification text.
const READING_WIDTH: f32 = 780.0;

pub const LOADER_FRAME_MS: u64 = 140;
const LOADER_SIZE: (f32, f32) = (28.0, 18.0);

/// Shared by every loading indicator, wherever it is in the tree.
static LOADER_FRAME: AtomicUsize = AtomicUsize::new(0);
static LOADER_FRAMES: LazyLock<[image::Handle; 4]> = LazyLock::new(|| {
    [
        image::Handle::from_bytes(include_bytes!("../assets/brand/loading-0.png").as_slice()),
        image::Handle::from_bytes(include_bytes!("../assets/brand/loading-1.png").as_slice()),
        image::Handle::from_bytes(include_bytes!("../assets/brand/loading-2.png").as_slice()),
        image::Handle::from_bytes(include_bytes!("../assets/brand/loading-3.png").as_slice()),
    ]
});

pub fn advance_loader() {
    LOADER_FRAME.fetch_add(1, Ordering::Relaxed);
}

/// The brand's pixel art, scaled without blurring.
fn pixel_art<'a>(handle: image::Handle, width: f32, height: f32) -> Element<'a, Message> {
    image(handle).width(width).height(height).filter_method(image::FilterMethod::Nearest).into()
}

/// The rolling train at `scale` times its 28x18 size.
fn train<'a>(scale: f32) -> El<'a> {
    let frame = LOADER_FRAME.load(Ordering::Relaxed) % LOADER_FRAMES.len();
    pixel_art(LOADER_FRAMES[frame].clone(), LOADER_SIZE.0 * scale, LOADER_SIZE.1 * scale)
}

/// The inline loading indicator: the train and what it's waiting for.
pub(crate) fn loader<'a>(caption: impl text::IntoFragment<'a>) -> El<'a> {
    row![train(2.0), muted(caption).size(14)].spacing(12).align_y(Alignment::Center).into()
}

pub fn root(app: &App) -> El<'_> {
    let body = match &app.session {
        Session::SignedOut(form) => login(form),
        // Asked once, after the first sign-in; the portal loads behind it.
        Session::SignedIn(_) if app.settings.download_dir.is_none() => download_setup(app),
        Session::SignedIn(ws) => shell(app, ws),
    };
    let stage = match &app.session {
        Session::SignedOut(form) if form.busy => "signing in",
        Session::SignedOut(_) => "signed out",
        Session::SignedIn(_) if app.settings.download_dir.is_none() => "choosing a folder",
        Session::SignedIn(_) => "signed in",
    };
    let page = container(motion::reveal(stage.into(), motion::PAGE, body)).width(Length::Fill).height(Length::Fill).style(theme::app_bg);
    let toasts: El<'_> = match &app.session {
        Session::SignedIn(ws) => toasts(&ws.toasts),
        Session::SignedOut(_) => Space::new(0, 0).into(),
    };
    // Always the same stack, so opening the pop-up leaves the page under it as it was.
    stack![page, toasts].push_maybe(app.update.as_ref().map(update_dialog)).into()
}

/// Toasts sit in the bottom right corner, the newest lowest.
fn toasts(toasts: &Toasts) -> El<'_> {
    let cards = toasts.iter().map(|t| (t.id, motion::toast(t.id, t.life(), t.leaving, Message::CloseToast(t.id), Message::ToastGone(t.id), toast_card(t))));
    container(keyed_column(cards))
        .align_right(Length::Fill)
        .align_bottom(Length::Fill)
        .padding(iced::Padding { right: 20.0, bottom: 20.0 - motion::TOAST_GAP, ..Default::default() })
        .into()
}

fn toast_card(t: &Toast) -> El<'_> {
    let tile = |icon: Icon, mood: Mood| -> El<'_> { container(icons::on_mood(icon, 20.0, mood)).center(36).style(theme::badge_tile(mood)).into() };
    let mark = match t.kind {
        Kind::Busy => container(train(1.0)).center(36).into(),
        Kind::Done => tile(icons::CHECK, Mood::Good),
        Kind::Note => tile(icons::BELL, Mood::Accent),
        Kind::Failed => tile(icons::WARNING, Mood::Danger),
    };
    let mut words = column![text(t.title.as_str()).size(14).font(theme::SEMIBOLD).wrapping(text::Wrapping::WordOrGlyph)].spacing(3).width(Length::Fill);
    if !t.detail.is_empty() {
        words = words.push(muted(t.detail.as_str()).size(13).wrapping(text::Wrapping::WordOrGlyph));
    }
    if let Some(folder) = &t.folder {
        words = words.push(container(link("Show in folder", Message::OpenFolder(folder.clone()))).padding(iced::Padding { top: 4.0, ..Default::default() }));
    }
    let close = button(icons::muted(icons::CLOSE, 16.0)).padding(5).style(theme::ghost_button).on_press(Message::CloseToast(t.id));
    container(row![mark, container(words).center_y(Length::Shrink).padding([1, 0]), close].spacing(12)).padding(iced::Padding { top: 12.0, bottom: 14.0, left: 12.0, right: 10.0 }).width(360).style(theme::toast).into()
}

// ---------------------------------------------------------------- sign in

fn wordmark<'a>() -> El<'a> {
    pixel_art(image::Handle::from_bytes(include_bytes!("../assets/brand/wordmark@4x.png").as_slice()), 320.0, 48.0)
}

fn login(form: &LoginForm) -> El<'_> {
    if form.busy {
        let splash = column![wordmark(), train(4.0), muted("Signing in…").size(14)].spacing(18).align_x(Alignment::Center);
        return center(splash).into();
    }
    let ready = !form.busy && !form.login.trim().is_empty() && !form.password.is_empty();
    let submit = button(
        text(if form.busy { "Signing in…" } else { "Sign in" }).font(theme::MEDIUM).width(Length::Fill).center(),
    )
    .padding([11, 16])
    .width(Length::Fill)
    .style(theme::primary_button)
    .on_press_maybe(ready.then_some(Message::SignIn));

    let mut fields = column![
        wordmark(),
        muted("Sign in with the same account you use for the student portal, CMS and university mail.")
            .size(14),
        Space::with_height(12),
        label("Username"),
        text_input("firstname.lastname", &form.login)
            .on_input(Message::LoginChanged)
            .on_submit(Message::SignIn)
            .padding([11, 14])
            .style(theme::input),
        Space::with_height(4),
        label("Password"),
        text_input("Your GUC password", &form.password)
            .on_input(Message::PasswordChanged)
            .on_submit(Message::SignIn)
            .secure(true)
            .padding([11, 14])
            .style(theme::input),
        Space::with_height(2),
        checkbox("Keep me signed in on this computer", form.remember)
            .on_toggle(Message::RememberToggled)
            .text_size(14)
            .size(18)
            .style(theme::check),
        Space::with_height(6),
        submit,
    ]
    .spacing(8);

    if let Some(e) = &form.error {
        fields = fields.push(banner(e.clone()));
    }
    fields = fields.push(Space::with_height(10)).push(
        muted("Your password goes straight to GUC's servers. If you choose to stay signed in, it's kept in Windows Credential Manager on this computer and nowhere else.")
            .size(12),
    );
    center(container(fields).max_width(440).padding(32).style(theme::sign_in)).padding(24).into()
}

fn download_setup(app: &App) -> El<'_> {
    let suggested = crate::settings::default_download_dir();
    let busy = app.picking_folder;
    let mut card = column![
        wordmark(),
        Space::with_height(4),
        text("Where should downloads go?").size(22).font(theme::SEMIBOLD),
        muted("Course files and mail attachments are saved in a GUC Station folder, sorted by course. You can change this later in Settings.").size(14),
        container(text(suggested.display().to_string()).size(14).font(theme::MEDIUM)).padding([10, 12]).width(Length::Fill).style(theme::initials),
        button(text("Use this folder").font(theme::MEDIUM).width(Length::Fill).center())
            .padding([11, 16])
            .width(Length::Fill)
            .style(theme::primary_button)
            .on_press_maybe((!busy).then(|| Message::UseDownloadFolder(suggested.clone()))),
        button(text(if busy { "Choosing a folder…" } else { "Choose a different location…" }).width(Length::Fill).center())
            .padding([10, 16])
            .width(Length::Fill)
            .style(theme::secondary_button)
            .on_press_maybe((!busy).then_some(Message::ChooseDownloadFolder)),
        muted("If you choose a different location, a GUC Station folder is made inside it.").size(12),
    ]
    .spacing(12);
    if let Some(e) = &app.folder_error {
        card = card.push(banner(e.clone()));
    }
    center(container(card).max_width(500).padding(32).style(theme::sign_in)).padding(24).into()
}

/// The update pop-up over a dimmed page. Clicking outside it closes it.
fn update_dialog(dialog: &UpdateDialog) -> El<'_> {
    let actions = |buttons: Vec<El<'static>>| -> El<'static> { Row::with_children(buttons).spacing(8).align_y(Alignment::Center).into() };
    let primary = |label: &'static str, msg: Message| -> El<'static> {
        button(text(label).size(14).font(theme::MEDIUM)).padding([8, 18]).style(theme::primary_button).on_press(msg).into()
    };
    let content: Column<'_, Message> = match dialog {
        UpdateDialog::Checking => column![text("Checking for updates…").size(20).font(theme::SEMIBOLD), loader("Asking GitHub for the newest version")],
        UpdateDialog::UpToDate => column![
            text("You're up to date").size(20).font(theme::SEMIBOLD),
            muted(format!("GUC Station {} is the newest version.", update::CURRENT)).size(14),
            actions(vec![horizontal_space().into(), primary("OK", Message::CloseUpdateDialog)]),
        ],
        UpdateDialog::Available(r) => {
            let mut c = column![
                text(format!("Update to version {}?", r.version)).size(20).font(theme::SEMIBOLD),
                muted(format!(
                    "You have version {}.{}",
                    update::CURRENT,
                    if r.prerelease { " This one is an early release, so it may have rough edges." } else { "" }
                ))
                .size(14),
            ];
            if !r.notes.is_empty() {
                c = c.push(
                    container(scrollable(text(r.notes.as_str()).size(13)).height(Length::Shrink))
                        .max_height(180)
                        .padding([10, 12])
                        .width(Length::Fill)
                        .style(theme::initials),
                );
            }
            c.push(muted(format!("The app downloads the update from GitHub ({}), checks it, then restarts.", file_size(r.asset_size))).size(12))
                .push(actions(vec![
                    link("Release page", Message::OpenInBrowser(r.page.clone())),
                    horizontal_space().into(),
                    ghost("Not now", Message::CloseUpdateDialog),
                    primary("Update now", Message::InstallUpdate),
                ]))
        }
        UpdateDialog::Installing(r) => column![
            text(format!("Updating to version {}…", r.version)).size(20).font(theme::SEMIBOLD),
            loader("Downloading and checking the update"),
            muted("GUC Station restarts on its own when it's done.").size(13),
        ],
        UpdateDialog::Failed { title, message } => column![
            text(*title).size(20).font(theme::SEMIBOLD),
            text(message.as_str()).size(14),
            actions(vec![
                link("Open the releases page", Message::OpenInBrowser(crate::update::RELEASES_PAGE.into())),
                horizontal_space().into(),
                primary("Close", Message::CloseUpdateDialog),
            ]),
        ],
    };
    let card = container(content.spacing(14).width(Length::Fill)).padding(24).max_width(460).style(theme::dialog);
    // The card swallows its own clicks so only clicks outside it close it.
    opaque(mouse_area(motion::popup(center(opaque(card)))).on_press(Message::CloseUpdateDialog))
}

// ---------------------------------------------------------------- shell

fn shell<'a>(app: &'a App, ws: &'a Workspace) -> El<'a> {
    let body: El<'a> = match ws.screen {
        _ if ws.pdf.is_some() => pdf_viewer(ws, ws.pdf.as_ref().unwrap()),
        Screen::Home => home(ws),
        Screen::Section(s) => match (&ws.detail, s) {
            (Some(d), _) => detail(d, s),
            (None, Section::Schedule) => screens::schedule(ws),
            (None, Section::Exams) => screens::exams(ws),
            (None, Section::Grades) => screens::grades(ws),
            (None, Section::Attendance) => screens::attendance(ws),
            (None, Section::Transcript) => screens::transcript(ws),
            (None, Section::CourseEvaluation | Section::StaffEvaluation) => screens::evaluations(ws),
            (None, _) => section(ws, s),
        },
        Screen::Cms => screens::cms(ws),
        Screen::Mail => mail(ws),
        Screen::Gpa => gpa(ws),
        Screen::GradeCalc => grade_calc(ws),
        Screen::Settings => settings(app, ws),
    };

    // Mail and the PDF viewer manage their own scrolling.
    let body: El<'a> = if ws.screen == Screen::Mail || ws.pdf.is_some() {
        container(body).padding([22.0, PAGE_PADDING_X]).height(Length::Fill).into()
    } else {
        scrollable(container(body).padding([28.0, PAGE_PADDING_X]).width(Length::Fill)).style(theme::scroll).id(crate::content_scroll_id()).height(Length::Fill).into()
    };
    let course = ws.cms.course.as_ref().filter(|_| ws.screen == Screen::Cms).map(|(title, _)| title);
    let place = motion::key((ws.screen, ws.detail.as_ref().map(|d| &d.title), course, ws.pdf.is_some()));
    row![sidebar(ws), motion::reveal(place, motion::PAGE, body)].into()
}

/// Packs items into `columns` equal columns, each item going to the shortest so
/// far (by its `weight`, a rough height), so panels of different sizes leave no gaps.
pub(crate) fn masonry<'a>(items: Vec<(El<'a>, usize)>, columns: usize) -> El<'a> {
    let columns = columns.clamp(1, items.len().max(1));
    let mut stacks: Vec<(usize, Vec<El<'a>>)> = (0..columns).map(|_| (0, Vec::new())).collect();
    for (item, weight) in items {
        let shortest = (0..columns).min_by_key(|&i| stacks[i].0).unwrap_or(0);
        stacks[shortest].0 += weight;
        stacks[shortest].1.push(item);
    }
    Row::with_children(
        stacks.into_iter().map(|(_, stack)| Column::with_children(stack).spacing(COLUMN_GAP).width(Length::FillPortion(1)).into()),
    )
    .spacing(COLUMN_GAP)
    .width(Length::Fill)
    .into()
}

/// The page's main content beside a summary when there's room, stacked otherwise.
fn main_and_side<'a>(ws: &Workspace, main: El<'a>, side: El<'a>) -> El<'a> {
    if ws.content_width() >= WIDE_PAGE {
        row![container(main).width(Length::FillPortion(3)), container(side).width(Length::FillPortion(2))].spacing(COLUMN_GAP).into()
    } else {
        column![side, main].spacing(COLUMN_GAP).into()
    }
}

fn sidebar(ws: &Workspace) -> El<'_> {
    let item = |icon: Icon, label: &'static str, screen: Screen, count: usize| {
        let active = ws.screen == screen;
        let mark = if active { icons::on_accent(icon, 19.0) } else { icons::rail(icon, 19.0) };
        let mut line = row![mark, text(label).size(14).font(if active { theme::SEMIBOLD } else { theme::MEDIUM }).width(Length::Fill)]
            .spacing(11)
            .align_y(Alignment::Center);
        if count > 0 {
            line = line.push(badge(count.to_string(), if active { Mood::Quiet } else { Mood::Accent }));
        }
        let page = button(line.height(20)).width(Length::Fill).padding([8, 11]).style(theme::rail_item(active)).on_press(Message::Navigate(screen));
        (page.into(), Some(screen))
    };
    let group = |name: &'static str| {
        let heading = container(text(name).style(theme::rail_muted).size(12).font(theme::MEDIUM)).padding(iced::Padding { top: 14.0, bottom: 4.0, left: 11.0, right: 11.0 });
        (heading.into(), None)
    };
    let section = |icon, label, s| item(icon, label, Screen::Section(s), 0);

    // Only the inbox's first page is known, which is what Home shows too.
    let unread = match &ws.mail.list {
        Load::Ready((items, _)) if ws.mail.folder == Folder::Inbox && ws.mail.active_query.is_empty() => items.iter().filter(|m| !m.is_read).count(),
        _ => 0,
    };

    let entries: Vec<(El<'_>, Option<Screen>)> = vec![
        item(icons::HOME, "Home", Screen::Home, 0),
        item(icons::MAIL, "Mail", Screen::Mail, unread),
        section(icons::BELL, "Notifications", Section::Notifications),
        group("Courses"),
        item(icons::FOLDER, "CMS", Screen::Cms, 0),
        section(icons::GRADES, "Grades", Section::Grades),
        section(icons::CHECK, "Attendance", Section::Attendance),
        section(icons::STAR, "Evaluations", Section::CourseEvaluation),
        group("Semester"),
        section(icons::CALENDAR, "Class schedule", Section::Schedule),
        section(icons::EXAM, "Exam schedule", Section::Exams),
        section(icons::CAP, "Transcript", Section::Transcript),
        section(icons::CARD, "Payments", Section::Finance),
        group("Calculators"),
        item(icons::CALCULATOR, "GPA", Screen::Gpa, 0),
        item(icons::SLIDERS, "Course grade", Screen::GradeCalc, 0),
    ];
    let active = entries.iter().position(|(_, screen)| *screen == Some(ws.screen));
    let nav = motion::slide(Column::with_children(entries.into_iter().map(|(entry, _)| entry)).spacing(1), active);

    let username = ws.client.0.username();
    let settings_open = ws.screen == Screen::Settings;
    let gear = if settings_open { icons::on_accent(icons::GEAR, 19.0) } else { icons::icon(icons::GEAR, 19.0) };
    let footer = row![
        avatar(username, 36.0),
        column![text(display_name(username)).size(14).font(theme::SEMIBOLD), text(fit(username, 108.0, 12.0)).style(theme::rail_muted).size(12).wrapping(text::Wrapping::None)]
            .spacing(1)
            .width(Length::Fill),
        tooltip(
            button(gear).padding(8).style(theme::round_button(settings_open)).on_press(Message::Navigate(Screen::Settings)),
            container(text("Settings").size(12)).padding([6, 10]).style(theme::dialog),
            tooltip::Position::Top,
        ),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let logo = pixel_art(image::Handle::from_bytes(include_bytes!("../assets/brand/logo-sidebar@2x.png").as_slice()), 198.0, 32.0);
    let card = column![
        container(logo).padding(iced::Padding { top: 4.0, bottom: 18.0, left: 6.0, right: 0.0 }),
        scrollable(nav).direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(4).scroller_width(4).margin(0))).style(theme::scroll).height(Length::Fill),
        container(footer).padding(iced::Padding { top: 10.0, bottom: 2.0, left: 6.0, right: 4.0 }),
    ];
    container(card).width(SIDEBAR_WIDTH).height(Length::Fill).padding(iced::Padding { top: 22.0, bottom: 16.0, left: 12.0, right: 12.0 }).style(theme::sidebar).into()
}

// ---------------------------------------------------------------- home

/// Height of a notification or message row, with the gap under it. Home
/// stretches its rows a little so the cards end where the window does.
const LIST_ROW: f32 = 62.0;

fn home(ws: &Workspace) -> El<'_> {
    let now = chrono::Local::now();
    let greeting = match chrono::Timelike::hour(&now) {
        5..=11 => "Good morning",
        12..=16 => "Good afternoon",
        _ => "Good evening",
    };
    let header = page_header(
        format!("{greeting}, {}", display_name(ws.client.0.username())),
        Some(now.format("%A, %-d %B").to_string()),
        vec![refresh()],
    );

    let wide = ws.content_width() >= WIDE_PAGE;
    // The day across the top, with the next exam beside it when there is one.
    let day = screens::day_strip(ws);
    let top: El<'_> = match screens::next_exam(ws) {
        Some(exam) if wide => row![day, container(exam).width(screens::NEXT_EXAM_WIDTH)].spacing(COLUMN_GAP).into(),
        Some(exam) => column![exam, day].spacing(COLUMN_GAP).into(),
        None => day,
    };

    // Both lists end where the window does, when they sit side by side.
    let room = ws.size.height - 56.0 - 62.0 - 20.0 - screens::DAY_STRIP - COLUMN_GAP - 100.0;
    let rows = if wide { (room / LIST_ROW) as usize } else { 5 }.clamp(3, 30);
    let row_height = if wide { (room / rows as f32).clamp(LIST_ROW, LIST_ROW + 10.0) } else { LIST_ROW };
    let column_width = if wide { (ws.content_width() - COLUMN_GAP) / 2.0 } else { ws.content_width() } - 40.0;

    let notifications: El<'_> = column![
        row![subheading("Notifications"), horizontal_space(), see_all(Message::Navigate(Screen::Section(Section::Notifications)))].align_y(Alignment::Center),
        loaded(ws.page(Section::Notifications), motion::CARD, || skeleton::list(rows, row_height), Message::Refresh, |p| notification_list(p, rows, Some((column_width, row_height)))),
    ]
    .spacing(12)
    .into();

    let unread = ws.mail.list.ready().map_or(0, |(items, _)| items.iter().filter(|m| !m.is_read).count());
    let mut inbox_head = row![subheading("Latest mail")].spacing(10).align_y(Alignment::Center);
    if unread > 0 {
        inbox_head = inbox_head.push(badge(format!("{unread} unread"), Mood::Accent));
    }
    let inbox: El<'_> = column![
        inbox_head.push(horizontal_space()).push(see_all(Message::Navigate(Screen::Mail))),
        loaded(&ws.mail.list, motion::CARD, || skeleton::list(rows, row_height), Message::Refresh, |(items, _)| {
            if items.is_empty() {
                return muted("Your inbox is empty.").size(14).into();
            }
            Column::with_children(items.iter().take(rows).map(|m| mail_row(m, false, true, column_width, row_height))).spacing(2).into()
        }),
    ]
    .spacing(12)
    .into();

    let cards = [notifications, inbox].map(|c| panel(c)).into_iter().collect();
    let lists = crate::equal_row::EqualRow::new(cards, 2, COLUMN_GAP);
    let body: El<'_> = if wide {
        column![top, lists].spacing(COLUMN_GAP).into()
    } else {
        let mut cards = Column::new().push(top).spacing(COLUMN_GAP);
        for card in lists.into_children() {
            cards = cards.push(card);
        }
        cards.into()
    };
    column![header, body].spacing(20).into()
}

// ---------------------------------------------------------------- portal sections

fn section(ws: &Workspace, s: Section) -> El<'_> {
    let load = ws.page(s);
    let url = ws.sections[&s].to_string();
    let mut actions = Vec::new();
    if ws.history.get(&s).is_some_and(|h| !h.is_empty()) {
        actions.push(icon_button(icons::BACK, "Back", Message::Back(s)));
    }
    actions.push(refresh());
    actions.push(icon_button(icons::EXTERNAL, "Open on portal", Message::OpenInBrowser(url)));
    if load.ready().is_some() {
        actions.push(ghost("Save page", Message::SavePageHtml(s)));
    }
    let header = page_header(s.title().to_string(), None, actions);

    let placeholder = || if s == Section::Notifications { panel(skeleton::list(10, LIST_ROW)) } else { skeleton::page() };
    let body = loaded(load, motion::PAGE, placeholder, Message::Refresh, move |p| section_body(s, p));
    column![header, body].spacing(20).into()
}

fn section_body(s: Section, p: &Page) -> El<'_> {
    let mut col = Column::new().spacing(16);

    let pickers: Vec<El<'_>> = p
        .dropdowns
        .iter()
        .filter(|d| d.choices.len() > 1)
        .map(|d| {
            let selected = d.selected.as_ref().and_then(|v| d.choices.iter().find(|c| &c.value == v)).cloned();
            let name = d.name.clone();
            pick_list(d.choices.clone(), selected, move |c| Message::DropdownPicked(s, name.clone(), c))
                .placeholder("Choose…")
                .padding([8, 12])
                .text_size(14)
                .style(theme::select)
                .into()
        })
        .collect();
    if !pickers.is_empty() {
        col = col.push(Row::with_children(pickers).spacing(10));
    }

    match s {
        Section::Transcript => {
            let courses = portal::graded_courses(p);
            if let Some(g) = portal::gpa(&courses) {
                let hours: f32 = courses.iter().map(|c| c.hours).sum();
                col = col.push(panel(
                    row![
                        column![
                            muted("GPA for the courses shown").size(13),
                            row![
                                text(format!("{g:.2}")).size(32).font(theme::SEMIBOLD),
                                accent_text(portal::letter(g)).size(18).font(theme::MEDIUM),
                            ]
                            .spacing(10)
                            .align_y(Alignment::End),
                            muted(format!("{} courses · {hours} credit hours", courses.len())).size(13),
                        ]
                        .spacing(4),
                        horizontal_space(),
                        secondary("Edit in GPA calculator", Message::GpaFromTranscript),
                    ]
                    .align_y(Alignment::Center),
                ));
            }
        }
        Section::Grades => {
            col = col.push(
                row![
                    muted("Want to know what you need on the final?").size(14),
                    link("Open the grade calculator", Message::Navigate(Screen::GradeCalc)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        _ => {}
    }

    let tables: Vec<&Table> = p.tables.iter().filter(|t| t.rows.len() > 1 || t.rows.first().is_some_and(|r| r.len() > 1)).collect();
    if tables.is_empty() {
        let notes: Vec<El<'_>> = p
            .labels
            .iter()
            .filter(|(_, v)| v.len() < 400)
            .take(12)
            .map(|(_, v)| text(v.as_str()).size(14).into())
            .collect();
        col = col.push(panel(if notes.is_empty() {
            column![muted(if pickers_hint(p) {
                "Choose an option above to see its details."
            } else {
                "This page doesn't have any data to show yet."
            })]
        } else {
            Column::with_children(notes).spacing(6)
        }));
    } else if s == Section::Notifications {
        col = col.push(panel(notification_list(p, usize::MAX, None)));
    } else {
        for t in tables {
            col = col.push(panel(data_table(t, usize::MAX, Some(s))));
        }
    }
    col.into()
}

fn pickers_hint(p: &Page) -> bool {
    p.dropdowns.iter().any(|d| d.choices.len() > 1)
}

/// Columns whose longest value is at most this many characters get a fixed
/// width and never wrap, so IDs, dates and grades stay on one line.
const SHORT_COLUMN: usize = 16;
const CHAR_WIDTH: f32 = 7.4;

/// Draws a portal table. `section` makes linked cells clickable.
fn data_table(t: &Table, limit: usize, section: Option<Section>) -> El<'_> {
    let rows: Vec<usize> = (0..t.rows.len()).filter(|&i| t.rows[i].iter().any(|c| !c.is_empty())).collect();
    let Some(&first) = rows.first() else { return muted("Nothing to show.").into() };
    // Only the header row has text: the portal sent an empty list.
    if rows.len() == 1 && t.rows.len() > 1 {
        return muted("Nothing here right now.").size(14).into();
    }
    let has_header = rows.len() > 1;
    let body = if has_header { &rows[1..] } else { &rows[..] };
    let cols = t.rows.iter().map(Vec::len).max().unwrap_or(1);
    let cell = |i: usize, c: usize| t.rows[i].get(c).map(String::as_str).unwrap_or("");
    let columns: Vec<usize> = (0..cols).filter(|&c| body.iter().any(|&i| !cell(i, c).is_empty())).collect();
    let width = |c: usize| {
        let longest = rows.iter().map(|&i| cell(i, c).chars().count()).max().unwrap_or(1);
        if longest <= SHORT_COLUMN {
            (Length::Fixed(longest.max(2) as f32 * CHAR_WIDTH + 6.0), true)
        } else {
            (Length::FillPortion((longest.min(60) / 6 + 1) as u16), false)
        }
    };

    let draw_row = |i: usize, header: bool| -> El<'_> {
        let r = &t.rows[i];
        let cells: Vec<El<'_>> = if r.len() == 1 && cols > 1 {
            vec![text(r[0].as_str()).size(13).font(theme::MEDIUM).width(Length::Fill).into()]
        } else {
            columns
                .iter()
                .map(|&c| {
                    let (w, short) = width(c);
                    let mut label = text(cell(i, c)).size(13).font(if header { theme::MEDIUM } else { theme::REGULAR });
                    if short {
                        label = label.wrapping(text::Wrapping::None);
                    }
                    let target = t.targets.get(i).and_then(|r| r.get(c)).cloned().flatten();
                    match (target, section) {
                        (Some(target), Some(s)) if !header => button(label.style(|th: &Theme| text::Style { color: Some(tokens(th).link) }))
                            .padding(0)
                            .style(theme::link_button)
                            .width(w)
                            .on_press(Message::Follow(s, target))
                            .into(),
                        _ => container(label).width(w).into(),
                    }
                })
                .collect()
        };
        let line = container(Row::with_children(cells).spacing(16)).padding([9, 12]).width(Length::Fill);
        if header { line.style(theme::table_header).into() } else { line.style(theme::table_row(false)).into() }
    };

    let mut col = Column::new().spacing(0);
    if has_header {
        col = col.push(draw_row(first, true));
    }
    for (n, &i) in body.iter().take(limit).enumerate() {
        if n > 0 {
            col = col.push(horizontal_rule(1).style(theme::hairline));
        }
        col = col.push(draw_row(i, false));
    }
    if body.len() > limit {
        col = col.push(container(muted(format!("{} more", body.len() - limit)).size(12)).padding([8, 12]));
    }
    col.into()
}

/// The portal's notifications grid, drawn as a readable list.
/// Given a `line` width and height, every row is cut to one line of each and that tall.
fn notification_list(p: &Page, limit: usize, line: Option<(f32, f32)>) -> El<'_> {
    let Some(t) = p.tables.iter().find(|t| t.rows.first().is_some_and(|h| h.iter().any(|c| c.eq_ignore_ascii_case("title")))) else {
        return match p.tables.iter().max_by_key(|t| t.rows.len()) {
            Some(t) => data_table(t, limit, Some(Section::Notifications)),
            None => muted("No notifications right now.").into(),
        };
    };
    let header: Vec<String> = t.rows[0].iter().map(|c| c.to_lowercase()).collect();
    let find = |name: &str| header.iter().position(|c| c.contains(name));
    let (title, date, staff, importance) = (find("title"), find("date"), find("staff"), find("importance"));
    let get = |r: &'_ Vec<String>, c: Option<usize>| c.and_then(|c| r.get(c)).map(String::as_str).unwrap_or("").to_string();

    let mut col = Column::new().spacing(2);
    let items: Vec<usize> = (1..t.rows.len()).filter(|&i| !get(&t.rows[i], title).is_empty()).collect();
    if items.is_empty() {
        return muted("No notifications right now.").size(14).into();
    }
    for &i in items.iter().take(limit) {
        let r = &t.rows[i];
        let (headline, course) = split_notification_title(&get(r, title));
        let (code, kind) = match course.as_deref().map(|c| c.split_once(" · ").unwrap_or((c, ""))) {
            Some((code, kind)) => (code.to_string(), kind.to_string()),
            None => Default::default(),
        };
        let high = get(r, importance).eq_ignore_ascii_case("high");
        let meta = [kind, get(r, staff)].into_iter().filter(|m| !m.is_empty()).collect::<Vec<_>>().join("  ·  ");
        let (headline, meta) = match line {
            Some((w, _)) => (fit(&headline, w - 170.0 - if high { 60.0 } else { 0.0 }, 14.0), fit(&meta, w - 100.0, 12.0)),
            None => (headline, meta),
        };

        let mut top = row![written(headline).size(14).font(theme::MEDIUM).width(Length::Fill)].spacing(10).align_y(Alignment::Center);
        if high {
            top = top.push(badge("Important", Mood::Danger));
        }
        top = top.push(muted(short_date(&get(r, date))).size(12));
        let body = row![course_tile(&code), column![top, muted(meta).size(12)].spacing(3)].spacing(12).align_y(Alignment::Center);
        let target = t.targets.get(i).and_then(|row| row.iter().flatten().next().cloned());
        let item = match line {
            Some((_, height)) => button(container(body).center_y(height - 18.0)).clip(true),
            None => button(body),
        }
        .padding([8, 10])
        .width(Length::Fill)
        .style(theme::list_row(false));
        col = col.push(item.on_press_maybe(target.map(|t| Message::Follow(Section::Notifications, t))));
    }
    if items.len() > limit {
        col = col.push(container(muted(format!("{} more", items.len() - limit)).size(12)).padding([6, 12]));
    }
    col.into()
}

/// The portal's notifications as (key, headline, details), for Windows
/// notifications. The key is the raw title and date, which stay the same
/// across loads.
pub(crate) fn notification_items(p: &Page) -> Vec<(String, String, String)> {
    let Some(t) = p.tables.iter().find(|t| t.rows.first().is_some_and(|h| h.iter().any(|c| c.eq_ignore_ascii_case("title")))) else {
        return Vec::new();
    };
    let header: Vec<String> = t.rows[0].iter().map(|c| c.to_lowercase()).collect();
    let find = |name: &str| header.iter().position(|c| c.contains(name));
    let (title, date, staff) = (find("title"), find("date"), find("staff"));
    let get = |r: &Vec<String>, c: Option<usize>| c.and_then(|c| r.get(c)).map(String::as_str).unwrap_or("").to_string();
    t.rows[1..]
        .iter()
        .filter(|r| !get(r, title).is_empty())
        .map(|r| {
            let (headline, course) = split_notification_title(&get(r, title));
            let details = [course.unwrap_or_default(), get(r, staff), short_date(&get(r, date))]
                .into_iter()
                .filter(|m| !m.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            (format!("{}|{}", get(r, title), get(r, date)), headline, details)
        })
        .collect()
}

/// "Notification System: Midterm Exam [Group: Winter 2026 - DMET 702 - 7DMET1 (Lecture)]"
/// becomes ("Midterm Exam", Some("DMET 702 · Lecture")).
fn split_notification_title(raw: &str) -> (String, Option<String>) {
    // Some titles arrive HTML-escaped twice, so "&amp;" survives one decode.
    let raw = raw.trim().replace("&amp;", "&");
    let raw = raw.strip_prefix("Notification System:").unwrap_or(&raw).trim();
    let Some(open) = raw.rfind("[Group:") else { return (raw.to_string(), None) };
    let headline = raw[..open].trim().to_string();
    let group = raw[open + 7..].trim_end_matches(']').trim();
    let parts: Vec<&str> = group.split(" - ").map(str::trim).collect();
    let kind = group.rsplit_once('(').map(|(_, k)| k.trim_end_matches(')').trim());
    let course = match (parts.get(1), kind) {
        (Some(code), Some(k)) => format!("{code} · {k}"),
        (Some(code), None) => code.to_string(),
        _ => group.to_string(),
    };
    (headline, Some(course))
}

/// "10/28/2026" -> "28 Oct", or the input unchanged.
pub(crate) fn short_date(s: &str) -> String {
    let date = s.split_whitespace().next().unwrap_or("");
    chrono::NaiveDate::parse_from_str(date, "%m/%d/%Y").map(|d| d.format("%-d %b").to_string()).unwrap_or_else(|_| s.to_string())
}

/// One opened notification (or any portal popup).
fn detail(d: &crate::Detail, s: Section) -> El<'_> {
    let (headline, course) = split_notification_title(&d.title);
    let course = course.unwrap_or_default();
    let (code, kind) = course.split_once(" · ").unwrap_or((course.as_str(), ""));
    let code = code.to_string();
    let meta = [kind.to_string(), d.by.clone(), short_date(&d.date)]
        .into_iter()
        .filter(|m| !m.is_empty())
        .collect::<Vec<_>>()
        .join("  ·  ");
    let back = if s == Section::Notifications { "All notifications" } else { "Back" };
    let reading = column![
        row![icon_button(icons::BACK, back, Message::CloseDetail)],
        panel(
            row![course_tile(&code), column![written(headline).size(22).font(theme::SEMIBOLD), muted(meta).size(13)].spacing(5).width(Length::Fill)]
                .spacing(16)
                .align_y(Alignment::Center),
        ),
        panel(
            text_editor(&d.body)
                .on_action(Message::DetailBody)
                .size(15)
                .line_height(1.55)
                .padding(0)
                .style(theme::reader),
        ),
    ]
    .spacing(16)
    .max_width(READING_WIDTH + 80.0);
    container(reading).center_x(Length::Fill).into()
}

// ---------------------------------------------------------------- CMS

// ---------------------------------------------------------------- mail

fn mail(ws: &Workspace) -> El<'_> {
    let m = &ws.mail;
    let list_width = (ws.content_width() * 0.34).clamp(300.0, 480.0);
    // With little room, the reader puts its buttons under what they belong to.
    let narrow_reader = ws.content_width() - list_width - 16.0 < 620.0;
    let tab = |label: &'static str, f: Folder| {
        button(text(label).size(13).font(theme::MEDIUM))
            .padding([7, 14])
            .style(theme::nav_item(m.folder == f))
            .on_press(Message::MailFolder(f))
    };
    let header = row![
        text("Mail").size(28).font(theme::SEMIBOLD),
        Space::with_width(16),
        motion::slide(row![tab("Inbox", Folder::Inbox), tab("Sent", Folder::Sent)].spacing(8), Some(usize::from(m.folder != Folder::Inbox))),
        horizontal_space(),
        refresh(),
        icon_button(icons::EXTERNAL, if narrow_reader { "Outlook" } else { "Outlook on the web" }, Message::OpenInBrowser(portal::MAIL_WEB.into())),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let header = if m.composing {
        header
    } else {
        let (label, msg) = if m.draft.is_some() { ("Continue draft", Message::ComposeResume) } else { ("New message", Message::ComposeStart(Compose::New)) };
        header.push(
            button(row![icons::on_accent(icons::PENCIL, 16.0), text(label).size(14).font(theme::SEMIBOLD)].spacing(8).align_y(Alignment::Center))
                .padding([8, 16])
                .style(theme::primary_button)
                .on_press(msg),
        )
    };

    let mut search = row![
        text_input("Search mail", &m.query)
            .on_input(Message::MailQuery)
            .on_submit(Message::MailSearch)
            .padding([9, 13])
            .size(14)
            .style(theme::input)
            .width(Length::Fill),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    if !m.query.is_empty() || !m.active_query.is_empty() {
        search = search.push(ghost("Clear", Message::MailClearSearch));
    }

    // As many rows as the window has room for, under the header and search.
    let room = ((ws.size.height - 200.0) / (LIST_ROW + 2.0)).max(3.0) as usize;
    let list = loaded(&m.list, motion::CARD, || skeleton::list(room, LIST_ROW), Message::Refresh, |(items, total)| {
        let mut col = Column::new().spacing(2);
        if items.is_empty() {
            col = col.push(
                container(muted(if m.active_query.is_empty() {
                    "No messages here.".to_string()
                } else {
                    format!("No messages match \"{}\".", m.active_query)
                }))
                .padding(12),
            );
        }
        for item in items {
            col = col.push(mail_row(item, m.open_id.as_deref() == Some(item.id.as_str()), false, list_width - 34.0, LIST_ROW));
        }
        let shown_to = (m.offset + items.len() as u32).min(*total);
        let pager = row![
            muted(format!("{}–{} of {total}", if items.is_empty() { 0 } else { m.offset + 1 }, shown_to)).size(12),
            horizontal_space(),
            button(text("Newer").size(13))
                .padding([5, 10])
                .style(theme::ghost_button)
                .on_press_maybe((m.offset > 0).then(|| Message::MailPage(m.offset.saturating_sub(MAIL_PAGE_SIZE)))),
            button(text("Older").size(13))
                .padding([5, 10])
                .style(theme::ghost_button)
                .on_press_maybe((shown_to < *total).then(|| Message::MailPage(m.offset + MAIL_PAGE_SIZE))),
        ]
        .align_y(Alignment::Center)
        .padding([6, 8]);
        // The right padding keeps the dates clear of the scrollbar.
        let col = col.padding(iced::Padding { right: 14.0, ..Default::default() });
        column![scrollable(col).style(theme::scroll).height(Length::Fill), horizontal_rule(1).style(theme::hairline), pager].into()
    });

    let reader: El<'_> = match &m.open {
        _ if m.composing && m.draft.is_some() => compose(m.draft.as_ref().unwrap()),
        Load::Idle => center(column![icons::muted(icons::MAIL, 40.0), muted("Choose a message to read it here.").size(14)].spacing(12).align_x(Alignment::Center)).into(),
        Load::Loading => container(container(skeleton::message()).max_width(READING_WIDTH)).center_x(Length::Fill).into(),
        Load::Failed(e) => container(banner(e.clone())).padding(20).into(),
        Load::Ready(msg) => {
            let images = m.images.ready().map(Vec::as_slice).unwrap_or(&[]);
            // The right padding keeps content clear of the scrollbar.
            let mut content = Column::new().spacing(16).padding(iced::Padding { right: 14.0, ..Default::default() });
            let files: Vec<_> = msg.attachments.iter().filter(|a| a.is_listed()).collect();
            if !files.is_empty() {
                let mut list = Column::new().spacing(2);
                for a in files {
                    let name = row![icons::muted(icons::CLIP, 17.0), written(a.name.as_str()).size(14).width(Length::Fill)].spacing(12).align_y(Alignment::Center);
                    let mut line = Row::new().spacing(12).align_y(Alignment::Center);
                    line = line.push(muted(file_size(a.size)).size(12));
                    if narrow_reader {
                        line = line.push(horizontal_space());
                    }
                    if crate::tools::is_pdf_name(&a.name) || a.content_type.eq_ignore_ascii_case("application/pdf") {
                        line = line.push(
                            button(text("View").size(13).font(theme::MEDIUM))
                                .padding([4, 10])
                                .style(theme::secondary_button)
                                .on_press(Message::ViewPdf(crate::PdfSource::Mail(a.clone()))),
                        );
                    }
                    line = line.push(accent_text("Download").size(13).font(theme::MEDIUM));
                    let line: El<'_> = if narrow_reader { column![name, line].spacing(6).into() } else { row![name, line].spacing(12).align_y(Alignment::Center).into() };
                    list = list.push(
                        button(line)
                        .padding([7, 8])
                        .width(Length::Fill)
                        .style(theme::list_row(false))
                        .on_press(Message::SaveAttachment(a.clone())),
                    );
                }
                content = content.push(column![muted("Attachments").size(12).font(theme::MEDIUM), list].spacing(6));
            }
            for shown in images.iter().filter(|i| i.is_large()) {
                content = content.push(mail_image(shown));
            }
            if !msg.body.is_empty() {
                // Read-only: edits are dropped in update, so this only selects and copies.
                content = content.push(
                    text_editor(&m.body).on_action(Message::MailBody).size(15).line_height(1.55).padding(0).style(theme::reader),
                );
            }
            for shown in images.iter().filter(|i| !i.is_large()) {
                content = content.push(mail_image(shown));
            }
            if m.images.is_loading() {
                content = content.push(loader("Loading images…"));
            }
            if m.images_failed > 0 {
                content = content.push(
                    muted(if m.images_failed == 1 { "1 image couldn't be shown.".to_string() } else { format!("{} images couldn't be shown.", m.images_failed) })
                        .size(13),
                );
            }
            if !msg.links.is_empty() {
                let links = Column::with_children(msg.links.iter().map(|(label, href)| {
                    button(
                        row![
                            accent_text(label.as_str()).size(13).font(theme::MEDIUM).wrapping(text::Wrapping::None),
                            muted(href.as_str()).size(12).wrapping(text::Wrapping::None),
                        ]
                        .spacing(10),
                    )
                    .padding([4, 6])
                    .style(theme::ghost_button)
                    .on_press(Message::OpenInBrowser(href.clone()))
                    .into()
                }))
                .spacing(2);
                content = content.push(horizontal_rule(1).style(theme::hairline)).push(
                    column![muted(format!("Links in this message ({})", msg.links.len())).size(12).font(theme::MEDIUM), links].spacing(6),
                );
            }
            let reader = column![
                written(msg.subject.as_str()).size(21).font(theme::SEMIBOLD),
                {
                    let meta = {
                        let mut meta = column![
                            written(msg.from.as_str()).size(14).font(theme::MEDIUM),
                            muted(if msg.to.is_empty() { "To undisclosed recipients".to_string() } else { format!("To {}", msg.to) }).size(13),
                        ]
                        .spacing(3)
                        .width(Length::Fill);
                        if !msg.cc_list.is_empty() {
                            meta = meta.push(muted(format!("Cc {}", msg.cc_list.iter().map(guc::mail::Mailbox::label).collect::<Vec<_>>().join(", "))).size(13));
                        }
                        meta.push(muted(format_date(&msg.received, true)).size(13))
                    };
                    let actions = row![
                        secondary("Reply", Message::ComposeStart(Compose::Reply)),
                        secondary("Reply all", Message::ComposeStart(Compose::ReplyAll)),
                        secondary("Forward", Message::ComposeStart(Compose::Forward)),
                    ]
                    .spacing(6);
                    let meta = row![avatar(&msg.from, 44.0), meta].spacing(14);
                    let top: El<'_> = if narrow_reader { column![meta, actions].spacing(12).into() } else { row![meta, actions].spacing(12).into() };
                    top
                },
                horizontal_rule(1).style(theme::hairline),
                scrollable(content).style(theme::scroll).height(Length::Fill),
            ]
            .spacing(16)
            .padding(24)
            .height(Length::Fill)
            .max_width(READING_WIDTH);
            container(reader).center_x(Length::Fill).height(Length::Fill).into()
        }
    };

    let composing = m.composing && m.draft.is_some();
    let shown = motion::key((composing, &m.open_id, matches!(m.open, Load::Ready(_)), matches!(m.open, Load::Failed(_))));
    let reader = motion::reveal(shown, motion::CARD, reader);

    // Writing in a narrow window gets the whole width; the list comes back after.
    let mut panes = Row::new().spacing(16).height(Length::Fill);
    if !(m.composing && m.draft.is_some() && narrow_reader) {
        panes = panes.push(container(column![search, list].spacing(6)).width(list_width).height(Length::Fill).padding(10).style(theme::panel));
    }
    panes = panes.push(container(reader).width(Length::Fill).height(Length::Fill).style(theme::panel));
    column![header, panes]
    .spacing(20)
    .into()
}

fn compose(d: &Draft) -> El<'_> {
    let editable = !d.sending;
    let field = |placeholder: &'static str, value: &str, on_input: fn(String) -> Message| -> iced::widget::TextInput<'static, Message> {
        text_input(placeholder, value).on_input_maybe(editable.then_some(on_input)).padding([9, 13]).size(14).style(theme::input).width(Length::Fill)
    };
    let line = |name: &'static str, input: El<'static>| -> El<'static> {
        row![text(name).size(13).font(theme::MEDIUM).width(58), input].spacing(8).align_y(Alignment::Center).into()
    };
    let title = match d.kind {
        Compose::New => "New message",
        Compose::Reply => "Reply",
        Compose::ReplyAll => "Reply all",
        Compose::Forward => "Forward",
    };
    let mut heading = column![text(title).size(21).font(theme::SEMIBOLD)].spacing(3);
    if !d.about.is_empty() {
        heading = heading.push(muted(d.about.as_str()).size(13));
    }

    let mut to = row![field("name@guc.edu.eg", &d.to, Message::ComposeTo).id(COMPOSE_TO)].spacing(8).align_y(Alignment::Center);
    if !d.show_cc {
        to = to.push(button(text("Cc").size(13).font(theme::MEDIUM)).padding([8, 10]).style(theme::ghost_button).on_press_maybe(editable.then_some(Message::ComposeShowCc)));
    }
    let mut fields = column![line("To", to.into())].spacing(8);
    if d.show_cc {
        fields = fields.push(line("Cc", field("", &d.cc, Message::ComposeCc).into()));
    }
    fields = fields.push(line("Subject", field("", &d.subject, Message::ComposeSubject).into()));

    let mut content = column![heading].spacing(14);
    if let Some(e) = &d.error {
        content = content.push(banner(e.clone()));
    }
    content = content.push(fields).push(
        text_editor(&d.body)
            .placeholder("Write your message")
            .on_action(Message::ComposeBody)
            .height(Length::Fill)
            .padding(12)
            .size(15)
            .line_height(1.5)
            .style(theme::editor),
    );
    let note = match d.kind {
        Compose::New => None,
        Compose::Reply | Compose::ReplyAll => Some("The message you're replying to is quoted below your text when it's sent."),
        Compose::Forward => Some("The original message and its attachments are added below your text when it's sent."),
    };
    if let Some(note) = note {
        content = content.push(muted(note).size(12));
    }
    if !d.attachments.is_empty() {
        let mut files = Column::new().spacing(2);
        for (i, f) in d.attachments.iter().enumerate() {
            files = files.push(
                row![
                    text(f.name.as_str()).size(14).width(Length::Fill),
                    muted(file_size(f.bytes.len() as u64)).size(12),
                    button(text("Remove").size(13)).padding([4, 8]).style(theme::ghost_button).on_press_maybe(editable.then_some(Message::ComposeRemove(i))),
                ]
                .spacing(12)
                .align_y(Alignment::Center)
                .padding([2, 8]),
            );
        }
        content = content.push(column![muted(format!("Attachments ({})", file_size(d.attachments_size() as u64))).size(12).font(theme::MEDIUM), files].spacing(6));
    }
    let discard = if d.confirm_discard { "Click again to discard" } else { "Discard" };
    let actions = row![
        button(text("Attach files").size(14)).padding([8, 14]).style(theme::secondary_button).on_press_maybe(editable.then_some(Message::ComposeAttach)),
        horizontal_space(),
        button(text(discard).size(14)).padding([8, 12]).style(theme::ghost_button).on_press_maybe(editable.then_some(Message::ComposeDiscard)),
        button(text(if d.sending { "Sending…" } else { "Send" }).size(14).font(theme::MEDIUM))
            .padding([8, 20])
            .style(theme::primary_button)
            .on_press_maybe(editable.then_some(Message::ComposeSend)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let content = content.push(actions).padding(24).height(Length::Fill).max_width(READING_WIDTH);
    container(content).center_x(Length::Fill).height(Length::Fill).into()
}

fn pdf_viewer<'a>(ws: &'a Workspace, v: &'a crate::PdfView) -> El<'a> {
    let width = v.page_width(ws.pdf_area());
    let ready = matches!(v.doc, Load::Ready(_));
    let pages_note = match &v.doc {
        Load::Ready(doc) => format!("Page {} of {}", v.current_page(width), doc.pages.len()),
        _ => String::new(),
    };
    let zoom_button = |label: &'static str, step: i32| {
        button(text(label).size(15).font(theme::MEDIUM).center()).width(34).padding([5, 0]).style(theme::ghost_button).on_press_maybe(ready.then_some(Message::PdfZoom(step)))
    };
    let header = row![
        icon_button(icons::BACK, "Back", Message::ClosePdf),
        Space::with_width(8),
        column![text(v.source.title()).size(18).font(theme::SEMIBOLD).wrapping(text::Wrapping::None), muted(pages_note).size(12)]
            .spacing(2)
            .width(Length::Fill),
        zoom_button("−", -1),
        button(text(format!("{:.0}%", v.zoom * 100.0)).size(13).width(48).center())
            .padding([6, 0])
            .style(theme::ghost_button)
            .on_press_maybe(ready.then_some(Message::PdfZoom(0))),
        zoom_button("+", 1),
        button(text(if v.saving { "Saving…" } else { "Download" }).size(14))
            .padding([8, 14])
            .style(theme::secondary_button)
            .on_press_maybe((v.bytes.is_some() && !v.saving).then_some(Message::PdfSave)),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let body: El<'a> = match &v.doc {
        Load::Idle | Load::Loading => center(loader("Opening the PDF…")).into(),
        Load::Failed(e) => {
            let download_instead = match &v.source {
                crate::PdfSource::Cms { url, title, .. } => Message::OpenLink(url.clone(), title.clone()),
                crate::PdfSource::Mail(a) => Message::SaveAttachment(a.clone()),
            };
            center(column![banner(e.clone()), row![secondary("Download it instead", download_instead)]].spacing(12).max_width(520)).into()
        }
        Load::Ready(_) => {
            let shown = v.visible(width);
            let mut pages = Column::new().spacing(crate::PDF_GAP).align_x(Alignment::Center);
            for (i, (_, height)) in v.layout(width).into_iter().enumerate() {
                let drawn = shown.contains(&i).then(|| v.pages.get(&i)).flatten();
                let page: El<'a> = match drawn {
                    Some((handle, _)) => image(handle.clone()).width(width).height(height).content_fit(iced::ContentFit::Fill).into(),
                    None => container(if v.failed.contains(&i) { muted("This page couldn't be drawn.").size(13) } else { muted("").size(13) })
                        .center_x(width)
                        .center_y(height)
                        .style(theme::pdf_page)
                        .into(),
                };
                pages = pages.push(page);
            }
            let on_scroll = |vp: scrollable::Viewport| Message::PdfScrolled(vp.absolute_offset().y, vp.bounds().height);
            // Zoomed past the window, the pages scroll sideways too.
            if width > ws.pdf_area() {
                scrollable(container(pages).padding([4, 0]))
                    .id(crate::pdf_scroll_id())
                    .direction(scrollable::Direction::Both { vertical: scrollable::Scrollbar::default(), horizontal: scrollable::Scrollbar::default() })
                    .on_scroll(on_scroll)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            } else {
                scrollable(container(pages).center_x(Length::Fill).padding([4, 0]))
                    .id(crate::pdf_scroll_id())
                    .on_scroll(on_scroll)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            }
        }
    };
    column![header, body].spacing(14).height(Length::Fill).into()
}

fn file_size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{} KB", bytes / 1024),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// A mail image at its natural size, shrunk to fit when the reader is narrower.
fn mail_image(shown: &crate::ShownImage) -> El<'_> {
    container(image(shown.handle.clone()).width(Length::Fill)).max_width(shown.width as f32).into()
}

/// One message in a list. `width` is the room the row has, for cutting long lines.
fn mail_row(m: &guc::mail::Summary, selected: bool, compact: bool, width: f32, height: f32) -> El<'_> {
    let weight = if m.is_read { theme::MEDIUM } else { theme::SEMIBOLD };
    let mut top = row![written(fit(&m.from, width - 150.0, 14.0)).size(14).font(weight).width(Length::Fill)].spacing(8).align_y(Alignment::Center);
    if m.has_attachments {
        top = top.push(icons::muted(icons::CLIP, 14.0));
    }
    let date = format_date(&m.received, false);
    top = top.push(if m.is_read { muted(date).size(12) } else { accent_text(date).size(12) });
    let subject = fit(if m.subject.is_empty() { "(no subject)" } else { m.subject.as_str() }, width - 96.0, 13.0);
    let subject = written(subject).size(13).wrapping(text::Wrapping::None);
    let mut under = row![container(if m.is_read { subject.style(|t: &Theme| text::Style { color: Some(tokens(t).muted) }) } else { subject }).width(Length::Fill).center_y(20).clip(true)]
        .spacing(10)
        .align_y(Alignment::Center);
    if !m.is_read {
        under = under.push(container(Space::new(8, 8)).style(theme::mark(Mood::Accent)));
    }
    let line = row![avatar(&m.from, 38.0), column![top, under].spacing(1)].spacing(12).align_y(Alignment::Center);
    let msg = if compact { Message::Navigate(Screen::Mail) } else { Message::MailOpen(m.id.clone()) };
    button(container(line).center_y(height - 18.0)).padding([8, 10]).width(Length::Fill).clip(true).style(theme::list_row(selected)).on_press(msg).into()
}

fn format_date(iso: &str, long: bool) -> String {
    let Ok(t) = chrono::DateTime::parse_from_rfc3339(iso) else { return iso.to_string() };
    let local = t.with_timezone(&chrono::Local);
    if long {
        return local.format("%A, %-d %B %Y at %H:%M").to_string();
    }
    if local.date_naive() == chrono::Local::now().date_naive() {
        local.format("%H:%M").to_string()
    } else {
        local.format("%-d %b").to_string()
    }
}

// ---------------------------------------------------------------- calculators

fn gpa(ws: &Workspace) -> El<'_> {
    let transcript_ready = ws.transcript_year.as_ref().and_then(|y| ws.transcripts.get(y)).is_some_and(|t| !t.seasons.is_empty());
    let header = page_header(
        "GPA calculator".into(),
        Some("GUC grades run from 0.7 (best) to 6.0. Lower is better, and 5.0 or above is a fail.".into()),
        vec![button(text("Fill from transcript").size(14))
            .padding([8, 14])
            .style(theme::secondary_button)
            .on_press_maybe(transcript_ready.then_some(Message::GpaFromTranscript))
            .into()],
    );

    let head = row![
        muted("Course").size(12).width(Length::Fill),
        muted("Credit hours").size(12).width(110),
        muted("Grade").size(12).width(110),
        Space::with_width(40 + 80),
    ]
    .spacing(10);
    let mut rows = Column::new().spacing(8).push(head);
    for (i, r) in ws.gpa.rows.iter().enumerate() {
        let letter = portal::number(&r.grade).filter(|g| portal::GRADES.contains(g)).map(portal::letter).unwrap_or("");
        rows = rows.push(
            row![
                field("e.g. Databases I", &r.name, move |v| Message::Gpa(GpaMsg::Name(i, v))).width(Length::Fill),
                field("6", &r.hours, move |v| Message::Gpa(GpaMsg::Hours(i, v))).width(110),
                field("1.3", &r.grade, move |v| Message::Gpa(GpaMsg::Grade(i, v))).width(110),
                accent_text(letter).size(14).font(theme::MEDIUM).width(40),
                button(text("Remove").size(13)).padding([6, 10]).style(theme::ghost_button).width(80).on_press(Message::Gpa(GpaMsg::Remove(i))),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
    }
    rows = rows.push(row![secondary("Add course", Message::Gpa(GpaMsg::Add))]);

    let result = match ws.gpa.result() {
        Some((g, hours)) => column![
            muted("Your GPA").size(13),
            row![text(format!("{g:.2}")).size(40).font(theme::SEMIBOLD), accent_text(portal::letter(g)).size(20).font(theme::MEDIUM)]
                .spacing(12)
                .align_y(Alignment::End),
            muted(format!("Across {hours} credit hours")).size(13),
        ]
        .spacing(4),
        None => column![muted("Enter credit hours and a grade between 0.7 and 6.0 to see your GPA.").size(14)],
    };

    column![header, main_and_side(ws, panel(rows), panel(result))].spacing(20).into()
}

fn grade_calc(ws: &Workspace) -> El<'_> {
    let header = page_header(
        "Grade calculator".into(),
        Some("Enter each part of the course with its weight. Leave the score empty for anything not graded yet.".into()),
        vec![],
    );
    let head = row![
        muted("Component").size(12).width(Length::Fill),
        muted("Weight %").size(12).width(100),
        muted("Score").size(12).width(100),
        muted("Out of").size(12).width(100),
        Space::with_width(80),
    ]
    .spacing(10);
    let mut rows = Column::new().spacing(8).push(head);
    for (i, p) in ws.calc.parts.iter().enumerate() {
        rows = rows.push(
            row![
                field("e.g. Quizzes", &p.name, move |v| Message::Calc(CalcMsg::Name(i, v))).width(Length::Fill),
                field("15", &p.weight, move |v| Message::Calc(CalcMsg::Weight(i, v))).width(100),
                field("—", &p.score, move |v| Message::Calc(CalcMsg::Score(i, v))).width(100),
                field("—", &p.out_of, move |v| Message::Calc(CalcMsg::OutOf(i, v))).width(100),
                button(text("Remove").size(13)).padding([6, 10]).style(theme::ghost_button).width(80).on_press(Message::Calc(CalcMsg::Remove(i))),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
    }
    rows = rows.push(row![secondary("Add component", Message::Calc(CalcMsg::Add))]);

    // Filling in from the grades page saves typing scores the portal already has.
    let fill: El<'_> = match &ws.grades {
        Load::Ready(courses) if !courses.is_empty() => {
            let names: Vec<String> = courses.iter().map(|c| c.course.clone()).collect();
            row![
                muted("Fill in from your grades").size(13),
                pick_list(names, None::<String>, |c| Message::Calc(CalcMsg::Fill(c))).placeholder("Choose a course").padding([8, 12]).text_size(14).width(Length::Fill).style(theme::select),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into()
        }
        Load::Loading => muted("Loading your grades so you can fill a course in…").size(13).into(),
        _ => Space::with_height(0).into(),
    };
    let rows = column![fill, rows].spacing(16);

    let s = ws.calc.summary();
    let mut summary = column![].spacing(10);
    if (s.total_weight - 100.0).abs() > 0.01 {
        summary = summary.push(banner(format!("Weights add up to {:.0}%, not 100%.", s.total_weight)));
    }
    let pair = |a: El<'static>, b: El<'static>| {
        row![container(a).width(Length::FillPortion(1)), container(b).width(Length::FillPortion(1))].spacing(16)
    };
    summary = summary
        .push(pair(stat("Secured so far", format!("{:.1}%", s.earned)), stat("Still open", format!("{:.1}%", s.remaining))))
        .push(pair(
            stat("Best possible", format!("{:.1}%", s.best_possible().min(s.total_weight))),
            stat("Average on graded work", s.standing().map(|v| format!("{v:.1}%")).unwrap_or_else(|| "—".into())),
        ));
    if s.graded_weight > 0.0 && s.remaining > 0.0 {
        summary = summary.push(muted(format!(
            "Keeping your current average on the remaining {:.0}% would finish the course at about {:.1}%.",
            s.remaining,
            s.earned + s.remaining * s.standing().unwrap_or(0.0) / 100.0
        )).size(14));
    }
    if s.remaining > 0.0 {
        let mut table = Column::new().spacing(6).push(subheading("What you need on the rest")).push(
            muted(format!("Average needed on the {:.0}% not graded yet (usually the final) for each grade, on GUC's usual cut-offs.", s.remaining)).size(12),
        );
        for (letter, cutoff) in tools::LETTER_CUTOFFS {
            let Some(need) = s.needed(cutoff) else { continue };
            let (value, faded) = if need <= 0.0 {
                ("Secured".to_string(), true)
            } else if need > 100.0 {
                ("Out of reach".to_string(), true)
            } else {
                (format!("{need:.1}%"), false)
            };
            table = table.push(
                row![
                    text(letter).size(14).font(theme::SEMIBOLD).width(48),
                    muted(format!("{cutoff:.0}%+")).size(12).width(Length::Fill),
                    if faded { muted(value).size(14) } else { text(value).size(14).font(theme::MEDIUM) },
                ]
                .align_y(Alignment::Center),
            );
        }
        summary = summary.push(Space::with_height(4)).push(table);
    }

    column![header, main_and_side(ws, panel(rows), panel(summary))].spacing(20).into()
}

// ---------------------------------------------------------------- settings

fn settings<'a>(app: &'a App, ws: &'a Workspace) -> El<'a> {
    let per_line = if ws.content_width() >= 1180.0 { AppTheme::ALL.len() } else { 5 };
    let mut picker = Column::new().spacing(8);
    let mut cards = AppTheme::ALL.into_iter().map(|choice| theme_choice(choice, app.settings.theme == choice));
    loop {
        let line: Vec<El<'a>> = cards.by_ref().take(per_line).collect();
        if line.is_empty() {
            break;
        }
        let missing = per_line - line.len();
        picker = picker.push(Row::with_children(line).extend((0..missing).map(|_| Space::with_width(Length::FillPortion(1)).into())).spacing(8));
    }

    let account = column![
            subheading("Account"),
            text(format!("Signed in as {}", ws.client.0.username())).size(14),
            muted("Signing out also removes the saved password from this computer.").size(13),
            row![secondary("Sign out", Message::SignOut)],
        ].spacing(10);
    let mut downloads = column![
            subheading("Downloads"),
            muted("Course files and mail attachments are saved here.").size(13),
            text(app.settings.downloads().display().to_string()).size(14).font(theme::MEDIUM),
            row![
                button(text(if app.picking_folder { "Choosing…" } else { "Change folder…" }).size(14))
                    .padding([8, 14])
                    .style(theme::secondary_button)
                    .on_press_maybe((!app.picking_folder).then_some(Message::ChooseDownloadFolder)),
                ghost("Open folder", Message::OpenDownloadFolder),
            ]
            .spacing(8),
        ].spacing(10);
    if let Some(e) = &app.folder_error {
        downloads = downloads.push(banner(e.clone()));
    }
    let background = column![
            subheading("In the background"),
            muted("Closing the window keeps GUC Station running in the notification area by the clock. Right-click its icon there to quit.").size(13),
            switch("Start with Windows", app.settings.start_on_boot, Message::StartOnBootToggled),
            switch("Notify me about new mail and portal notifications", app.settings.notifications, Message::NotificationsToggled),
        ].spacing(10);
    let privacy = column![
            subheading("Privacy"),
            muted("GUC Station talks only to apps.guc.edu.eg, cms.guc.edu.eg and mail.guc.edu.eg. Your grades, mail and password never pass through any other server. Checking for updates contacts GitHub: about once a day while automatic checks are on, and whenever you press the button.").size(14),
        ].spacing(10);
    let updates = column![
            subheading("Updates"),
            text(format!("Version {}", update::CURRENT)).size(14),
            muted("New versions are published on GitHub. Updating downloads the new version, checks it, and restarts the app.").size(13),
            switch("Check for updates automatically", app.settings.auto_update_check, Message::AutoUpdateToggled),
            row![secondary("Check for updates", Message::CheckForUpdates)],
        ].spacing(10);
    let troubleshooting = column![
            subheading("Troubleshooting"),
            muted("Saves copies of the portal and CMS pages this app reads, so a screen that looks wrong can be fixed against the real page. They include your personal details and stay on this computer unless you share them.").size(14),
            row![button(text(if ws.saving_pages { "Saving pages…" } else { "Save pages for troubleshooting" }).size(14))
                .padding([8, 14])
                .style(theme::secondary_button)
                .on_press_maybe((!ws.saving_pages).then_some(Message::SaveDiagnostics))],
        ].spacing(10);

    column![
        page_header("Settings".into(), None, vec![]),
        panel(column![subheading("Theme"), picker].spacing(12)),
        card_grid(vec![account.into(), background.into(), downloads.into(), updates.into(), privacy.into(), troubleshooting.into()], ws.columns(340.0)),
    ]
    .spacing(COLUMN_GAP)
    .into()
}

/// A picker card: a tiny drawing of the app in that theme's own colours.
fn theme_choice<'a>(choice: AppTheme, selected: bool) -> El<'a> {
    let t = tokens(&choice.build());
    let bar = |w: f32, h: f32, color| container(Space::new(w, h)).style(theme::swatch(color, 2.0, None));
    let preview = container(
        row![
            container(column![bar(14.0, 4.0, t.rail_muted), bar(14.0, 4.0, t.accent), bar(14.0, 4.0, t.rail_muted)].spacing(5))
                .padding([9, 6])
                .height(Length::Fill)
                .style(theme::swatch(t.rail, 0.0, None)),
            container(column![bar(44.0, 5.0, t.text), bar(28.0, 4.0, t.muted), bar(22.0, 8.0, t.accent)].spacing(6))
                .padding(8)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(theme::swatch(t.surface, 4.0, None)),
        ]
        .spacing(6),
    )
    .padding(iced::Padding { top: 5.0, bottom: 5.0, left: 2.0, right: 6.0 })
    .width(Length::Fill)
    .height(66)
    .clip(true)
    .style(theme::swatch(t.bg, 6.0, Some(t.border)));
    button(column![preview, text(choice.name()).size(13).font(if selected { theme::SEMIBOLD } else { theme::REGULAR })].spacing(7))
        .padding(8)
        .width(Length::FillPortion(1))
        .style(theme::theme_card(selected))
        .on_press(Message::ThemePicked(choice))
        .into()
}

// ---------------------------------------------------------------- pieces

pub(crate) fn page_header<'a>(title: String, subtitle: Option<String>, actions: Vec<El<'a>>) -> El<'a> {
    let mut titles = column![text(title).size(28).font(theme::SEMIBOLD)].spacing(4);
    if let Some(s) = subtitle {
        titles = titles.push(muted(s).size(14));
    }
    row![titles.width(Length::Fill), Row::with_children(actions).spacing(8)].align_y(Alignment::Center).spacing(16).into()
}

/// Renders a `Load` state: `f` draws the loaded value and `placeholder` its
/// shape until then. Each fades in from `ground`, what it sits on.
pub(crate) fn loaded<'a, T>(load: &'a Load<T>, ground: motion::Ground, placeholder: impl FnOnce() -> El<'a>, retry: Message, f: impl FnOnce(&'a T) -> El<'a>) -> El<'a> {
    let (state, shown) = match load {
        Load::Idle | Load::Loading => ("loading", placeholder()),
        Load::Failed(e) => ("failed", column![banner(e.clone()), row![secondary("Try again", retry)]].spacing(10).into()),
        Load::Ready(v) => ("ready", f(v)),
    };
    motion::reveal(state.into(), ground, shown)
}

/// A placeholder for something that takes a while, under the train and why.
pub(crate) fn slow<'a>(why: &'static str, placeholder: El<'a>) -> El<'a> {
    column![loader(why), placeholder].spacing(16).into()
}

/// Cards in an even grid: equal widths, and every card in a row as tall as
/// the tallest. Four cards use four or two columns, never three with one
/// left over.
fn card_grid<'a>(cards: Vec<El<'a>>, columns: usize) -> El<'a> {
    let columns = match columns.min(cards.len()) {
        n if n >= 4 => 4,
        n if n >= 2 => 2,
        _ => 1,
    };
    card_rows(cards.into_iter().map(panel).collect(), columns)
}

pub(crate) fn panel<'a>(content: impl Into<El<'a>>) -> El<'a> {
    container(content).padding(20).width(Length::Fill).style(theme::panel).into()
}

/// Something that went wrong, said where it did.
pub(crate) fn banner<'a>(msg: String) -> El<'a> {
    container(text(msg).size(14)).padding([10, 14]).width(Length::Fill).style(theme::banner_error).into()
}

pub(crate) fn stat<'a>(label: &'a str, value: String) -> El<'a> {
    column![muted(label).size(13), text(value).size(24).font(theme::SEMIBOLD)].spacing(4).into()
}

/// Text someone else wrote, which can be in Arabic: shaped in full, with other
/// fonts filling in for letters IBM Plex Sans doesn't have.
pub(crate) fn written<'a>(s: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(s).shaping(text::Shaping::Advanced)
}

/// A short status on a tinted pill.
pub(crate) fn badge<'a>(label: impl text::IntoFragment<'a>, mood: Mood) -> El<'a> {
    container(text(label).size(12).font(theme::SEMIBOLD).wrapping(text::Wrapping::None)).padding([2, 9]).style(theme::badge(mood)).into()
}

/// A course's code in its colour, e.g. "DMET" over "703". Without a code, a bell.
pub(crate) fn course_tile<'a>(code: &str) -> El<'a> {
    let split = code.find(|c: char| c.is_ascii_digit()).unwrap_or(code.len());
    let (letters, digits) = (code[..split].trim().to_string(), code[split..].trim().to_string());
    let tone = theme::tone(code);
    let inside: El<'a> = if code.is_empty() {
        icons::muted(icons::BELL, 20.0).into()
    } else {
        let mut lines = Column::new().align_x(Alignment::Center);
        if !letters.is_empty() {
            lines = lines.push(text(letters).size(11).font(theme::MEDIUM).line_height(1.15).wrapping(text::Wrapping::None));
        }
        if !digits.is_empty() {
            lines = lines.push(text(digits).size(15).font(theme::SEMIBOLD).line_height(1.15).wrapping(text::Wrapping::None));
        }
        lines.into()
    };
    let tile = container(inside).center_x(50).center_y(42).clip(true);
    if code.is_empty() { tile.style(theme::initials).into() } else { tile.style(theme::tile(tone)).into() }
}

/// Someone's initials on a small square.
pub(crate) fn avatar<'a>(name: &str, size: f32) -> El<'a> {
    let letters = initials(name);
    // A lone Arabic letter neither reads as a name nor centres, so those get a figure.
    let inside: El<'a> = if letters.is_ascii() && !letters.is_empty() {
        text(letters).size(size * 0.37).font(theme::SEMIBOLD).wrapping(text::Wrapping::None).into()
    } else {
        icons::icon(icons::PERSON, size * 0.55).into()
    };
    container(inside)
        .center_x(size)
        .center_y(size)
        .style(theme::initials)
        .into()
}

/// "Dina Waref Lamei" -> "DL", "ahmed.ali" -> "AA".
fn initials(name: &str) -> String {
    let words: Vec<char> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|w| w.chars().next())
        .filter(|c| c.is_alphabetic())
        .collect();
    let picked = match words.as_slice() {
        [] => return name.trim().chars().next().map(String::from).unwrap_or_default(),
        [one] => vec![*one],
        [first, .., last] => vec![*first, *last],
    };
    picked.into_iter().flat_map(char::to_uppercase).collect()
}

/// A mark with a solid bar under it, as long as the share earned.
pub(crate) fn score<'a>(label: String, share: Option<f32>, width: f32) -> El<'a> {
    const BAR: f32 = 5.0;
    let share = share.unwrap_or(0.0);
    let bar = motion::bar(width, BAR, share, theme::score_mood(share));
    let label = text(label).size(15).font(theme::SEMIBOLD).wrapping(text::Wrapping::None);
    column![container(label).align_right(width), bar].spacing(5).into()
}

/// A course's code as one solid line, e.g. "DMET 703".
pub(crate) fn code_badge<'a>(code: &str) -> El<'a> {
    container(text(code.to_string()).size(12).font(theme::SEMIBOLD).wrapping(text::Wrapping::None)).padding([2, 7]).style(theme::tile(theme::tone(code))).into()
}

/// Cuts text that won't fit on one line of `width`, going by the font's average letter.
pub(crate) fn fit(s: &str, width: f32, size: f32) -> String {
    let room = (width / (size * 0.53)).max(4.0) as usize;
    if s.chars().count() <= room {
        return s.to_string();
    }
    let cut: String = s.chars().take(room - 1).collect();
    format!("{}…", cut.trim_end())
}

/// An on/off setting. Clicking its label switches it too.
fn switch<'a>(label: &'a str, on: bool, msg: fn(bool) -> Message) -> El<'a> {
    button(row![motion::Switch { on }, text(label).size(14)].spacing(10).align_y(Alignment::Center))
        .padding([2, 0])
        .style(theme::plain_button)
        .on_press(msg(!on))
        .into()
}

/// A button with an icon before its label.
pub(crate) fn icon_button<'a>(icon: Icon, label: &'a str, msg: Message) -> El<'a> {
    button(row![icons::icon(icon, 16.0), text(label).size(14)].spacing(8).align_y(Alignment::Center))
        .padding([8, 14])
        .style(theme::secondary_button)
        .on_press(msg)
        .into()
}

pub(crate) fn refresh<'a>() -> El<'a> {
    icon_button(icons::REFRESH, "Refresh", Message::Refresh)
}

/// The link in a card's corner to the full page.
pub(crate) fn see_all<'a>(msg: Message) -> El<'a> {
    button(row![text("See all").size(14).font(theme::MEDIUM), icons::accent(icons::CHEVRON, 14.0)].spacing(3).align_y(Alignment::Center))
        .padding(0)
        .style(theme::link_button)
        .on_press(msg)
        .into()
}

/// Cards in reading order, left to right, as tall as the tallest in their row.
pub(crate) fn card_rows<'a>(cards: Vec<El<'a>>, columns: usize) -> El<'a> {
    let columns = columns.clamp(1, cards.len().max(1));
    let mut grid = Column::new().spacing(COLUMN_GAP).width(Length::Fill);
    let mut cards = cards.into_iter().peekable();
    while cards.peek().is_some() {
        grid = grid.push(crate::equal_row::EqualRow::new(cards.by_ref().take(columns).collect(), columns, COLUMN_GAP));
    }
    grid.into()
}

fn field<'a>(placeholder: &'a str, value: &'a str, on_input: impl Fn(String) -> Message + 'a) -> iced::widget::TextInput<'a, Message> {
    text_input(placeholder, value).on_input(on_input).padding([9, 13]).size(14).style(theme::input)
}

pub(crate) fn secondary<'a>(label: &'a str, msg: Message) -> El<'a> {
    button(text(label).size(14)).padding([8, 14]).style(theme::secondary_button).on_press(msg).into()
}

pub(crate) fn ghost<'a>(label: &'a str, msg: Message) -> El<'a> {
    button(text(label).size(14)).padding([8, 12]).style(theme::ghost_button).on_press(msg).into()
}

pub(crate) fn link<'a>(label: &'a str, msg: Message) -> El<'a> {
    button(text(label).size(14).font(theme::MEDIUM)).padding(0).style(theme::link_button).on_press(msg).into()
}

pub(crate) fn subheading<'a>(s: &'a str) -> iced::widget::Text<'a> {
    text(s).size(16).font(theme::SEMIBOLD)
}

fn label<'a>(s: &'a str) -> iced::widget::Text<'a> {
    text(s).size(13).font(theme::MEDIUM)
}

pub(crate) fn muted<'a>(s: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(s).style(|t: &Theme| text::Style { color: Some(tokens(t).muted) })
}

pub(crate) fn accent_text<'a>(s: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(s).style(|t: &Theme| text::Style { color: Some(tokens(t).link) })
}

/// "ahmed.ali" -> "Ahmed".
fn display_name(username: &str) -> String {
    let first = username.split(['.', '_', ' ']).next().unwrap_or(username);
    let mut c = first.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

