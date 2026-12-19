//! The announcement at the top of a CMS course page. Staff write it in a rich
//! text editor, so it can hold anything: it's read into blocks the app can draw.

use crate::client::{GucClient, check_host};
use crate::mail::{self, MailImage};
use crate::page::Page;
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use scraper::{ElementRef, Html, Node, Selector};
use url::Url;

/// A run of text that looks the same throughout.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
    /// Written in red, which staff use for warnings. Other colours are dropped,
    /// since they may not be readable on the app's themes.
    pub red: bool,
    pub link: Option<Url>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Text {
    /// Can contain line breaks.
    pub spans: Vec<Span>,
    /// 1 to 6, for headings.
    pub heading: Option<u8>,
    /// Steps in from the left: one per list or indent it's inside.
    pub indent: usize,
    /// "•" or "1." in front of a list item's first paragraph.
    pub marker: Option<String>,
}

impl Text {
    pub fn plain(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// How many columns it covers.
    pub span: usize,
    /// The lower part of a cell that started in a row above.
    pub continued: bool,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// Whether the first row names the columns.
    pub header: bool,
    pub columns: usize,
    /// Every row's cells cover all the columns, left to right.
    pub rows: Vec<Vec<Cell>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Text(Text),
    Table(Table),
    Image { url: Url, alt: String, link: Option<Url> },
    Rule,
}

/// The course page's announcement; empty when there isn't one.
pub fn read(p: &Page) -> Vec<Block> {
    let doc = Html::parse_document(&p.html);
    let written = Selector::parse(r#"div[id$="ContentPlaceHoldercontent_desc"]"#).expect("static selector");
    doc.select(&written).next().map(|e| blocks(e, &p.url, &Span::default())).unwrap_or_default()
}

/// Every image in the announcement, including the ones in tables.
pub fn images(blocks: &[Block]) -> Vec<Url> {
    let mut found = Vec::new();
    for b in blocks {
        match b {
            Block::Image { url, .. } if !found.contains(url) => found.push(url.clone()),
            Block::Table(t) => found.extend(t.rows.iter().flatten().flat_map(|c| images(&c.blocks))),
            _ => {}
        }
    }
    found
}

/// Loads an image that's part of the page or on GUC's servers. Ones elsewhere
/// aren't fetched: the app only talks to GUC.
pub async fn image(client: &GucClient, url: &Url) -> Option<MailImage> {
    let bytes = if url.scheme() == "data" {
        let (kind, data) = url.path().split_once(',')?;
        let data = percent_encoding::percent_decode_str(data).collect::<Vec<u8>>();
        if kind.ends_with(";base64") { B64.decode(data.into_iter().filter(|b| !b.is_ascii_whitespace()).collect::<Vec<u8>>()).ok()? } else { data }
    } else {
        client.get(url.as_str()).await.ok()?.bytes
    };
    let (width, height) = mail::image_size(&bytes)?;
    Some(MailImage { bytes, width, height })
}

/// Whether `image` can load it.
pub fn can_load(url: &Url) -> bool {
    url.scheme() == "data" || check_host(url).is_ok()
}

fn blocks(el: ElementRef, base: &Url, look: &Span) -> Vec<Block> {
    let mut r = Reader { base, blocks: Vec::new(), line: Vec::new(), heading: None, indent: 0, marker: None, lists: Vec::new(), verbatim: false };
    r.children(el, look);
    r.flush();
    // A line at either end would only divide the text from the card's edge.
    while r.blocks.last() == Some(&Block::Rule) {
        r.blocks.pop();
    }
    let start = r.blocks.iter().take_while(|b| **b == Block::Rule).count();
    r.blocks.split_off(start)
}

struct Reader<'a> {
    base: &'a Url,
    blocks: Vec<Block>,
    /// The paragraph being read.
    line: Vec<Span>,
    heading: Option<u8>,
    indent: usize,
    marker: Option<String>,
    /// Open lists, innermost last.
    lists: Vec<List>,
    /// Inside `<pre>`, where spaces and line breaks count.
    verbatim: bool,
}

struct List {
    /// The next item's number; None for bullets.
    next: Option<u32>,
    letters: bool,
}

/// More columns or rows than this is a mistake in the page, not a table.
const MAX_SPAN: usize = 60;
const INDENT_PX: f32 = 40.0;

impl Reader<'_> {
    fn children(&mut self, el: ElementRef, look: &Span) {
        for child in el.children() {
            match child.value() {
                Node::Text(t) => self.text(t, look),
                Node::Element(_) => {
                    if let Some(e) = ElementRef::wrap(child) {
                        self.walk(e, look);
                    }
                }
                _ => {}
            }
        }
    }

    fn text(&mut self, raw: &str, look: &Span) {
        let mut text = String::new();
        let mut spaced = self.line.last().is_none_or(|s| s.text.ends_with([' ', '\n']));
        for c in raw.chars() {
            match c {
                '\u{200b}' | '\u{feff}' | '\u{ad}' | '\r' => {}
                c if self.verbatim => text.push(c),
                c if c.is_whitespace() => {
                    if !spaced {
                        text.push(' ');
                    }
                    spaced = true;
                }
                c => {
                    text.push(c);
                    spaced = false;
                }
            }
        }
        self.push(text, look);
    }

    fn push(&mut self, text: String, look: &Span) {
        if text.is_empty() {
            return;
        }
        match self.line.last_mut() {
            Some(last) if (Span { text: String::new(), ..last.clone() }) == *look => last.text.push_str(&text),
            _ => self.line.push(Span { text, ..look.clone() }),
        }
    }

    fn line_break(&mut self, look: &Span) {
        let trailing = self.line.last().map_or("", |s| s.text.as_str());
        // One blank line is enough, however many breaks there are.
        if !self.line.is_empty() && !trailing.ends_with("\n\n") {
            self.push("\n".into(), look);
        }
    }

    /// Ends the paragraph being read.
    fn flush(&mut self) {
        let mut spans = std::mem::take(&mut self.line);
        while let Some(last) = spans.last_mut() {
            last.text.truncate(last.text.trim_end().len());
            if !last.text.is_empty() {
                break;
            }
            spans.pop();
        }
        while let Some(first) = spans.first_mut() {
            let kept = if self.verbatim { first.text.trim_start_matches('\n') } else { first.text.trim_start() };
            first.text = kept.to_string();
            if !first.text.is_empty() {
                break;
            }
            spans.remove(0);
        }
        if spans.is_empty() {
            return;
        }
        let text = Text { spans: with_links(spans), heading: self.heading, indent: self.indent, marker: self.marker.take() };
        let plain = text.plain();
        // "----------" typed between sections.
        if plain.len() >= 5 && plain.chars().all(|c| matches!(c, '-' | '_' | '=' | '*' | '–' | '—' | ' ')) {
            self.rule();
        } else {
            self.blocks.push(Block::Text(text));
        }
    }

    fn rule(&mut self) {
        if self.blocks.last() != Some(&Block::Rule) {
            self.blocks.push(Block::Rule);
        }
    }

    fn link(&self, href: &str) -> Option<Url> {
        let url = self.base.join(href.trim()).ok()?;
        (matches!(url.scheme(), "http" | "https" | "mailto") && !href.trim().starts_with('#')).then_some(url)
    }

    fn walk(&mut self, el: ElementRef, outer: &Span) {
        let name = el.value().name();
        let attr = |name: &str| el.value().attr(name).unwrap_or("").trim();
        let style = Style::of(attr("style"));
        if style.hidden || matches!(name, "style" | "script" | "head" | "title" | "meta" | "link" | "template" | "button" | "input" | "select" | "textarea" | "svg") {
            return;
        }
        let mut look = outer.clone();
        style.apply(&mut look);
        if name == "font" && is_red(attr("color")) {
            look.red = true;
        }
        match name {
            "b" | "strong" => look.bold = true,
            "i" | "em" | "cite" => look.italic = true,
            "u" | "ins" => look.underline = true,
            "s" | "strike" | "del" => look.strike = true,
            "code" | "pre" | "kbd" | "samp" | "tt" => look.code = true,
            "a" => {
                if let Some(url) = self.link(attr("href")) {
                    look.link = Some(url);
                }
            }
            _ => {}
        }
        match name {
            "br" => self.line_break(outer),
            "hr" => {
                self.flush();
                self.rule();
            }
            "img" => self.picture(attr("src"), attr("alt"), attr("width"), &look),
            "iframe" | "video" | "audio" | "embed" | "source" => {
                // Can't play here, so it's a link to it.
                if let Some(url) = self.link(attr("src")).filter(|_| !attr("src").is_empty()) {
                    self.flush();
                    self.push(url.to_string(), &Span { link: Some(url.clone()), ..look });
                    self.flush();
                }
                if name != "iframe" {
                    self.children(el, outer);
                }
            }
            "sup" | "sub" => {
                let text: String = el.text().collect();
                match small_digits(text.trim(), name == "sup") {
                    Some(digits) => self.push(digits, &look),
                    None => self.children(el, &look),
                }
            }
            "ul" | "ol" => {
                self.flush();
                let start = attr("start").parse().unwrap_or(1);
                let letters = attr("type").eq_ignore_ascii_case("a") || attr("style").contains("alpha");
                self.lists.push(List { next: (name == "ol").then_some(start), letters });
                self.indent += 1;
                self.children(el, &look);
                self.flush();
                self.indent -= 1;
                self.lists.pop();
            }
            "li" => {
                self.flush();
                let marker = match self.lists.last_mut() {
                    Some(List { next: Some(n), letters }) => {
                        let marker = if *letters && (1..=26).contains(n) { format!("{}.", (b'a' + *n as u8 - 1) as char) } else { format!("{n}.") };
                        *n = n.saturating_add(1);
                        marker
                    }
                    _ => "•".to_string(),
                };
                self.marker = Some(marker);
                self.children(el, &look);
                self.flush();
                self.marker = None;
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                self.heading = Some(name.as_bytes()[1] - b'0');
                self.children(el, &look);
                self.flush();
                self.heading = None;
            }
            "table" => {
                self.flush();
                self.table(el, &look);
            }
            "pre" => {
                self.flush();
                self.verbatim = true;
                self.children(el, &look);
                self.flush();
                self.verbatim = false;
            }
            "p" | "div" | "blockquote" | "center" | "section" | "article" | "header" | "footer" | "address" | "figure" | "figcaption" | "details" | "summary" | "dl" | "dt" | "dd" => {
                self.flush();
                let steps = style.indent + usize::from(matches!(name, "blockquote" | "dd"));
                self.indent += steps;
                self.children(el, &look);
                self.flush();
                self.indent -= steps;
            }
            _ => self.children(el, &look),
        }
    }

    fn picture(&mut self, src: &str, alt: &str, width: &str, look: &Span) {
        let Ok(mut url) = self.base.join(src) else { return };
        // Emoji and tracking dots.
        if src.is_empty() || width.parse::<f32>().is_ok_and(|w| w <= 32.0) {
            self.text(alt, look);
            return;
        }
        if !matches!(url.scheme(), "http" | "https" | "data") {
            return;
        }
        if url.scheme() == "http" && url.host_str().is_some_and(|h| h.ends_with(".guc.edu.eg")) {
            let _ = url.set_scheme("https");
        }
        self.flush();
        self.blocks.push(Block::Image { url, alt: alt.to_string(), link: look.link.clone() });
    }

    fn table(&mut self, el: ElementRef, look: &Span) {
        let parts = |e: ElementRef<'_>| e.children().filter_map(ElementRef::wrap).map(|c| c.id()).collect::<Vec<_>>();
        let wrap = |id| el.tree().get(id).and_then(ElementRef::wrap);
        let mut trs = Vec::new();
        for part in parts(el).into_iter().filter_map(wrap) {
            match part.value().name() {
                "tr" => trs.push(part),
                "thead" | "tbody" | "tfoot" => trs.extend(parts(part).into_iter().filter_map(wrap).filter(|e| e.value().name() == "tr")),
                "caption" => {
                    self.children(part, look);
                    self.flush();
                }
                _ => {}
            }
        }

        let mut rows: Vec<Vec<Cell>> = Vec::new();
        let mut first_is_header = true;
        // Rows each column is still taken for by a cell above.
        let mut taken: Vec<usize> = Vec::new();
        for tr in trs {
            let mut row = Vec::new();
            let mut at = 0;
            let skip_taken = |row: &mut Vec<Cell>, taken: &mut Vec<usize>, at: &mut usize| {
                while taken.get(*at).is_some_and(|left| *left > 0) {
                    taken[*at] -= 1;
                    *at += 1;
                    row.push(Cell { span: 1, continued: true, blocks: Vec::new() });
                }
            };
            for td in parts(tr).into_iter().filter_map(wrap).filter(|e| matches!(e.value().name(), "td" | "th")) {
                skip_taken(&mut row, &mut taken, &mut at);
                let number = |name: &str| td.value().attr(name).and_then(|n| n.trim().parse::<usize>().ok()).unwrap_or(1).clamp(1, MAX_SPAN);
                let free = taken.iter().skip(at).take_while(|left| **left == 0).count();
                let room = if at + free < taken.len() { free } else { MAX_SPAN };
                let span = number("colspan").min(room);
                let mut inner = look.clone();
                Style::of(td.value().attr("style").unwrap_or("")).apply(&mut inner);
                let blocks = blocks(td, self.base, &inner);
                let named = td.value().name() == "th" || blocks.iter().all(|b| matches!(b, Block::Text(t) if t.heading.is_some() || t.spans.iter().all(|s| s.bold || s.text.trim().is_empty())));
                first_is_header &= !rows.is_empty() || named;
                if taken.len() < at + span {
                    taken.resize(at + span, 0);
                }
                taken[at..at + span].fill(number("rowspan") - 1);
                at += span;
                row.push(Cell { span, continued: false, blocks });
            }
            skip_taken(&mut row, &mut taken, &mut at);
            // Empty rows are spacing, unless a taller cell runs through them.
            if row.iter().any(|c| c.continued || !c.blocks.is_empty()) {
                rows.push(row);
            }
        }

        // A column exists if a cell starts in it. "colspan=99" only means "the rest".
        let columns = rows.iter().map(|r| r.iter().rev().skip(1).map(|c| c.span).sum::<usize>() + 1).max().unwrap_or(0);
        if columns <= 1 {
            // A box around some text, not a table of anything.
            self.blocks.extend(rows.into_iter().flatten().flat_map(|c| c.blocks));
            return;
        }
        for row in &mut rows {
            let before: usize = row.iter().rev().skip(1).map(|c| c.span).sum();
            if let Some(last) = row.last_mut() {
                last.span = last.span.min(columns - before);
            }
            let missing = columns - row.iter().map(|c| c.span).sum::<usize>();
            row.extend((0..missing).map(|_| Cell { span: 1, continued: false, blocks: Vec::new() }));
        }
        let header = first_is_header && rows.len() > 1 && rows[0].iter().any(|c| !c.blocks.is_empty());
        self.blocks.push(Block::Table(Table { header, columns, rows }));
    }
}

/// The parts of a `style` attribute that carry meaning.
#[derive(Default)]
struct Style {
    hidden: bool,
    bold: Option<bool>,
    italic: bool,
    underline: bool,
    strike: bool,
    red: Option<bool>,
    indent: usize,
}

impl Style {
    fn of(style: &str) -> Style {
        let mut s = Style::default();
        for (name, value) in style.split(';').filter_map(|d| d.split_once(':')) {
            let value = value.trim().to_lowercase();
            match name.trim().to_lowercase().as_str() {
                "display" => s.hidden = value.starts_with("none"),
                "font-weight" => s.bold = Some(value.starts_with("bold") || value.parse::<u32>().is_ok_and(|w| w >= 600)),
                "font-style" => s.italic = value.starts_with("italic") || value.starts_with("oblique"),
                "text-decoration" | "text-decoration-line" => {
                    s.underline = value.contains("underline");
                    s.strike = value.contains("line-through");
                }
                "color" => s.red = Some(is_red(&value)),
                "padding-left" | "margin-left" => {
                    let px = value.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<f32>().unwrap_or(0.0);
                    s.indent = (px / INDENT_PX).round().clamp(0.0, 6.0) as usize;
                }
                _ => {}
            }
        }
        s
    }

    fn apply(&self, look: &mut Span) {
        look.bold = self.bold.unwrap_or(look.bold);
        look.red = self.red.unwrap_or(look.red);
        look.italic |= self.italic;
        look.underline |= self.underline;
        look.strike |= self.strike;
    }
}

/// Whether a CSS colour is some kind of red.
fn is_red(color: &str) -> bool {
    let color = color.trim().to_lowercase();
    let rgb: Vec<u32> = if let Some(hex) = color.strip_prefix('#') {
        let digit = |i: usize| hex.get(i..i + 1).and_then(|d| u32::from_str_radix(d, 16).ok());
        match hex.len() {
            3 => (0..3).filter_map(|i| digit(i).map(|d| d * 17)).collect(),
            6 => (0..3).filter_map(|i| Some(digit(i * 2)? * 16 + digit(i * 2 + 1)?)).collect(),
            _ => return false,
        }
    } else if let Some(list) = color.strip_prefix("rgb") {
        list.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).take(3).collect()
    } else {
        return matches!(color.as_str(), "red" | "crimson" | "firebrick" | "darkred");
    };
    matches!(rgb[..], [r, g, b] if r >= 140 && g * 2 < r && b * 2 < r)
}

/// "2" as "²" or "₂", so "10" squared doesn't read as 102.
fn small_digits(text: &str, up: bool) -> Option<String> {
    const UP: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    const DOWN: [char; 10] = ['₀', '₁', '₂', '₃', '₄', '₅', '₆', '₇', '₈', '₉'];
    let digits: Option<String> = text.chars().map(|c| c.to_digit(10).map(|d| if up { UP } else { DOWN }[d as usize])).collect();
    digits.filter(|d| !d.is_empty())
}

/// Makes links of the addresses that were typed as plain text.
fn with_links(spans: Vec<Span>) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for span in spans {
        if span.link.is_some() || span.code {
            out.push(span);
            continue;
        }
        let text = span.text.as_str();
        let mut done = 0;
        for word in text.split_whitespace() {
            let core = word.trim_start_matches(['(', '<', '[', '"', '\'', '“']).trim_end_matches(['.', ',', ';', ':', ')', '>', ']', '"', '\'', '”', '!', '?']);
            let Some(url) = address(core) else { continue };
            // Both are slices of `text`, so this is where the address starts in it.
            let start = core.as_ptr() as usize - text.as_ptr() as usize;
            if start > done {
                out.push(Span { text: text[done..start].to_string(), ..span.clone() });
            }
            out.push(Span { text: core.to_string(), link: Some(url), ..span.clone() });
            done = start + core.len();
        }
        if done < text.len() {
            out.push(Span { text: text[done..].to_string(), ..span.clone() });
        }
    }
    out
}

/// The web or email address a word is, if it's one.
fn address(word: &str) -> Option<Url> {
    let lower = word.to_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Url::parse(word).ok();
    }
    if lower.starts_with("www.") && lower.len() > 6 {
        return Url::parse(&format!("https://{word}")).ok();
    }
    let (name, host) = word.split_once('@')?;
    let ending = host.rsplit_once('.')?.1;
    let ok = !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._%+-".contains(c))
        && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c))
        && !host.starts_with('.')
        && ending.len() >= 2
        && ending.chars().all(|c| c.is_ascii_alphabetic());
    ok.then(|| Url::parse(&format!("mailto:{word}")).ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn announced(html: &str) -> Vec<Block> {
        let url = Url::parse("https://cms.guc.edu.eg/apps/student/CourseViewStn.aspx?id=313&sid=70").unwrap();
        let page = format!(r#"<div><div id="ContentPlaceHolderright_ContentPlaceHoldercontent_desc" class="p-xl-2">{html}</div><hr /></div>"#);
        read(&Page::parse(url, page))
    }

    /// One line per block: its marker, indent and text.
    fn lines(blocks: &[Block]) -> Vec<String> {
        blocks
            .iter()
            .map(|b| match b {
                Block::Text(t) => {
                    let heading = t.heading.map(|h| format!("h{h} ")).unwrap_or_default();
                    let marker = t.marker.as_ref().map(|m| format!("{m} ")).unwrap_or_default();
                    format!("{heading}{}{marker}{}", "  ".repeat(t.indent), t.plain())
                }
                Block::Table(t) => format!("table {}x{}", t.columns, t.rows.len()),
                Block::Image { url, .. } => format!("image {url}"),
                Block::Rule => "---".into(),
            })
            .collect()
    }

    fn texts(row: &[Cell]) -> Vec<String> {
        row.iter().map(|c| lines(&c.blocks).join("/")).collect()
    }

    #[test]
    fn no_announcement_is_nothing() {
        assert!(announced("").is_empty());
        assert!(announced("<p>&nbsp;</p><hr><p><br></p>").is_empty());
        let url = Url::parse("https://cms.guc.edu.eg/").unwrap();
        assert!(read(&Page::parse(url, "<p>Something else</p>".into())).is_empty());
    }

    #[test]
    fn reads_headings_lists_and_paragraphs() {
        let b = announced(
            r#"<h3 dir="ltr">Important&nbsp; Course Links</h3>
            <ul><li dir="ltr">Teams List<br><a href="https://docs.google.com/x?a=1&amp;b=2">https://docs.google.com/x</a>&nbsp;<strong><br></strong></li>
            <li><p>Second</p><p>More of it</p><ol type="a" start="2"><li>Inner</li></ol></li></ul>
            <p>----------------------------------</p>
            <p>Dear all,</p><p>&nbsp;</p>
            <p style="padding-left: 40px;">* Project subsystems<br>* AI module</p>
            <ol><li>One</li><li>Two</li></ol><hr>"#,
        );
        assert_eq!(
            lines(&b),
            ["h3 Important Course Links", "  • Teams List\nhttps://docs.google.com/x", "  • Second", "  More of it", "    b. Inner", "---", "Dear all,", "  * Project subsystems\n* AI module", "  1. One", "  2. Two"]
        );
        let Block::Text(item) = &b[1] else { panic!() };
        assert_eq!(item.spans[1].link.as_ref().unwrap().as_str(), "https://docs.google.com/x?a=1&b=2");
    }

    #[test]
    fn keeps_emphasis() {
        let b = announced(
            r#"<p>The <strong>project <em>progress</em></strong> is <span style="text-decoration: underline; color: #e03e2d;">due</span> <s>now</s><br>
            <span style="color: rgb(0, 0, 0); font-weight: 400">x<sup>2</sup> on the 29<sup>th</sup></span></p>"#,
        );
        let [Block::Text(t)] = &b[..] else { panic!("{b:?}") };
        assert_eq!(t.plain(), "The project progress is due now\nx² on the 29th");
        let span = |text: &str| t.spans.iter().find(|s| s.text == text).unwrap_or_else(|| panic!("{text}: {:?}", t.spans));
        assert!(span("project ").bold && !span("project ").italic);
        assert!(span("progress").bold && span("progress").italic);
        assert!(span("due").underline && span("due").red);
        assert!(span("now").strike);
        assert!(!is_red("#000000") && !is_red("#e67e23") && is_red("red") && is_red("#f00"));
    }

    #[test]
    fn reads_tables() {
        let b = announced(
            r#"<p><strong>TA Offices</strong></p><table border="1"><tbody>
            <tr><td><strong>Name</strong></td><td><strong>Office</strong></td><td><p><strong>Email</strong></p></td></tr>
            <tr><td>Someone</td><td>C1.100 (inside lab)</td><td>someone@guc.edu.eg</td></tr>
            <tr><td>&nbsp;</td><td></td><td></td></tr>
            <tr><td>Another</td><td>C2.100<br>C2.101</td></tr></tbody></table>"#,
        );
        let [_, Block::Table(t)] = &b[..] else { panic!("{b:?}") };
        assert!(t.header);
        assert_eq!((t.columns, t.rows.len()), (3, 3));
        assert_eq!(texts(&t.rows[1]), ["Someone", "C1.100 (inside lab)", "someone@guc.edu.eg"]);
        assert_eq!(texts(&t.rows[2]), ["Another", "C2.100\nC2.101", ""]);
        let Block::Text(email) = &t.rows[1][2].blocks[0] else { panic!() };
        assert_eq!(email.spans[0].link.as_ref().unwrap().as_str(), "mailto:someone@guc.edu.eg");
    }

    #[test]
    fn merged_cells_keep_their_columns() {
        let b = announced(
            r#"<table><thead><tr><th>Day</th><th colspan="2">Slots</th></tr></thead><tbody>
            <tr><td rowspan="2">Sat</td><td>9:00</td><td>T1</td></tr>
            <tr><td>10:00</td><td><ul><li>T2</li><li>T3</li></ul></td></tr>
            <tr><td colspan="99">Bring your ID</td></tr></tbody></table>"#,
        );
        let [Block::Table(t)] = &b[..] else { panic!("{b:?}") };
        assert!(t.header);
        assert_eq!(t.columns, 3);
        for row in &t.rows {
            assert_eq!(row.iter().map(|c| c.span).sum::<usize>(), t.columns);
        }
        assert_eq!(texts(&t.rows[2]), ["", "10:00", "  • T2/  • T3"]);
        assert!(t.rows[2][0].continued && !t.rows[2][1].continued);
    }

    #[test]
    fn a_box_is_not_a_table() {
        assert_eq!(lines(&announced("<table><tr><td><p>Quiz 1</p><table><tr><td>a</td><td>b</td></tr></table></td></tr></table>")), ["Quiz 1", "table 2x1"]);
        assert!(announced("<table></table>").is_empty());
    }

    #[test]
    fn reads_images_and_embeds() {
        let b = announced(
            r#"<p>Map<img src="/Uploads/map.png" alt="Map" width="600"><img src="data:image/png;base64,AAAA"> <img src="x.png" alt=":)" width="20"></p>
            <iframe src="https://www.youtube.com/embed/abc"></iframe><img src="https://example.com/a.png"><script>alert(1)</script>"#,
        );
        assert_eq!(
            lines(&b),
            ["Map", "image https://cms.guc.edu.eg/Uploads/map.png", "image data:image/png;base64,AAAA", ":)", "https://www.youtube.com/embed/abc", "image https://example.com/a.png"]
        );
        let found = images(&b);
        assert_eq!(found.iter().map(can_load).collect::<Vec<_>>(), [true, true, false]);
    }

    #[test]
    fn finds_typed_addresses() {
        let links = |s: &str| with_links(vec![Span { text: s.into(), ..Default::default() }]).into_iter().filter_map(|s| s.link.map(|l| (s.text, l.to_string()))).collect::<Vec<_>>();
        assert_eq!(
            links("See https://example.com/, (www.piazza.com) or mail some.longer-name@guc.edu.eg."),
            [
                ("https://example.com/".to_string(), "https://example.com/".to_string()),
                ("www.piazza.com".into(), "https://www.piazza.com/".into()),
                ("some.longer-name@guc.edu.eg".into(), "mailto:some.longer-name@guc.edu.eg".into()),
            ]
        );
        assert!(links("meet @ 9.30, a@b, x@y.1 and 3.5/4").is_empty());
        let whole: String = with_links(vec![Span { text: "a  b@c.de  ".into(), ..Default::default() }]).into_iter().map(|s| s.text).collect();
        assert_eq!(whole, "a  b@c.de  ");
        assert_eq!(links("javascript:alert(1)"), []);
        assert_eq!(lines(&announced(r#"<a href="javascript:alert(1)">x</a>"#)), ["x"]);
    }
}
