//! Draws a course's announcement (guc::announcement): the card at the top of
//! its CMS page.

use crate::motion::{self, button};
use crate::theme::{self, Tokens, tokens};
use crate::views::{link, muted, panel, written};
use crate::{Load, Message, ShownImage, Workspace};
use guc::announcement::{Block, Cell, Span, Table, Text};
use iced::widget::{Column, Row, Space, column, container, horizontal_rule, image, mouse_area, rich_text, row, scrollable, span, text};
use iced::{Element, Length, mouse};
use std::collections::HashMap;
use url::Url;

type El<'a> = Element<'a, Message>;

const SIZE: f32 = 14.0;
const CELL_SIZE: f32 = 13.0;
/// Longer lines than this are hard to follow back to the next one.
const READING_WIDTH: f32 = 860.0;
/// One step in, and the room for a list item's bullet.
const INDENT: f32 = 22.0;
/// About how wide a character is, for text of size 1.
const CHAR: f32 = 0.56;

/// A long announcement is cut to about this many lines, so the files stay in
/// reach, unless that would only hide a few.
const FOLDED_LINES: f32 = 16.0;
const WORTH_FOLDING: f32 = 32.0;

const CELL_PADDING: f32 = 12.0;
/// A column no wider than this can hold its longest word whole.
const LONGEST_WORD: f32 = 260.0;
const WIDEST_COLUMN: f32 = 420.0;
const MAX_IMAGE_HEIGHT: f32 = 480.0;

struct Look<'a> {
    tokens: Tokens,
    images: &'a HashMap<Url, Load<ShownImage>>,
}

/// None when the course has no announcement.
pub fn card(ws: &Workspace) -> Option<El<'_>> {
    let blocks = ws.cms.announcement.as_slice();
    if blocks.is_empty() {
        return None;
    }
    let width = ws.content_width() - 40.0;
    let look = Look { tokens: tokens(&ws.theme.build()), images: &ws.cms.images };

    let fold = fold_at(blocks, width.min(READING_WIDTH)).filter(|_| !ws.cms.weeks.is_empty());
    let shown = match fold {
        Some(n) if !ws.cms.announcement_open => &blocks[..n],
        _ => blocks,
    };
    let body = motion::reveal(motion::key(shown.len()), motion::CARD, draw(shown, width, SIZE, &look));
    let mut card = column![muted("Announcement").size(13).font(theme::MEDIUM), body].spacing(10);
    if fold.is_some() {
        card = card.push(link(if ws.cms.announcement_open { "Show less" } else { "Show the whole announcement" }, Message::ToggleAnnouncement));
    }
    Some(panel(card))
}

/// How many blocks to show at first, when there are too many to show them all.
fn fold_at(blocks: &[Block], width: f32) -> Option<usize> {
    let total: f32 = blocks.iter().map(|b| lines(b, width)).sum();
    if total <= WORTH_FOLDING {
        return None;
    }
    let mut used = 0.0;
    let mut n = blocks.iter().take_while(|b| {
        used += lines(b, width);
        used <= FOLDED_LINES
    }).count().max(1);
    // Not a heading without what it's about, or a line with nothing under it.
    while n > 1 && matches!(&blocks[n - 1], Block::Rule | Block::Text(Text { heading: Some(_), .. })) {
        n -= 1;
    }
    (n < blocks.len()).then_some(n)
}

/// About how many lines of text a block is as tall as.
fn lines(block: &Block, width: f32) -> f32 {
    match block {
        Block::Text(t) => {
            let per_line = ((width - t.indent as f32 * INDENT) / (SIZE * CHAR)).max(10.0);
            let wrapped: f32 = label(t).split('\n').map(|l| (l.chars().count() as f32 / per_line).ceil().max(1.0)).sum();
            wrapped + if t.heading.is_some() { 1.0 } else { 0.3 }
        }
        Block::Table(t) => t.rows.iter().map(|r| r.iter().map(|c| c.blocks.iter().map(|b| lines(b, width / t.columns as f32)).sum::<f32>()).fold(1.0, f32::max) + 0.7).sum(),
        Block::Image { .. } => 10.0,
        Block::Rule => 1.0,
    }
}

fn draw<'a>(blocks: &'a [Block], width: f32, size: f32, look: &Look<'a>) -> El<'a> {
    let mut col = Column::new().width(Length::Fill);
    let mut above: Option<&Block> = None;
    for b in blocks {
        if let Some(above) = above {
            col = col.push(Space::with_height(gap(above, b)));
        }
        above = Some(b);
        col = col.push(match b {
            Block::Text(t) => paragraph(t, size, look),
            Block::Table(t) => table(t, width, look),
            Block::Image { url, alt, link } => picture(url, alt, link.as_ref(), width, look),
            Block::Rule => horizontal_rule(1).style(theme::hairline).into(),
        });
    }
    col.into()
}

fn gap(above: &Block, below: &Block) -> f32 {
    let item = |b: &Block| matches!(b, Block::Text(t) if t.marker.is_some());
    let heading = |b: &Block| matches!(b, Block::Text(t) if t.heading.is_some());
    match (above, below) {
        (Block::Rule, _) | (_, Block::Rule) => 16.0,
        (_, b) if heading(b) => 18.0,
        (a, _) if heading(a) => 8.0,
        (a, b) if item(a) && item(b) => 6.0,
        (Block::Text(_), Block::Text(_)) => 10.0,
        _ => 12.0,
    }
}

fn paragraph<'a>(t: &'a Text, size: f32, look: &Look<'a>) -> El<'a> {
    let size = match t.heading {
        Some(1 | 2) => size + 4.0,
        Some(3) => size + 2.0,
        Some(_) => size + 1.0,
        None => size,
    };
    let spans: Vec<_> = t
        .spans
        .iter()
        .map(|s| {
            let color = match s {
                Span { link: Some(_), .. } => Some(look.tokens.link),
                Span { red: true, .. } => Some(look.tokens.danger),
                _ => None,
            };
            let font = match s {
                Span { code: true, .. } => theme::CODE,
                Span { italic: true, bold, .. } => if *bold || t.heading.is_some() { theme::ITALIC_BOLD } else { theme::ITALIC },
                _ if s.bold || t.heading.is_some() => theme::SEMIBOLD,
                _ => theme::REGULAR,
            };
            span(shown_text(s))
                .font(font)
                .color_maybe(color)
                .underline(s.underline && s.link.is_none())
                .strikethrough(s.strike)
                .link_maybe(s.link.clone().map(Message::AnnouncementLink))
        })
        .collect();
    // Arabic goes to the right by itself.
    let body = rich_text(spans).size(size).line_height(1.5).width(Length::Fill).wrapping(text::Wrapping::WordOrGlyph);
    let content: El<'a> = match &t.marker {
        // Its bullet hangs in the last step of the indent.
        Some(marker) => {
            let marker = muted(marker.as_str()).size(size).line_height(1.5).wrapping(text::Wrapping::None);
            row![container(marker).width(INDENT), body].padding(iced::Padding { left: (t.indent.max(1) - 1) as f32 * INDENT, ..Default::default() }).into()
        }
        None => row![Space::with_width(t.indent as f32 * INDENT), body].into(),
    };
    container(content).max_width(READING_WIDTH).into()
}

/// A bare address is shortened to what tells links apart; a click still goes to all of it.
fn shown_text(s: &Span) -> String {
    const LONGEST: usize = 60;
    let Some(address) = s.text.strip_prefix("https://").or_else(|| s.text.strip_prefix("http://")).filter(|_| s.link.is_some()) else {
        return s.text.clone();
    };
    let address = address.trim_end_matches('/');
    if address.chars().count() <= LONGEST {
        return address.to_string();
    }
    format!("{}…", address.chars().take(LONGEST - 1).collect::<String>())
}

/// What a paragraph says once its links are shortened.
fn label(t: &Text) -> String {
    t.spans.iter().map(shown_text).collect()
}

fn picture<'a>(url: &'a Url, alt: &'a str, target: Option<&'a Url>, width: f32, look: &Look<'a>) -> El<'a> {
    match look.images.get(url) {
        Some(Load::Ready(shown)) => {
            let (w, h) = (shown.width as f32, shown.height.max(1) as f32);
            let picture = container(image(shown.handle.clone()).width(Length::Fill)).max_width(w.min(width).min(MAX_IMAGE_HEIGHT * w / h));
            match target {
                Some(url) => mouse_area(picture).interaction(mouse::Interaction::Pointer).on_press(Message::AnnouncementLink(url.clone())).into(),
                None => picture.into(),
            }
        }
        Some(Load::Loading) => muted("Loading an image…").size(CELL_SIZE).into(),
        _ if url.scheme() == "data" => muted("An image here couldn't be shown.").size(CELL_SIZE).into(),
        _ => {
            let label = if alt.trim().is_empty() { "Open image in browser".to_string() } else { format!("Open image in browser: {}", alt.trim()) };
            button(written(label).size(SIZE).font(theme::MEDIUM)).padding(0).style(theme::link_button).on_press(Message::OpenInBrowser(url.to_string())).into()
        }
    }
}

// ------------------------------------------------------------------ tables

fn table<'a>(t: &'a Table, width: f32, look: &Look<'a>) -> El<'a> {
    let (widths, scrolls) = column_widths(t, width);
    let full: f32 = widths.iter().sum();
    let mut col = Column::new().width(full);
    for (r, cells) in t.rows.iter().enumerate() {
        let header = t.header && r == 0;
        let mut at = 0;
        let (mut line, mut rule) = (Row::new(), Row::new());
        for c in cells {
            let w: f32 = widths[at..at + c.span].iter().sum();
            at += c.span;
            // No line through a cell that covers several rows.
            rule = rule.push(if c.continued { Element::from(Space::new(w, 1)) } else { container(horizontal_rule(1).style(theme::hairline)).width(w).into() });
            line = line.push(container(draw(&c.blocks, w - CELL_PADDING * 2.0, CELL_SIZE, look)).padding([8.0, CELL_PADDING]).width(w));
        }
        if r > 0 && !(t.header && r == 1) {
            col = col.push(rule);
        }
        col = col.push(if header { container(line).style(theme::table_header) } else { container(line) });
    }
    if !scrolls {
        return col.into();
    }
    // Both ways, so that the wheel still scrolls the page; Shift and the wheel goes sideways.
    let bar = scrollable::Scrollbar::new().width(6).scroller_width(6);
    let col = container(col).padding(iced::Padding { bottom: 12.0, ..Default::default() });
    scrollable(col).direction(scrollable::Direction::Both { vertical: bar, horizontal: bar }).width(width).style(theme::scroll).into()
}

/// Columns as wide as what's in them, squeezed to fit, and whether even that
/// doesn't fit and the table has to scroll sideways.
fn column_widths(t: &Table, width: f32) -> (Vec<f32>, bool) {
    let mut least = vec![CELL_PADDING * 2.0 + 20.0; t.columns];
    let mut wanted = least.clone();
    for cells in &t.rows {
        let mut at = 0;
        for c in cells {
            if c.span == 1 {
                let (word, line) = needs(c);
                least[at] = least[at].max((word + CELL_PADDING * 2.0).min(LONGEST_WORD));
                wanted[at] = wanted[at].max((line + CELL_PADDING * 2.0).min(WIDEST_COLUMN));
            }
            at += c.span;
        }
    }
    for (w, l) in wanted.iter_mut().zip(&least) {
        *w = w.max(*l);
    }
    let (all_least, all_wanted) = (least.iter().sum::<f32>(), wanted.iter().sum::<f32>());
    if all_least > width {
        return (least, true);
    }
    if all_wanted <= width {
        // Some air, without stretching a small table across a wide window.
        let stretch = (width / all_wanted).min(1.4);
        return (wanted.iter().map(|w| w * stretch).collect(), false);
    }
    let share = (width - all_least) / (all_wanted - all_least);
    (least.iter().zip(&wanted).map(|(l, w)| l + (w - l) * share).collect(), false)
}

/// The width of a cell's longest word and longest line.
fn needs(c: &Cell) -> (f32, f32) {
    let wide = |chars: usize| chars as f32 * CELL_SIZE * CHAR + 4.0;
    c.blocks.iter().fold((0.0, 0.0), |(word, line): (f32, f32), b| {
        let (w, l) = match b {
            Block::Text(t) => {
                let (said, indent) = (label(t), t.indent as f32 * INDENT);
                (
                    wide(said.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(0)) + indent,
                    wide(said.split('\n').map(|l| l.chars().count()).max().unwrap_or(0)) + indent,
                )
            }
            Block::Table(_) | Block::Image { .. } => (120.0, WIDEST_COLUMN),
            Block::Rule => (0.0, 0.0),
        };
        (word.max(w), line.max(l))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(s: &str) -> Block {
        Block::Text(Text { spans: vec![Span { text: s.into(), ..Default::default() }], ..Default::default() })
    }

    fn of(rows: &[&[&str]]) -> Table {
        let rows: Vec<Vec<Cell>> = rows.iter().map(|r| r.iter().map(|s| Cell { span: 1, continued: false, blocks: vec![says(s)] }).collect()).collect();
        Table { header: true, columns: rows[0].len(), rows }
    }

    #[test]
    fn tables_fit_or_scroll() {
        let t = of(&[&["Name", "Office", "Email"], &["Someone", "C1.100 (inside lab)", "some.longer-name@guc.edu.eg"]]);
        for width in [400.0, 700.0, 1400.0] {
            let (widths, scrolls) = column_widths(&t, width);
            assert!(!scrolls && widths.iter().sum::<f32>() <= width + 0.5, "{width}: {widths:?}");
            assert!(widths[2] > 27.0 * 7.0, "an address stays on one line: {widths:?}");
        }
        assert!(column_widths(&t, 250.0).1);
        let wide = of(&[&["Wednesday"; 14]]);
        assert!(column_widths(&wide, 900.0).1);
    }

    #[test]
    fn only_long_announcements_fold() {
        let short: Vec<Block> = (0..10).map(|_| says("Line")).collect();
        assert_eq!(fold_at(&short, 800.0), None);

        let mut long: Vec<Block> = (0..40).map(|_| says("Line")).collect();
        let n = fold_at(&long, 800.0).unwrap();
        assert!((8..20).contains(&n));
        // Never ends on a heading.
        long[n - 1] = Block::Text(Text { heading: Some(2), ..Default::default() });
        assert!(fold_at(&long, 800.0).unwrap() < n);

        // One block that's too tall is shown whole instead of nothing.
        assert_eq!(fold_at(&[says(&"word ".repeat(2000)), says("end")], 800.0), Some(1));
    }

    #[test]
    fn long_addresses_are_shortened() {
        let link = |s: &str| Span { text: s.into(), link: Url::parse("https://a.b/").ok(), ..Default::default() };
        assert_eq!(shown_text(&link("https://embedded.help/")), "embedded.help");
        assert_eq!(shown_text(&link("Teams List")), "Teams List");
        let long = shown_text(&link(&format!("https://docs.google.com/{}", "x".repeat(99))));
        assert!(long.starts_with("docs.google.com/") && long.ends_with('…') && long.chars().count() == 60);
        assert_eq!(shown_text(&Span { text: "https://a.b/".into(), ..Default::default() }), "https://a.b/");
    }
}

