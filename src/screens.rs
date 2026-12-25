//! Screens built on parsed portal data (guc::academic) rather than raw tables:
//! the week schedule, today's classes, exams, grades, attendance and CMS.

use crate::icons;
use crate::motion::{self, button};
use crate::notice;
use crate::skeleton;
use crate::theme::{self, Mood, SlotState, tokens};
use crate::views::{
    COLUMN_GAP, WIDE_PAGE, accent_text, badge, banner, card_rows, code_badge, course_tile, fit, icon_button, loaded, loader, masonry, muted, page_header, panel, refresh, score, secondary,
    see_all, slow, subheading,
};
use crate::tools;
use crate::{Load, Message, PdfSource, Screen, Workspace};
use chrono::{Datelike, Local, NaiveDate, NaiveTime};
use guc::academic::{AbsenceLevel, Class, CmsCourse, CmsWeek, CourseAttendance, CourseGrades, Exam, Quiz, Schedule, short_number as trim};
use guc::portal::Section;
use iced::widget::{Column, Row, Space, column, container, horizontal_rule, horizontal_space, row, text, text_input, tooltip};
use iced::{Alignment, Element, Length, Theme};

type El<'a> = Element<'a, Message>;

/// GUC's teaching week. Friday is off.
const WEEK: [&str; 6] = ["Saturday", "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday"];
const MIN_SLOT_HEIGHT: f32 = 78.0;
const MAX_SLOT_HEIGHT: f32 = 170.0;
/// Tall enough to also fit the full course name.
const SLOT_WITH_TITLE: f32 = 92.0;

fn portal_actions(ws: &Workspace, s: Section) -> Vec<El<'_>> {
    vec![refresh(), icon_button(icons::EXTERNAL, "Open on portal", Message::OpenInBrowser(ws.sections[&s].to_string()))]
}

/// The section page's load state, until there's something parsed to show.
fn while_loading<'a>(ws: &'a Workspace, s: Section, placeholder: El<'a>) -> El<'a> {
    match ws.page(s) {
        Load::Failed(e) => motion::reveal("failed".into(), motion::PAGE, column![banner(e.clone()), secondary("Try again", Message::Refresh)].spacing(10)),
        _ => motion::reveal("loading".into(), motion::PAGE, placeholder),
    }
}

/// What `while_loading` was standing in for.
fn ready(content: El<'_>) -> El<'_> {
    motion::reveal("ready".into(), motion::PAGE, content)
}

// ---------------------------------------------------------------- schedule

fn kind_label(kind: &str) -> &str {
    match kind {
        "Tut" => "Tutorial",
        "Lab" => "Lab",
        "Lecture" => "Lecture",
        other => other,
    }
}

/// Below this page width, class slots are too narrow for whole words like "Tutorial".
const NARROW_WEEK: f32 = 820.0;

fn period_bounds(period: &str) -> Option<(NaiveTime, NaiveTime)> {
    let (a, b) = period.split_once('-')?;
    Some((NaiveTime::parse_from_str(a.trim(), "%H:%M").ok()?, NaiveTime::parse_from_str(b.trim(), "%H:%M").ok()?))
}

fn day_slots<'a>(s: &'a Schedule, day: &str) -> Option<&'a Vec<Vec<Class>>> {
    s.days.iter().find(|d| d.name.eq_ignore_ascii_case(day)).map(|d| &d.slots)
}

fn today_name() -> String {
    Local::now().format("%A").to_string()
}

/// Index of the period running now, or else the next one today.
fn live_period(s: &Schedule) -> (Option<usize>, Option<usize>) {
    let now = Local::now().time();
    let mut current = None;
    let mut next = None;
    for (i, p) in s.periods.iter().enumerate() {
        let Some((start, end)) = period_bounds(p) else { continue };
        if start <= now && now < end {
            current = Some(i);
        } else if start > now && next.is_none() {
            next = Some(i);
        }
    }
    (current, next)
}

pub fn schedule(ws: &Workspace) -> El<'_> {
    let header = page_header("Class schedule".into(), None, portal_actions(ws, Section::Schedule));
    // The week fills the window: six rows share the height left under the header.
    let slot_height = ((ws.size.height - 56.0 - 36.0 - 20.0 - 40.0 - 44.0) / WEEK.len() as f32 - 8.0).clamp(MIN_SLOT_HEIGHT, MAX_SLOT_HEIGHT);
    let Some(s) = &ws.schedule else { return column![header, while_loading(ws, Section::Schedule, skeleton::week(slot_height))].spacing(20).into() };
    if s.is_empty() {
        return column![header, ready(panel(muted("The portal has no classes on your schedule.").size(14)))].spacing(20).into();
    }

    let today = today_name();
    let (current, next) = live_period(s);
    let periods = s.periods.len().max(s.days.iter().map(|d| d.slots.len()).max().unwrap_or(0));
    let ordinal = ["1st", "2nd", "3rd", "4th", "5th", "6th", "7th", "8th"];

    let mut head = Row::new().spacing(8).push(Space::with_width(96));
    for i in 0..periods {
        let time = s.periods.get(i).map(|p| p.replace('-', "–")).unwrap_or_default();
        head = head.push(
            column![
                text(ordinal.get(i).copied().unwrap_or("")).size(12).font(theme::MEDIUM),
                muted(time).size(12),
            ]
            .spacing(2)
            .width(Length::FillPortion(1)),
        );
    }

    let mut grid = Column::new().spacing(8).push(head);
    for day in WEEK {
        let is_today = day == today;
        let slots = day_slots(s, day);
        let label = if is_today {
            column![accent_text(day).size(14).font(theme::SEMIBOLD), accent_text("Today").size(12)].spacing(2)
        } else {
            column![text(day).size(14).font(theme::MEDIUM)]
        };
        let mut r = Row::new().spacing(8).push(container(label).width(96).height(slot_height).align_y(Alignment::Center));
        for i in 0..periods {
            let classes = slots.and_then(|sl| sl.get(i)).map(Vec::as_slice).unwrap_or(&[]);
            let state = if is_today { slot_state(s, i, current, next) } else { SlotState::Plain };
            r = r.push(slot_cell(classes, state, slot_height, ws.content_width() < NARROW_WEEK));
        }
        grid = grid.push(r);
    }

    column![header, ready(panel(grid))].spacing(20).into()
}

/// Where a period of today stands right now.
fn slot_state(s: &Schedule, period: usize, current: Option<usize>, next: Option<usize>) -> SlotState {
    let over = s.periods.get(period).and_then(|p| period_bounds(p)).is_some_and(|(_, end)| end <= Local::now().time());
    if current == Some(period) {
        SlotState::Now
    } else if current.is_none() && next == Some(period) {
        SlotState::Next
    } else if over {
        SlotState::Finished
    } else {
        SlotState::Plain
    }
}

fn slot_cell(classes: &[Class], state: SlotState, height: f32, narrow: bool) -> El<'_> {
    if classes.is_empty() {
        return container(Space::new(Length::Fill, Length::Fill))
            .width(Length::FillPortion(1))
            .height(height)
            .style(theme::slot_free)
            .into();
    }
    let body = Column::with_children(classes.iter().map(|c| {
        let kind = if narrow { c.kind.as_str() } else { kind_label(&c.kind) };
        let mut content = column![slot_code(&c.code, state)].spacing(5);
        // Two classes in a short slot show only their codes; the rest is in the tooltip.
        if height >= SLOT_WITH_TITLE || classes.len() == 1 {
            content = content.push(text(format!("{kind} · {}", c.room)).size(12).style(theme::slot_detail(state)));
        }
        if height >= SLOT_WITH_TITLE && !c.title.is_empty() && classes.len() == 1 {
            content = content.push(text(c.title.as_str()).size(12).line_height(1.2));
        }
        class_tip(c, content.into())
    }))
    .spacing(6);
    container(body)
        .padding([9, 12])
        .width(Length::FillPortion(1))
        .height(height)
        .clip(true)
        .style(theme::slot_class(state))
        .into()
}

/// The course code on a slot: its colour, or plain where the slot itself says more.
fn slot_code<'a>(code: &str, state: SlotState) -> El<'a> {
    match state {
        SlotState::Now | SlotState::Finished => text(code.to_string()).size(13).font(theme::SEMIBOLD).line_height(iced::Pixels(20.0)).into(),
        _ => code_badge(code),
    }
}

/// Everything about the class, on hover.
fn class_tip<'a>(c: &Class, content: El<'a>) -> El<'a> {
    let tip = [c.title.as_str(), kind_label(&c.kind), c.room.as_str(), c.group.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    tooltip(content, container(text(tip).size(12)).padding([6, 10]).style(theme::dialog), tooltip::Position::Top).into()
}

/// Width of the next-exam card beside Home's day.
pub const NEXT_EXAM_WIDTH: f32 = 320.0;
const STRIP_SLOT: f32 = 106.0;
/// Height of Home's day card once the schedule is in: the slots, a heading and padding.
pub const DAY_STRIP: f32 = STRIP_SLOT + 22.0 + 14.0 + 40.0;

/// Home's day: every period side by side, with the class on now filled in. On
/// a day without classes it shows the next day that has some.
pub fn day_strip(ws: &Workspace) -> El<'_> {
    let full_week = see_all(Message::Navigate(Screen::Section(Section::Schedule)));
    let Some(s) = &ws.schedule else {
        let body: El<'_> = match ws.page(Section::Schedule) {
            Load::Failed(_) => muted("Couldn't load your schedule.").size(14).into(),
            _ => skeleton::day(STRIP_SLOT),
        };
        let body = motion::reveal("loading".into(), motion::CARD, body);
        return panel(column![row![subheading("Today"), horizontal_space(), full_week], body].spacing(14));
    };
    let today = today_name();
    let busy = |day: &str| day_slots(s, day).is_some_and(|sl| sl.iter().any(|c| !c.is_empty()));
    let (day, heading, note) = if busy(&today) {
        (Some(today.as_str()), "Today", None)
    } else {
        match next_class_day(s, &today) {
            Some(day) => (Some(day), day, Some("No classes today. This is your next class day.")),
            None => (None, "Today", Some("No classes on your schedule.")),
        }
    };
    let is_today = day == Some(today.as_str());
    let mut head = row![subheading(heading).line_height(iced::Pixels(22.0))].spacing(10).align_y(Alignment::Center);
    if let Some(note) = note {
        head = head.push(muted(note).size(13));
    }
    let head = head.push(horizontal_space()).push(full_week);
    let Some(slots) = day.and_then(|d| day_slots(s, d)) else { return panel(head) };

    let (current, next) = live_period(s);
    let periods = s.periods.len().max(slots.len());
    // What a slot can say depends on how wide it is.
    let beside = if ws.content_width() >= WIDE_PAGE && !upcoming_exams(ws).is_empty() { NEXT_EXAM_WIDTH + COLUMN_GAP } else { 0.0 };
    let slot_width = (ws.content_width() - beside - 40.0 + 8.0) / periods.max(1) as f32 - 8.0;
    let (narrow, roomy) = (slot_width < 135.0, slot_width >= 225.0);
    let mut strip = Row::new().spacing(8);
    for i in 0..periods {
        let state = if is_today { slot_state(s, i, current, next) } else { SlotState::Plain };
        let time = s.periods.get(i).map(|p| p.replace('-', "–")).unwrap_or_default();
        let classes = slots.get(i).map(Vec::as_slice).unwrap_or(&[]);
        let cell: El<'_> = match classes.first() {
            None => container(column![muted(time).size(12), muted("Free").size(13)].spacing(5))
                .padding([11, 13])
                .width(Length::FillPortion(1))
                .height(STRIP_SLOT)
                .style(theme::slot_free)
                .into(),
            Some(c) => {
                let tag = match state {
                    SlotState::Now => "Now",
                    SlotState::Next => "Next",
                    _ => "",
                };
                // The tag leaves no room for both times in a narrow slot.
                let time = if narrow && !tag.is_empty() { time.split('–').next().unwrap_or_default().to_string() } else { time };
                let kind = if roomy { kind_label(&c.kind) } else { c.kind.as_str() };
                let more = if classes.len() > 1 { format!(" +{}", classes.len() - 1) } else { String::new() };
                let place = text(format!("{kind} · {}{more}", c.room)).size(12).style(theme::slot_detail(state)).wrapping(text::Wrapping::None);
                // The name over a code badge, or only the code where the name doesn't fit.
                let (middle, bottom): (El<'_>, El<'_>) = if narrow || c.title.is_empty() {
                    (container(slot_code(&c.code, state)).height(34).into(), place.into())
                } else {
                    let short = c.code.rsplit(' ').next().unwrap_or(&c.code);
                    (
                        text(c.title.as_str()).size(14).font(theme::SEMIBOLD).line_height(1.2).height(34).into(),
                        row![slot_code(if roomy { &c.code } else { short }, state), place].spacing(8).align_y(Alignment::Center).into(),
                    )
                };
                let content = column![
                    row![text(time).size(12).style(theme::slot_detail(state)).width(Length::Fill), text(tag).size(12).font(theme::SEMIBOLD)],
                    middle,
                    bottom,
                ]
                .spacing(5);
                container(class_tip(c, content.into()))
                    .padding([11, 13])
                    .width(Length::FillPortion(1))
                    .height(STRIP_SLOT)
                    .clip(true)
                    .style(theme::slot_class(state))
                    .into()
            }
        };
        strip = strip.push(cell);
    }
    panel(column![head, motion::reveal("ready".into(), motion::CARD, strip)].spacing(14))
}

fn next_class_day(s: &Schedule, today: &str) -> Option<&'static str> {
    let start = WEEK.iter().position(|d| *d == today).map(|i| i + 1).unwrap_or(0);
    (0..WEEK.len())
        .map(|k| WEEK[(start + k) % WEEK.len()])
        .find(|d| day_slots(s, d).is_some_and(|sl| sl.iter().any(|c| !c.is_empty())))
}

// ---------------------------------------------------------------- exams

/// Exams from today on, soonest first. Ones without a readable date are left out.
fn upcoming_exams(ws: &Workspace) -> Vec<&Exam> {
    let today = Local::now().date_naive();
    let mut list: Vec<&Exam> = ws.exams.iter().flatten().filter(|e| e.date.is_some_and(|d| d >= today)).collect();
    list.sort_by(|a, b| (a.date, &a.start).cmp(&(b.date, &b.start)));
    list
}

/// Home's countdown to the next exam, the same height as the day beside it.
/// Nothing at all when none is coming up, which is most of the semester.
pub fn next_exam(ws: &Workspace) -> Option<El<'_>> {
    let upcoming = upcoming_exams(ws);
    let e = *upcoming.first()?;
    let date = e.date?;
    let when = match (date - Local::now().date_naive()).num_days() {
        0 => "Today".to_string(),
        1 => "Tomorrow".to_string(),
        n => format!("In {n} days"),
    };
    let name = if e.course.is_empty() { e.code.as_str() } else { e.course.as_str() };
    let head = row![subheading("Next exam").line_height(iced::Pixels(22.0)), badge(when, Mood::Accent), horizontal_space(), see_all(Message::Navigate(Screen::Section(Section::Exams)))]
        .spacing(10)
        .align_y(Alignment::Center);
    let course = row![
        course_tile(&e.code),
        column![
            text(fit(name, 215.0, 14.0)).size(14).font(theme::SEMIBOLD).wrapping(text::Wrapping::None),
            muted(format!("{} · {}–{}", date.format("%a %-d %b"), e.start, e.end)).size(12),
        ]
        .spacing(3),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let place = row![
        column![muted("Hall").size(12), text(fit(&e.hall, 170.0, 14.0)).size(14).font(theme::MEDIUM)].spacing(2).width(Length::Fill),
        column![muted("Seat").size(12), text(e.seat.as_str()).size(14).font(theme::SEMIBOLD)].spacing(2).width(60),
    ];
    Some(panel(container(column![head, course, place].spacing(14)).height(DAY_STRIP - 40.0)))
}

pub fn exams(ws: &Workspace) -> El<'_> {
    let header = page_header("Exam schedule".into(), None, portal_actions(ws, Section::Exams));
    let Some(list) = &ws.exams else { return column![header, while_loading(ws, Section::Exams, skeleton::exams())].spacing(20).into() };
    if list.is_empty() {
        return column![header, ready(panel(muted("No exam seats have been published yet.").size(14)))].spacing(20).into();
    }
    let today = Local::now().date_naive();
    let mut upcoming: Vec<&Exam> = list.iter().filter(|e| e.date.is_none_or(|d| d >= today)).collect();
    let mut done: Vec<&Exam> = list.iter().filter(|e| e.date.is_some_and(|d| d < today)).collect();
    upcoming.sort_by_key(|e| e.date);
    done.sort_by_key(|e| std::cmp::Reverse(e.date));

    let mut groups = Vec::new();
    if !upcoming.is_empty() {
        groups.push((exam_group("Coming up", &upcoming, today, false), upcoming.len()));
    }
    if !done.is_empty() {
        groups.push((exam_group("Done", &done, today, true), done.len()));
    }
    column![header, masonry(groups, ws.columns(640.0))].spacing(20).into()
}

fn exam_group<'a>(title: &'a str, list: &[&'a Exam], today: NaiveDate, past: bool) -> El<'a> {
    let mut rows = Column::new().spacing(0);
    for (n, e) in list.iter().enumerate() {
        if n > 0 {
            rows = rows.push(horizontal_rule(1).style(theme::hairline));
        }
        rows = rows.push(exam_row(e, today, past));
    }
    panel(column![subheading(title), rows].spacing(8))
}

fn exam_row(e: &Exam, today: NaiveDate, past: bool) -> El<'_> {
    let (day, month) = e.date.map(|d| (d.day().to_string(), d.format("%b").to_string())).unwrap_or_default();
    let when = match e.date.map(|d| (d - today).num_days()) {
        Some(0) => "Today".to_string(),
        Some(1) => "Tomorrow".to_string(),
        Some(n) if n > 1 => format!("In {n} days"),
        _ => e.day.clone(),
    };
    let fade = move |t: &Theme| {
        let k = tokens(t);
        text::Style { color: Some(if past { k.muted } else { k.text }) }
    };
    let date_block = container(
        column![text(day).size(20).font(theme::SEMIBOLD).line_height(1.1), text(month).size(12).line_height(1.2)].align_x(Alignment::Center),
    )
    .center_x(54)
    .center_y(54)
    .style(theme::badge_tile(if past { Mood::Quiet } else { Mood::Accent }));
    let course = column![
        text(e.course.as_str()).size(15).font(theme::SEMIBOLD).style(fade),
        muted(format!("{} · {} · {}", e.code, e.day, e.kind)).size(12),
    ]
    .spacing(3)
    .width(Length::Fill);
    let time = column![
        text(format!("{}–{}", e.start, e.end)).size(14).style(fade),
        if past { muted(when).size(12) } else { accent_text(when).size(12).font(theme::SEMIBOLD) },
    ]
    .spacing(3)
    .width(120);
    let place = column![text(e.hall.as_str()).size(14).style(fade), muted("Hall").size(12)].spacing(3).width(120);
    let seat = column![text(e.seat.as_str()).size(20).font(theme::SEMIBOLD).style(fade), muted("Seat").size(12)]
        .spacing(1)
        .align_x(Alignment::End)
        .width(64);
    container(row![date_block, course, time, place, seat].spacing(16).align_y(Alignment::Center)).padding([12, 4]).into()
}

// ---------------------------------------------------------------- grades

/// "MET Digital Media Engineering 7th Semester - DMET703 Video and Audio Technology"
/// -> ("DMET 703", "Video and Audio Technology")
pub fn course_title(label: &str) -> (String, String) {
    let tail = label.rsplit(" - ").next().unwrap_or(label).trim();
    let (code, name) = tail.split_once(' ').unwrap_or((tail, ""));
    let code = match code.find(|c: char| c.is_ascii_digit()) {
        Some(i) if i > 0 => format!("{} {}", &code[..i], &code[i..]),
        _ => code.to_string(),
    };
    (code, name.to_string())
}

pub fn grades(ws: &Workspace) -> El<'_> {
    let mut actions = portal_actions(ws, Section::Grades);
    actions.push(icon_button(icons::SLIDERS, "Grade calculator", Message::Navigate(Screen::GradeCalc)));
    let checked = ws.grades_at.map(|at| {
        let time = at.format(if at.date_naive() == Local::now().date_naive() { "%H:%M" } else { "%-d %B, %H:%M" });
        format!(". Last checked {time}; checks again every hour.")
    });
    let subtitle = format!("Quiz, assignment and midterm marks published so far{}", checked.unwrap_or_default());
    let header = page_header("Grades".into(), Some(subtitle), actions);
    let placeholder = || slow("Collecting grades from each of your courses…", skeleton::grades(ws.columns(420.0)));
    let body = loaded(&ws.grades, motion::PAGE, placeholder, Message::Refresh, |courses| {
        if courses.is_empty() {
            return panel(muted("No courses this semester.").size(14));
        }
        let items = courses.iter().map(|c| (course_grades(c), 2 + c.quizzes.len() + usize::from(c.midterm.is_some()))).collect();
        masonry(items, ws.columns(420.0))
    });
    column![header, body].spacing(20).into()
}

/// Every mark's meter is this wide, so they line up down a card.
const SCORE_WIDTH: f32 = 116.0;

fn course_grades(c: &CourseGrades) -> El<'_> {
    let (code, name) = course_title(&c.course);
    let mut head = row![course_tile(&code), text(name).size(16).font(theme::SEMIBOLD).width(Length::Fill)].spacing(12).align_y(Alignment::Center);
    if let Some(m) = &c.midterm {
        let percent = m.trim().parse::<f32>().ok();
        let shown = format!("{}%", percent.map(trim).unwrap_or_else(|| m.clone()));
        head = head.push(column![muted("Midterm").size(12), score(shown, percent.map(|p| p / 100.0), SCORE_WIDTH)].spacing(4).align_x(Alignment::End));
    }
    let mut col = Column::new().spacing(10).push(head);
    // Group question rows under their quiz or assignment.
    let mut groups: Vec<(&str, Vec<&Quiz>)> = Vec::new();
    for q in &c.quizzes {
        match groups.iter_mut().find(|(n, _)| *n == q.name) {
            Some((_, v)) => v.push(q),
            None => groups.push((q.name.as_str(), vec![q])),
        }
    }
    if groups.is_empty() && c.midterm.is_none() {
        col = col.push(muted("Nothing published yet.").size(14));
    }
    for (name, parts) in groups {
        let score_sum: f32 = parts.iter().filter_map(|q| q.score).sum();
        let max: f32 = parts.iter().filter_map(|q| q.max).sum();
        // An unmarked item has no score at all, which is different from zero.
        let graded = parts.iter().any(|q| q.score.is_some());
        let share = (graded && max > 0.0).then(|| score_sum / max);
        let mark = if graded { format!("{} / {}", trim(score_sum), trim(max)) } else { "Not marked".to_string() };
        let staff = parts.first().map(|q| q.staff.as_str()).unwrap_or("");
        col = col.push(horizontal_rule(1).style(theme::hairline));
        let mut title = column![text(name).size(14).font(theme::MEDIUM)].spacing(2).width(Length::Fill);
        if !staff.is_empty() {
            title = title.push(muted(staff).size(12));
        }
        col = col.push(row![title, score(mark, share, SCORE_WIDTH)].spacing(12).align_y(Alignment::Center));
        if parts.len() > 1 {
            let mut questions = Column::new().spacing(5).padding(iced::Padding { left: 14.0, right: 10.0, ..Default::default() });
            for q in parts {
                questions = questions.push(row![
                    muted(q.element.as_str()).size(13).width(Length::Fill),
                    muted(format!("{} / {}", q.score.map(trim).unwrap_or("–".into()), q.max.map(trim).unwrap_or("–".into()))).size(13),
                ]);
            }
            col = col.push(questions);
        }
    }
    panel(col)
}

// ---------------------------------------------------------------- attendance

fn level_mood(level: AbsenceLevel) -> Mood {
    match level {
        AbsenceLevel::Fine => Mood::Good,
        AbsenceLevel::First => Mood::Notice,
        AbsenceLevel::Second => Mood::Warning,
        AbsenceLevel::Dropped => Mood::Danger,
    }
}

fn level_name(level: AbsenceLevel) -> &'static str {
    match level {
        AbsenceLevel::Fine => "Fine",
        AbsenceLevel::First => "Level 1",
        AbsenceLevel::Second => "Level 2",
        AbsenceLevel::Dropped => "Level 3",
    }
}

/// "1 tutorial or lab a week", "2 tutorials or labs a week".
fn per_week(n: usize) -> String {
    if n == 1 { "1 tutorial or lab a week".into() } else { format!("{n} tutorials or labs a week") }
}

pub fn attendance(ws: &Workspace) -> El<'_> {
    let header = page_header(
        "Attendance".into(),
        Some("Sessions your instructors have recorded. Missing more than three weeks' worth of tutorials and labs drops a course.".into()),
        portal_actions(ws, Section::Attendance),
    );
    let placeholder = || slow("Collecting attendance from each of your courses…", skeleton::attendance(ws.columns(420.0)));
    let body = loaded(&ws.attendance, motion::PAGE, placeholder, Message::Refresh, |courses| {
        if courses.is_empty() {
            return panel(muted("No courses this semester.").size(14));
        }
        let mut warned: Vec<(&CourseAttendance, AbsenceLevel)> = courses
            .iter()
            .map(|c| (c, c.absence_level()))
            .filter(|(c, level)| *level != AbsenceLevel::Fine || c.warning.is_some())
            .collect();
        warned.sort_by(|a, b| b.1.cmp(&a.1).then(b.0.counted_absences().cmp(&a.0.counted_absences())));
        let summary: El<'_> = if warned.is_empty() {
            panel(muted("No attendance warnings in any course.").size(14))
        } else {
            // Wide enough for the longest label in the list, so the names line up.
            let badges = if warned.iter().any(|(_, level)| *level == AbsenceLevel::Fine) { 112 } else { 64 };
            let mut list = Column::new().spacing(10).push(subheading("Warnings"));
            for (c, level) in &warned {
                let (code, name) = c.course.split_once(" - ").unwrap_or(("", c.course.as_str()));
                let (label, mood) = if *level != AbsenceLevel::Fine { (level_name(*level), level_mood(*level)) } else { ("Portal warning", Mood::Notice) };
                list = list.push(
                    row![
                        container(badge(label, mood)).width(badges),
                        text(name).size(14).font(theme::MEDIUM),
                        muted(code).size(12),
                        horizontal_space(),
                        muted(format!("{} of {} absences", c.counted_absences(), c.allowed_absences())).size(13),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                );
            }
            list = list.push(
                muted("Level 1 comes after a week's worth of missed tutorials and labs, Level 2 after two weeks', and a course is dropped past three weeks': more than 3 absences with one a week, more than 6 with two. Counted by this app; the portal's own warning is what counts officially.")
                    .size(12),
            );
            panel(list)
        };
        let items = courses
            .iter()
            .map(|c| (panel(course_attendance(c)), 3 + usize::from(c.absences() > 0) + usize::from(c.warning.is_some())))
            .collect();
        column![summary, masonry(items, ws.columns(420.0))].spacing(COLUMN_GAP).into()
    });
    column![header, body].spacing(20).into()
}

/// One mark for each absence the course allows, filled in as they're used up.
fn absence_marks<'a>(missed: usize, allowed: usize, level: AbsenceLevel) -> El<'a> {
    Row::with_children((0..allowed).map(|i| {
        let mood = if i < missed { level_mood(if level == AbsenceLevel::Fine { AbsenceLevel::First } else { level }) } else { Mood::Quiet };
        let used = if i < missed { 1.0 } else { 0.0 };
        motion::bar(Length::FillPortion(1), 8.0, used, mood).delay(i as f32 * 0.07).into()
    }))
    .spacing(5)
    .into()
}

fn course_attendance(c: &CourseAttendance) -> El<'_> {
    let total = c.sessions.len();
    let missed = c.absences();
    let level = c.absence_level();
    let (code, name) = c.course.split_once(" - ").unwrap_or(("", c.course.as_str()));
    let missed_list = c
        .sessions
        .iter()
        .filter(|s| !s.attended)
        .map(|s| {
            let d = s.date.map(|d| d.format("%-d %b").to_string()).unwrap_or_default();
            format!("{d} {}", s.kind).trim().to_string()
        })
        .collect::<Vec<_>>()
        .join(", ");

    let mut head = row![
        course_tile(code),
        column![
            text(name).size(15).font(theme::SEMIBOLD),
            muted(if total == 0 { "No sessions recorded yet".to_string() } else { format!("Attended {} of {total} recorded sessions", total - missed) }).size(13),
        ]
        .spacing(2)
        .width(Length::Fill),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if level != AbsenceLevel::Fine {
        head = head.push(badge(level_name(level), level_mood(level)));
    }

    let mut card = column![head].spacing(14);
    if total > 0 {
        let (counted, allowed) = (c.counted_absences(), c.allowed_absences());
        let status = match (level, c.absences_left()) {
            (AbsenceLevel::Dropped, _) => format!("{counted} absences, {allowed} allowed"),
            (_, 0) => "No more absences allowed".to_string(),
            (_, 1) => "1 more absence allowed".to_string(),
            (_, left) => format!("{left} more absences allowed"),
        };
        card = card.push(
            column![
                absence_marks(counted, allowed, level),
                row![
                    text(status).size(13).font(theme::MEDIUM).width(Length::Fill),
                    muted(per_week(c.weekly_sessions())).size(12),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(8),
        );
    }
    if !missed_list.is_empty() {
        card = card.push(muted(format!("Missed: {missed_list}")).size(12));
    }
    if let Some(w) = &c.warning {
        card = card.push(banner(format!("Portal warning: {w}")));
    }
    card.into()
}

// ---------------------------------------------------------------- CMS

pub fn cms(ws: &Workspace) -> El<'_> {
    match &ws.cms.course {
        Some((title, load)) => cms_course(ws, title, load),
        None => cms_courses(ws),
    }
}

fn cms_courses(ws: &Workspace) -> El<'_> {
    let header = page_header("CMS".into(), Some("Choose a course to see its files".into()), vec![refresh()]);
    let body = loaded(&ws.cms.home, motion::PAGE, || skeleton::cms_courses(ws.columns(340.0)), Message::Refresh, |_| {
        if ws.cms.courses.is_empty() {
            return panel(muted("No courses were found on your CMS home page.").size(14));
        }
        card_rows(ws.cms.courses.iter().map(|c| cms_card(c, Some(&c.season))).collect(), ws.columns(340.0))
    });
    // Which courses are previous ones isn't known before this season's are.
    let previous = (!ws.cms.home.is_loading()).then(|| previous_courses(ws));
    column![header, body].push_maybe(previous).spacing(20).into()
}

fn cms_card<'a>(c: &'a CmsCourse, season: Option<&'a str>) -> El<'a> {
    let title = column![text(c.name.as_str()).size(15).font(theme::SEMIBOLD)].push_maybe(season.map(|s| muted(s).size(13)));
    button(
        row![course_tile(&c.code), title.spacing(3).width(Length::Fill), icons::muted(icons::CHEVRON, 18.0)]
            .spacing(14)
            .align_y(Alignment::Center),
    )
    .padding([18, 18])
    .width(Length::Fill)
    .style(theme::card_button)
    .on_press(Message::OpenCourse(c.name.clone(), c.url.clone()))
    .into()
}

fn previous_courses(ws: &Workspace) -> El<'_> {
    let columns = ws.columns(340.0);
    let body = loaded(&ws.cms.all, motion::PAGE, || skeleton::cms_courses(columns), Message::Refresh, |all| {
        // The page lists this season too, so nothing at all means it couldn't be read.
        if all.is_empty() && !ws.cms.courses.is_empty() {
            let open = Message::OpenInBrowser(guc::portal::CMS_ALL_COURSES.into());
            return column![banner("The CMS's list of previous courses couldn't be read.".into()), row![secondary("Open it in your browser", open)]].spacing(10).into();
        }
        let seasons = ws.cms.previous();
        if seasons.is_empty() {
            return panel(muted("No courses from previous semesters.").size(14));
        }
        let seasons = seasons.into_iter().map(|(season, courses)| {
            let mut cards: Vec<El<'_>> = courses.into_iter().map(|c| cms_card(c, None)).collect();
            // Every season's cards are as wide, however few it has.
            while cards.len() < columns {
                cards.push(Space::new(0, 0).into());
            }
            column![muted(season).size(14).font(theme::MEDIUM), card_rows(cards, columns)].spacing(10).into()
        });
        Column::with_children(seasons).spacing(22).into()
    });
    column![subheading("Previous courses"), body].spacing(14).padding(iced::Padding { top: 14.0, ..Default::default() }).into()
}

fn cms_course<'a>(ws: &'a Workspace, title: &'a str, load: &'a Load<guc::page::Page>) -> El<'a> {
    let mut actions = vec![icon_button(icons::BACK, "All courses", Message::CloseCourse), refresh()];
    if let Load::Ready(p) = load {
        if let Some(pz) = p.links.iter().find(|l| l.href.host_str().is_some_and(|h| h.contains("piazza"))) {
            actions.push(secondary("Piazza", Message::OpenInBrowser(pz.href.to_string())));
        }
    }
    let header = page_header(title.to_string(), None, actions);
    let body = loaded(load, motion::PAGE, || skeleton::lists(4, ws.columns(480.0), 3), Message::Refresh, |_| {
        let weeks = &ws.cms.weeks;
        let mut col = Column::new().spacing(18).push_maybe(notice::card(ws));
        if weeks.is_empty() {
            let nothing = if ws.cms.announcement.is_empty() { "Nothing has been posted to this course yet." } else { "No files have been posted to this course yet." };
            return col.push(panel(muted(nothing).size(14))).into();
        }
        let mut kinds: Vec<&str> = weeks.iter().flat_map(|w| w.items.iter().map(|i| i.kind.as_str())).filter(|k| !k.is_empty()).collect();
        kinds.sort();
        kinds.dedup();
        let chip = |label: String, value: Option<String>| {
            let active = ws.cms.kind == value;
            button(text(label).size(13).font(theme::MEDIUM))
                .padding([7, 14])
                .style(theme::nav_item(active))
                .on_press(Message::CmsKind(value))
        };
        let picked = ws.cms.kind.as_deref().map_or(Some(0), |picked| kinds.iter().position(|k| *k == picked).map(|i| i + 1));
        let mut chips = Row::new().spacing(4).push(chip("All".into(), None));
        for k in kinds {
            chips = chips.push(chip(k.to_string(), Some(k.to_string())));
        }
        let search = text_input("Search files", &ws.cms.filter).on_input(Message::CmsFilter).padding([9, 13]).size(14).style(theme::input).width(260);

        col = col.push(row![motion::slide(chips, picked), horizontal_space(), search].align_y(Alignment::Center));
        let shown: Vec<_> = weeks.iter().filter_map(|w| cms_week(ws, w)).collect();
        let files = if shown.is_empty() { panel(muted("No files match.").size(14)) } else { card_rows(shown, ws.columns(480.0)) };
        col = col.push(motion::reveal(motion::key(&ws.cms.kind), motion::PAGE, files));
        col.into()
    });
    column![header, body].spacing(20).into()
}

fn cms_week<'a>(ws: &'a Workspace, w: &'a CmsWeek) -> Option<El<'a>> {
    let needle = ws.cms.filter.to_lowercase();
    let items: Vec<_> = w
        .items
        .iter()
        .filter(|i| ws.cms.kind.as_deref().is_none_or(|k| i.kind == k))
        .filter(|i| needle.is_empty() || i.title.to_lowercase().contains(&needle))
        .collect();
    if items.is_empty() {
        return None;
    }
    // Some courses date every group the same, which says nothing; name it by content then.
    let heading = if ws.cms.weeks.len() > 1 && ws.cms.weeks.iter().all(|other| other.week == w.week) {
        most_common_kind(w)
    } else {
        NaiveDate::parse_from_str(&w.week, "%Y-%m-%d").map(|d| format!("Week of {}", d.format("%-d %B"))).unwrap_or_else(|_| w.week.clone())
    };
    let mut list = Column::new().spacing(0);
    for (n, i) in items.into_iter().enumerate() {
        if n > 0 {
            list = list.push(horizontal_rule(1).style(theme::hairline));
        }
        // "3 - CSEN701_Lecture02_Overview of Processors" reads better with underscores as spaces.
        let title = i.title.replace('_', " ");
        let mut line = row![
            icons::muted(icons::FILE, 20.0),
            column![text(title).size(14).font(theme::MEDIUM), muted(i.kind.as_str()).size(12)].spacing(2).width(Length::Fill),
        ]
            .spacing(12)
            .align_y(Alignment::Center);
        if tools::is_pdf_name(i.url.path()) {
            let folder = ws.cms.course.as_ref().map(|(t, _)| t.clone()).unwrap_or_else(|| "Files".into());
            line = line.push(
                button(text("View").size(13).font(theme::MEDIUM))
                    .padding([5, 12])
                    .style(theme::secondary_button)
                    .on_press(Message::ViewPdf(PdfSource::Cms { url: i.url.clone(), title: i.title.clone(), folder })),
            );
        }
        line = line.push(accent_text("Download").size(13).font(theme::MEDIUM));
        list = list.push(
            button(line)
            .padding([10, 10])
            .width(Length::Fill)
            .style(theme::list_row(false))
            .on_press(Message::OpenLink(i.url.clone(), i.title.clone())),
        );
    }
    Some(panel(column![subheading_owned(heading), list].spacing(6)))
}

fn most_common_kind(w: &CmsWeek) -> String {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for i in &w.items {
        match counts.iter_mut().find(|(kind, _)| *kind == i.kind) {
            Some((_, n)) => *n += 1,
            None => counts.push((i.kind.as_str(), 1)),
        }
    }
    counts.into_iter().max_by_key(|(_, n)| *n).map_or_else(String::new, |(kind, _)| kind.to_string())
}

fn subheading_owned<'a>(s: String) -> iced::widget::Text<'a> {
    text(s).size(15).font(theme::SEMIBOLD)
}


// ---------------------------------------------------------------- transcript

pub fn transcript(ws: &Workspace) -> El<'_> {
    let header = page_header("Transcript".into(), None, portal_actions(ws, Section::Transcript));
    if let Load::Failed(e) = ws.page(Section::Transcript) {
        return column![header, banner(e.clone()), secondary("Try again", Message::Refresh)].spacing(20).into();
    }

    // Cumulative GPA and the year picker.
    let mut summary = Row::new().spacing(16).align_y(Alignment::Center);
    match &ws.cumulative {
        Some((label, gpa)) => {
            summary = summary.push(
                column![
                    muted(if label.is_empty() { "Cumulative GPA".to_string() } else { format!("Cumulative GPA · {label}") }).size(13),
                    row![
                        text(format!("{gpa:.2}")).size(34).font(theme::SEMIBOLD),
                        grade_chip(guc::portal::letter(*gpa), 16.0),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                ]
                .spacing(4)
                .width(Length::Fill),
            )
        }
        None => summary = summary.push(column![muted("Cumulative GPA").size(13), skeleton::gpa()].spacing(8).width(Length::Fill)),
    }
    let years = ws.transcript_years();
    if !years.is_empty() {
        let shown = ws.transcript_loading.clone().or_else(|| ws.transcript_year.clone());
        summary = summary.push(
            iced::widget::pick_list(years, shown, Message::TranscriptYear)
                .placeholder("Study year")
                .padding([8, 12])
                .text_size(14)
                .style(theme::select),
        );
    }
    let year = ws.transcript_year.as_ref().and_then(|y| ws.transcripts.get(y));
    if year.is_some_and(|t| !t.seasons.is_empty()) {
        summary = summary.push(secondary("Use in GPA calculator", Message::GpaFromTranscript));
    }

    let col = Column::new().spacing(16).push(header).push(panel(summary));
    let (shown, seasons): (_, El<'_>) = if let Some(y) = &ws.transcript_loading {
        let wait = loader(format!("Loading {y}… The portal can make the transcript wait up to a minute between requests."));
        (motion::key(("loading", y)), column![wait, skeleton::lists(2, ws.columns(440.0), 5)].spacing(16).into())
    } else if let Some(t) = year {
        let items: Vec<_> = t.seasons.iter().map(|s| (season(s), s.courses.len() + 2)).collect();
        let none = || panel(muted(format!("No grades recorded for {} yet.", t.year)).size(14));
        (motion::key(("ready", &t.year)), if items.is_empty() { none() } else { masonry(items, ws.columns(440.0)) })
    } else if ws.page(Section::Transcript).ready().is_none() {
        ("first".into(), skeleton::lists(2, ws.columns(440.0), 5))
    } else {
        return col.into();
    };
    col.push(motion::reveal(shown, motion::PAGE, seasons)).into()
}

fn grade_chip<'a>(letter: &str, size: f32) -> El<'a> {
    if letter.trim().is_empty() {
        return Space::with_width(0).into();
    }
    container(text(letter.trim().to_string()).size(size).font(theme::SEMIBOLD).wrapping(text::Wrapping::None))
        .padding([2, 8])
        .style(theme::grade_chip(letter))
        .into()
}

fn season(s: &guc::academic::Season) -> El<'_> {
    let mut meta = Vec::new();
    if let Some(g) = s.gpa {
        meta.push(format!("GPA {g:.2}"));
    }
    if let Some(h) = s.hours {
        meta.push(format!("{} credit hours", trim(h)));
    }
    let mut col = Column::new().spacing(0).push(
        row![subheading_owned(s.name.clone()).width(Length::Fill), muted(meta.join("  ·  ")).size(13)]
            .align_y(Alignment::Center)
            .padding(iced::Padding { bottom: 8.0, ..Default::default() }),
    );
    for c in &s.courses {
        col = col.push(horizontal_rule(1).style(theme::hairline));
        col = col.push(
            row![
                text(c.name.as_str()).size(14).width(Length::Fill),
                muted(c.hours.map(|h| format!("{} h", trim(h))).unwrap_or_default()).size(13).width(40),
                muted(c.numeric.map(trim).unwrap_or_default()).size(13).width(32),
                container(grade_chip(&c.letter, 13.0)).width(46),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .padding([9, 0]),
        );
    }
    panel(col)
}

// ---------------------------------------------------------------- evaluations

pub fn evaluations(ws: &Workspace) -> El<'_> {
    let header = page_header(
        "Evaluations".into(),
        Some("Course and staff evaluations open on the portal for this season".into()),
        vec![
            refresh(),
            icon_button(icons::EXTERNAL, "Open on portal", Message::OpenInBrowser(ws.sections[&Section::CourseEvaluation].to_string())),
        ],
    );
    let placeholder = || slow("Checking each course and staff member…", skeleton::lists(2, ws.columns(420.0), 5));
    let body = loaded(&ws.evaluations, motion::PAGE, placeholder, Message::Refresh, |(courses, staff)| {
        let pending = courses.iter().chain(staff).filter(|e| !e.done).count();
        let total = courses.len() + staff.len();
        let summary: El<'_> = if total == 0 {
            muted("There's nothing to evaluate right now.").size(14).into()
        } else if pending == 0 {
            text(format!("All {total} evaluations are done.")).size(15).font(theme::MEDIUM).into()
        } else {
            row![
                text(format!("{pending} of {total} still to do.")).size(15).font(theme::MEDIUM),
                muted("Open them on the portal to fill them in.").size(14),
            ]
            .spacing(8)
            .into()
        };
        let mut groups = Vec::new();
        if !courses.is_empty() {
            groups.push((eval_group("Courses", courses), courses.len()));
        }
        if !staff.is_empty() {
            groups.push((eval_group("Staff", staff), staff.len()));
        }
        column![panel(summary), masonry(groups, ws.columns(420.0))].spacing(16).into()
    });
    column![header, body].spacing(20).into()
}

fn eval_group<'a>(title: &'a str, list: &'a [guc::academic::Evaluation]) -> El<'a> {
    let mut rows = Column::new().spacing(0);
    for (n, e) in list.iter().enumerate() {
        if n > 0 {
            rows = rows.push(horizontal_rule(1).style(theme::hairline));
        }
        let status = if e.done { badge("Evaluated", Mood::Good) } else { badge("To do", Mood::Accent) };
        rows = rows.push(
            row![text(e.name.as_str()).size(14).width(Length::Fill), status].align_y(Alignment::Center).padding([10, 0]),
        );
    }
    panel(column![subheading(title), rows].spacing(8))
}
