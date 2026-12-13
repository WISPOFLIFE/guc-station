//! Placeholders in the shape of each page, shown until its content is in.

use crate::Message;
use crate::motion::{Bone, bone};
use crate::theme;
use crate::views::{card_rows, masonry, panel};
use iced::widget::{Column, Row, Space, column, container, horizontal_rule, row};
use iced::{Alignment, Element, Length};

type El<'a> = Element<'a, Message>;

/// Text comes in different lengths, so its stand-ins do too.
fn varied(i: usize, shortest: u16) -> u16 {
    shortest + [2, 0, 3, 1][i % 4]
}

/// A line of text filling `tenths` of the width.
fn line<'a>(tenths: u16, height: f32) -> El<'a> {
    let tenths = tenths.min(9);
    row![bone(Length::FillPortion(tenths), height), Space::with_width(Length::FillPortion(10 - tenths))].into()
}

fn rule<'a>() -> El<'a> {
    horizontal_rule(1).style(theme::hairline).into()
}

/// A tile beside two lines, as in the notification and mail lists.
fn entry<'a>(i: usize, tile: (f32, f32)) -> Row<'a, Message> {
    row![bone(tile.0, tile.1), column![line(varied(i, 5), 12.0), line(varied(i + 2, 3), 10.0)].spacing(9).width(Length::Fill)]
        .spacing(12)
        .align_y(Alignment::Center)
}

/// `count` list rows, each `height` tall.
pub fn list<'a>(count: usize, height: f32) -> El<'a> {
    Column::with_children((0..count).map(|i| container(entry(i, (42.0, 42.0))).padding([0, 10]).center_y(height).into())).spacing(2).into()
}

/// A course card's heading: its tile and name.
fn course<'a>(i: usize) -> Row<'a, Message> {
    entry(i, (50.0, 42.0))
}

/// A line with something short at its end, e.g. a mark.
fn ended<'a>(i: usize, end: f32) -> El<'a> {
    row![container(line(varied(i, 4), 12.0)).width(Length::Fill), bone(end, 12.0)].spacing(12).align_y(Alignment::Center).into()
}

/// The grades page: a card for each course with a few marks in it.
pub fn grades<'a>(columns: usize) -> El<'a> {
    let cards = [4, 2, 1, 2, 3].into_iter().enumerate().map(|(i, marks)| {
        let mut card = column![course(i)].spacing(14);
        for n in 0..marks {
            card = card.push(rule()).push(ended(i + n, 116.0));
        }
        (panel(card), 2 + marks)
    });
    masonry(cards.collect(), columns)
}

/// The attendance page: a bar of allowed absences in each course's card.
pub fn attendance<'a>(columns: usize) -> El<'a> {
    let cards = (0..5).map(|i| (panel(column![course(i), bone(Length::Fill, 8.0), line(varied(i, 3), 11.0)].spacing(14)), 1));
    masonry(cards.collect(), columns)
}

pub fn cms_courses<'a>(columns: usize) -> El<'a> {
    card_rows((0..6).map(|i| panel(course(i))).collect(), columns)
}

/// Cards with a heading and a list, e.g. a course's weeks or a season's grades.
pub fn lists<'a>(count: usize, columns: usize, rows: usize) -> El<'a> {
    let card = |i: usize| {
        let mut card = column![line(varied(i, 3), 14.0)].spacing(14);
        for n in 0..rows {
            card = card.push(rule()).push(ended(i + n, 56.0));
        }
        panel(card)
    };
    card_rows((0..count).map(card).collect(), columns)
}

/// The week. Which slots look taken is made up, about as many as usual.
pub fn week<'a>(slot_height: f32) -> El<'a> {
    const TAKEN: [[bool; 5]; 6] = [
        [true, false, true, false, false],
        [true, true, false, true, false],
        [false, true, true, true, false],
        [true, true, false, false, false],
        [false, false, true, false, true],
        [false, true, false, true, false],
    ];
    let heads = (0..5).map(|_| container(bone(76.0, 12.0)).width(Length::FillPortion(1)).into());
    let mut grid = Column::new().spacing(8).push(Row::new().spacing(8).push(Space::with_width(96)).extend(heads).height(30).align_y(Alignment::Center));
    for (i, day) in TAKEN.into_iter().enumerate() {
        let name = container(bone(50.0 + f32::from(varied(i, 1)) * 6.0, 12.0)).width(96).center_y(slot_height);
        let slots = day.into_iter().map(|taken| -> El<'a> {
            if taken {
                return bone(Length::FillPortion(1), slot_height).into();
            }
            container(Space::new(Length::Fill, slot_height)).width(Length::FillPortion(1)).style(theme::slot_free).into()
        });
        grid = grid.push(Row::new().spacing(8).push(name).extend(slots));
    }
    panel(grid)
}

/// Home's day.
pub fn day<'a>(slot_height: f32) -> El<'a> {
    Row::with_children((0..5).map(|_| bone(Length::FillPortion(1), slot_height).into())).spacing(8).into()
}

pub fn exams<'a>() -> El<'a> {
    let mut rows = column![bone(110.0, 14.0)].spacing(14);
    for i in 0..4 {
        if i > 0 {
            rows = rows.push(rule());
        }
        rows = rows.push(row![entry(i, (54.0, 54.0)).width(Length::Fill), bone(90.0, 12.0), bone(90.0, 12.0), bone(40.0, 18.0)].spacing(36).align_y(Alignment::Center));
    }
    panel(rows)
}

/// A portal page that can hold anything: a card of lines.
pub fn page<'a>() -> El<'a> {
    panel(Column::with_children((0..7).map(|i| line(varied(i, 5), 13.0))).spacing(18))
}

/// A message being opened.
pub fn message<'a>() -> El<'a> {
    let body = Column::with_children((0..6).map(|i| line(varied(i, 6), 13.0))).spacing(16);
    column![line(6, 22.0), entry(0, (44.0, 44.0)), rule(), body].spacing(20).padding(24).into()
}

/// The cumulative GPA.
pub fn gpa() -> Bone {
    bone(130.0, 34.0)
}
