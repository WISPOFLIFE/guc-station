//! Colour tokens and widget styles. Every surface colour is derived from the
//! five palette colours, so a new theme only needs its three base colours.

use iced::widget::{button, checkbox, container, pick_list, rule, scrollable, text, text_editor, text_input};
use iced::{Background, Border, Color, Font, Shadow, Theme, font, theme::Palette};
use serde::{Deserialize, Serialize};

pub const FAMILY: &str = "IBM Plex Sans";
pub const REGULAR: Font = Font::with_name(FAMILY);
pub const MEDIUM: Font = Font { weight: font::Weight::Medium, ..REGULAR };
pub const SEMIBOLD: Font = Font { weight: font::Weight::Semibold, ..REGULAR };
// For announcements, in fonts that come with Windows: the app's own has no italics here.
pub const ITALIC: Font = Font { style: font::Style::Italic, ..Font::with_name("Segoe UI") };
pub const ITALIC_BOLD: Font = Font { weight: font::Weight::Bold, ..ITALIC };
pub const CODE: Font = Font::with_name("Consolas");

/// Corner radius of buttons, inputs and menu items.
pub const CONTROL: f32 = 6.0;
/// Corner radius of cards.
const CARD: f32 = 10.0;

// The Sage theme's own five colours.
const CREAM: u32 = 0xF0EAD2;
const PALE_SAGE: u32 = 0xDDE5B6;
const SAGE: u32 = 0xADC178;
const TAN: u32 = 0xA98467;
const ESPRESSO: u32 = 0x45362D;

/// The page in Cherry Blossom Dark.
const CHARCOAL: u32 = 0x2A2528;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AppTheme {
    #[default]
    Sage,
    Dark,
    Light,
    CherryBlossom,
    CherryBlossomDark,
    XboxGreen,
    MatteBlack,
    Midnight,
    Ember,
    Parchment,
}

impl AppTheme {
    pub const ALL: [AppTheme; 10] = [
        AppTheme::Sage,
        AppTheme::Dark,
        AppTheme::Light,
        AppTheme::CherryBlossom,
        AppTheme::CherryBlossomDark,
        AppTheme::XboxGreen,
        AppTheme::MatteBlack,
        AppTheme::Midnight,
        AppTheme::Ember,
        AppTheme::Parchment,
    ];

    pub fn name(self) -> &'static str {
        match self {
            AppTheme::Sage => "Sage",
            AppTheme::Dark => "Dark",
            AppTheme::Light => "Light",
            AppTheme::CherryBlossom => "Cherry Blossom",
            AppTheme::CherryBlossomDark => "Cherry Blossom Dark",
            AppTheme::XboxGreen => "Xbox Green",
            AppTheme::MatteBlack => "Matte Black",
            AppTheme::Midnight => "Midnight",
            AppTheme::Ember => "Ember",
            AppTheme::Parchment => "Parchment",
        }
    }

    /// (background, text, accent)
    fn colors(self) -> (u32, u32, u32) {
        match self {
            AppTheme::Sage => (CREAM, ESPRESSO, SAGE),
            AppTheme::Dark => (0x131517, 0xE6E8EB, 0x35BBA9),
            AppTheme::Light => (0xF5F4F0, 0x1C1E21, 0x0A675C),
            AppTheme::CherryBlossom => (0xFBEEF3, 0x3A1F2B, 0xA52660),
            AppTheme::CherryBlossomDark => (CHARCOAL, 0xFBEFF3, 0xF7A8C4),
            AppTheme::XboxGreen => (0x0D130D, 0xE7F0E5, 0x5DC21E),
            AppTheme::MatteBlack => (0x0B0B0C, 0xECECEC, 0xD4D4D4),
            AppTheme::Midnight => (0x0E1626, 0xE3E9F5, 0x7DB0FF),
            AppTheme::Ember => (0x1A1310, 0xF2E6DC, 0xFF8F52),
            AppTheme::Parchment => (0xF3EAD7, 0x33291C, 0x85540F),
        }
    }

    pub fn build(self) -> Theme {
        let (background, text, primary) = self.colors();
        let background = hex(background);
        let dark = luminance(background) < 0.5;
        let palette = Palette {
            background,
            text: hex(text),
            primary: hex(primary),
            success: if dark { hex(0x5BBF86) } else { hex(0x1E7A47) },
            danger: if dark { hex(0xEF6B63) } else { hex(0xB3261E) },
        };
        Theme::custom(self.name().to_string(), palette)
    }
}

/// Derived colours used across the UI.
pub struct Tokens {
    pub bg: Color,
    pub surface: Color,
    pub surface_hover: Color,
    /// Buttons and other controls, one step above the card they sit on.
    pub raised: Color,
    /// The sidebar, one step below the page, and what's written on it.
    pub rail: Color,
    pub rail_text: Color,
    pub rail_muted: Color,
    /// Inside text inputs.
    pub field: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    /// The accent as text or a thin outline, where it has to stand out from the page.
    pub link: Color,
    pub on_accent: Color,
    pub danger: Color,
    pub dark: bool,
    /// The Sage theme, which brings colours of its own.
    sage: bool,
}

pub fn tokens(theme: &Theme) -> Tokens {
    let p = theme.palette();
    if p.background == hex(CREAM) {
        return sage();
    }
    if p.background == hex(CHARCOAL) {
        return blossom_dark(p);
    }
    let dark = luminance(p.background) < 0.5;
    let toward_text = |amount: f32| mix(p.background, p.text, amount);
    Tokens {
        bg: p.background,
        surface: if dark { toward_text(0.08) } else { mix(p.background, Color::WHITE, 0.8) },
        surface_hover: toward_text(if dark { 0.12 } else { 0.05 }),
        rail: if dark { mix(p.background, Color::BLACK, 0.3) } else { mix(p.background, p.text, 0.05) },
        rail_text: p.text,
        rail_muted: toward_text(if dark { 0.66 } else { 0.78 }),
        field: if dark { p.background } else { Color::WHITE },
        raised: toward_text(if dark { 0.15 } else { 0.08 }),
        border: toward_text(if dark { 0.16 } else { 0.14 }),
        text: p.text,
        muted: toward_text(if dark { 0.66 } else { 0.78 }),
        accent: p.primary,
        link: p.primary,
        on_accent: on(p.primary),
        danger: p.danger,
        dark,
        sage: false,
    }
}

/// Espresso sidebar, cream page, sage for whatever is selected. The sage is
/// too pale to read as text on cream, so links use a deeper one.
fn sage() -> Tokens {
    let (cream, pale, sage, tan, espresso) = (hex(CREAM), hex(PALE_SAGE), hex(SAGE), hex(TAN), hex(ESPRESSO));
    let surface = mix(cream, Color::WHITE, 0.6);
    Tokens {
        bg: cream,
        surface,
        surface_hover: mix(surface, pale, 0.55),
        raised: pale,
        rail: espresso,
        rail_text: cream,
        rail_muted: mix(tan, cream, 0.55),
        field: mix(cream, Color::WHITE, 0.85),
        border: mix(cream, tan, 0.4),
        text: espresso,
        muted: mix(espresso, tan, 0.3),
        accent: sage,
        link: hex(0x4F6326),
        on_accent: espresso,
        danger: hex(0xA3392A),
        dark: false,
        sage: true,
    }
}

/// Warm charcoal, with blossom pink for whatever is selected. Derived the usual
/// way, the sidebar would be close to black; here it's a step up from the page.
fn blossom_dark(p: Palette) -> Tokens {
    Tokens {
        bg: p.background,
        surface: hex(0x342E32),
        surface_hover: hex(0x413A3E),
        raised: hex(0x4B4348),
        rail: hex(0x3D2F36),
        rail_text: p.text,
        rail_muted: hex(0xD6C0CA),
        field: p.background,
        border: hex(0x51484D),
        text: p.text,
        muted: hex(0xCDBCC4),
        accent: p.primary,
        link: p.primary,
        on_accent: hex(0x3A1226),
        danger: p.danger,
        dark: true,
        sage: false,
    }
}

/// Black or white, whichever reads better on a solid colour.
fn on(color: Color) -> Color {
    if contrast(color, hex(0x111315)) > contrast(color, Color::WHITE) { hex(0x111315) } else { Color::WHITE }
}

pub fn app_bg(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style { background: Some(t.bg.into()), text_color: Some(t.text), ..Default::default() }
}

pub fn sidebar(theme: &Theme) -> container::Style {
    container::Style { background: Some(tokens(theme).rail.into()), text_color: Some(tokens(theme).rail_text), ..Default::default() }
}

/// The card around the sign-in form.
pub fn sign_in(theme: &Theme) -> container::Style {
    panel(theme)
}

/// A content panel: one level of elevation, never nested.
pub fn panel(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: Some(t.surface.into()),
        border: Border { color: t.border, width: 1.0, radius: CARD.into() },
        ..Default::default()
    }
}

pub fn banner_error(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: Some(mix(t.bg, t.danger, 0.14).into()),
        text_color: Some(if t.dark { mix(t.danger, Color::WHITE, 0.45) } else { mix(t.danger, Color::BLACK, 0.2) }),
        border: Border { color: mix(t.bg, t.danger, 0.35), width: 1.0, radius: CONTROL.into() },
        ..Default::default()
    }
}

pub fn table_header(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: Some(t.surface_hover.into()),
        text_color: Some(t.muted),
        border: Border { radius: CONTROL.into(), ..Default::default() },
        ..Default::default()
    }
}

pub fn table_row(stripe: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let t = tokens(theme);
        container::Style {
            background: stripe.then(|| Background::Color(mix(t.surface, t.text, 0.025))),
            border: Border { radius: 6.0.into(), ..Default::default() },
            ..Default::default()
        }
    }
}

pub fn primary_button(theme: &Theme, status: button::Status) -> button::Style {
    let t = tokens(theme);
    let bg = match status {
        button::Status::Hovered => mix(t.accent, t.text, 0.12),
        button::Status::Pressed => mix(t.accent, t.bg, 0.15),
        button::Status::Disabled => mix(t.bg, t.accent, 0.35),
        button::Status::Active => t.accent,
    };
    button::Style {
        background: Some(bg.into()),
        text_color: t.on_accent,
        border: Border { radius: CONTROL.into(), ..Default::default() },
        shadow: Shadow::default(),
    }
}

pub fn secondary_button(theme: &Theme, status: button::Status) -> button::Style {
    let t = tokens(theme);
    let bg = match status {
        button::Status::Hovered => mix(t.raised, t.text, 0.08),
        button::Status::Pressed => mix(t.raised, t.bg, 0.3),
        button::Status::Disabled => mix(t.raised, t.bg, 0.5),
        button::Status::Active => t.raised,
    };
    button::Style {
        background: Some(bg.into()),
        text_color: if status == button::Status::Disabled { t.muted } else { t.text },
        border: Border { radius: CONTROL.into(), ..Default::default() },
        shadow: Shadow::default(),
    }
}

pub fn ghost_button(theme: &Theme, status: button::Status) -> button::Style {
    let t = tokens(theme);
    button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed).then(|| t.surface_hover.into()),
        text_color: if status == button::Status::Disabled { mix(t.surface, t.muted, 0.6) } else { t.text },
        border: Border { radius: CONTROL.into(), ..Default::default() },
        shadow: Shadow::default(),
    }
}

pub fn link_button(theme: &Theme, status: button::Status) -> button::Style {
    let t = tokens(theme);
    button::Style {
        background: None,
        text_color: if status == button::Status::Hovered { mix(t.link, t.text, 0.25) } else { t.link },
        border: Border::default(),
        shadow: Shadow::default(),
    }
}

/// One of a few choices side by side. The highlight behind the active one is
/// drawn by `motion::slide`.
pub fn nav_item(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let t = tokens(theme);
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: (hovered && !active).then(|| t.surface_hover.into()),
            text_color: if active { t.on_accent } else { mix(t.surface, t.text, 0.84) },
            border: Border { radius: CONTROL.into(), ..Default::default() },
            shadow: Shadow::default(),
        }
    }
}

/// A page in the sidebar. Its highlight is drawn by `motion::slide` too.
pub fn rail_item(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let t = tokens(theme);
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: (hovered && !active).then(|| mix(t.rail, t.rail_text, 0.12).into()),
            text_color: if active { t.on_accent } else { mix(t.rail, t.rail_text, 0.88) },
            border: Border { radius: CONTROL.into(), ..Default::default() },
            shadow: Shadow::default(),
        }
    }
}

pub fn rail_muted(theme: &Theme) -> text::Style {
    text::Style { color: Some(tokens(theme).rail_muted) }
}

/// A full-width clickable row, e.g. a message in the inbox.
pub fn list_row(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let t = tokens(theme);
        let bg = if selected {
            Some(t.raised.into())
        } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            Some(t.surface_hover.into())
        } else {
            None
        };
        button::Style { background: bg, text_color: t.text,
            border: Border { color: if selected { t.link } else { Color::TRANSPARENT }, width: if selected { 1.5 } else { 0.0 }, radius: CONTROL.into() },
            shadow: Shadow::default(),
        }
    }
}

pub fn input(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let t = tokens(theme);
    let border = match status {
        text_input::Status::Focused => t.link,
        text_input::Status::Hovered => mix(t.border, t.text, 0.2),
        _ => t.border,
    };
    text_input::Style {
        background: t.field.into(),
        border: Border { color: border, width: 1.0, radius: CONTROL.into() },
        icon: t.muted,
        placeholder: t.muted,
        value: t.text,
        selection: mix(t.bg, t.accent, 0.4),
    }
}

/// An editable text area, framed like a text input.
pub fn editor(theme: &Theme, status: text_editor::Status) -> text_editor::Style {
    let t = tokens(theme);
    let border = match status {
        text_editor::Status::Focused => t.link,
        text_editor::Status::Hovered => mix(t.border, t.text, 0.2),
        _ => t.border,
    };
    text_editor::Style {
        background: t.field.into(),
        border: Border { color: border, width: 1.0, radius: CONTROL.into() },
        icon: t.muted,
        placeholder: t.muted,
        value: t.text,
        selection: mix(t.bg, t.accent, 0.4),
    }
}

/// A PDF page that hasn't been drawn yet: paper-coloured, so drawing it doesn't flash.
pub fn pdf_page(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style { background: Some(mix(Color::WHITE, t.bg, 0.12).into()), text_color: Some(Color::from_rgb(0.45, 0.45, 0.45)), ..Default::default() }
}

/// A pop-up card, lifted off the page.
pub fn dialog(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: Some(t.surface.into()),
        border: Border { color: t.border, width: 1.0, radius: CARD.into() },
        shadow: Shadow { color: Color { a: 0.35, ..Color::BLACK }, offset: iced::Vector::new(0.0, 8.0), blur_radius: 28.0 },
        text_color: Some(t.text),
    }
}

/// A toast, which lies over cards and so has to stand apart from them.
pub fn toast(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: Some((if t.dark { t.raised } else { t.surface }).into()),
        border: Border { color: mix(t.border, t.text, 0.15), width: 1.0, radius: CARD.into() },
        ..dialog(theme)
    }
}

pub fn select(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let t = tokens(theme);
    pick_list::Style {
        text_color: t.text,
        placeholder_color: t.muted,
        handle_color: t.muted,
        background: (if matches!(status, pick_list::Status::Hovered) { mix(t.raised, t.text, 0.08) } else { t.raised }).into(),
        border: Border {
            color: if matches!(status, pick_list::Status::Opened) { t.link } else { Color::TRANSPARENT },
            width: 1.0,
            radius: CONTROL.into(),
        },
    }
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::from_rgb(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t)
}

/// WCAG contrast ratio between two colours.
fn contrast(a: Color, b: Color) -> f32 {
    let linear = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let lum = |c: Color| 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b);
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn luminance(c: Color) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

fn hex(v: u32) -> Color {
    Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// A button that looks like what's inside it, e.g. a switch and its label.
pub fn plain_button(theme: &Theme, _status: button::Status) -> button::Style {
    button::Style { background: None, text_color: tokens(theme).text, border: Border::default(), shadow: Shadow::default() }
}

pub fn hairline(theme: &Theme) -> rule::Style {
    let t = tokens(theme);
    rule::Style { color: mix(t.surface, t.text, 0.07), width: 1, radius: 0.0.into(), fill_mode: rule::FillMode::Full }
}

/// The mail body: a text editor that looks like plain text but can be selected.
pub fn reader(theme: &Theme, _status: text_editor::Status) -> text_editor::Style {
    let t = tokens(theme);
    text_editor::Style {
        background: Color::TRANSPARENT.into(),
        border: Border::default(),
        icon: t.muted,
        placeholder: t.muted,
        value: t.text,
        selection: mix(t.bg, t.accent, 0.4),
    }
}

/// An empty slot in the week grid: only an outline.
pub fn slot_free(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style { border: Border { color: mix(t.surface, t.text, 0.07), width: 1.0, radius: CONTROL.into() }, ..Default::default() }
}

/// Where a class stands today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotState {
    Plain,
    Now,
    Next,
    Finished,
}

/// A class in the week: the one on now is solid accent, the next is outlined
/// in it, and finished ones lose their fill.
pub fn slot_class(state: SlotState) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let t = tokens(theme);
        let (background, text) = match state {
            SlotState::Now => (t.accent, t.on_accent),
            SlotState::Finished => (t.surface, t.muted),
            _ => (t.surface_hover, t.text),
        };
        let (color, width) = match state {
            SlotState::Next => (t.link, 2.0),
            SlotState::Finished => (t.border, 1.0),
            _ => (Color::TRANSPARENT, 0.0),
        };
        container::Style {
            background: Some(background.into()),
            text_color: Some(text),
            border: Border { color, width, radius: CONTROL.into() },
            ..Default::default()
        }
    }
}

/// Second-line text on a slot.
pub fn slot_detail(state: SlotState) -> impl Fn(&Theme) -> text::Style {
    move |theme| {
        let t = tokens(theme);
        text::Style { color: Some(if state == SlotState::Now { t.on_accent } else { t.muted }) }
    }
}

// ---------------------------------------------------------------- colour by course or person

/// Solid colours, as on a metro map.
const TONES: [(u32, u32); 7] = [
    (0x6EC1FF, 0x1A5FA8),
    (0x5FD68B, 0x17693A),
    (0xFF8FB8, 0xA82A6B),
    (0xB9A2FF, 0x5B3FB5),
    (0x4FD8D0, 0x0B6870),
    (0xFF8B7B, 0xB03A2A),
    (0xC3E060, 0x566B00),
];

/// The same, in earth colours that sit with the Sage theme.
const SAGE_TONES: [u32; 7] = [0x3F6470, 0x3E6B4A, 0xA04A34, 0x7A4A66, 0x7D5A3C, 0x75610F, 0x5C6E2E];

/// Picks the colour a course or person always gets. Course numbers are close
/// together, so going by the number keeps one semester's courses apart.
pub fn tone(key: &str) -> usize {
    let digits: String = key.chars().filter(char::is_ascii_digit).collect();
    let n = digits.parse::<usize>().unwrap_or_else(|_| key.bytes().fold(7usize, |h, b| h.wrapping_mul(31).wrapping_add(b.to_ascii_lowercase() as usize)));
    n % TONES.len()
}

pub fn tone_color(tone: usize, t: &Tokens) -> Color {
    if t.sage {
        return hex(SAGE_TONES[tone % SAGE_TONES.len()]);
    }
    let (dark, light) = TONES[tone % TONES.len()];
    hex(if t.dark { dark } else { light })
}

/// The solid block behind a course code.
pub fn tile(tone: usize) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let color = tone_color(tone, &tokens(theme));
        container::Style {
            background: Some(color.into()),
            text_color: Some(on(color)),
            border: Border { radius: CONTROL.into(), ..Default::default() },
            ..Default::default()
        }
    }
}

/// The block behind someone's initials: neutral, so a full inbox stays calm.
pub fn initials(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: Some(t.raised.into()),
        text_color: Some(t.text),
        border: Border { radius: CONTROL.into(), ..Default::default() },
        ..Default::default()
    }
}

/// How a status reads at a glance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Quiet,
    Good,
    Fair,
    Notice,
    Warning,
    Danger,
    Accent,
}

pub fn mood_color(mood: Mood, t: &Tokens) -> Color {
    // For dark themes, light themes, and Sage.
    let pick = |dark: u32, light: u32, sage: u32| hex(if t.sage { sage } else if t.dark { dark } else { light });
    match mood {
        Mood::Quiet => t.muted,
        Mood::Good => pick(0x5FD68B, 0x17693A, 0x3E6B4A),
        Mood::Fair => pick(0x6EC1FF, 0x1A5FA8, 0x3F6470),
        Mood::Notice => pick(0xFFD166, 0x7A5600, 0x7D6410),
        Mood::Warning => pick(0xFFA060, 0x9A430A, 0x9A5420),
        Mood::Danger => pick(0xFF8A80, 0xB3261E, 0xA3392A),
        Mood::Accent => t.accent,
    }
}

/// What's written on a badge.
pub fn on_mood(mood: Mood, t: &Tokens) -> Color {
    match mood {
        Mood::Quiet => t.text,
        Mood::Accent => t.on_accent,
        _ => on(mood_color(mood, t)),
    }
}

pub fn badge(mood: Mood) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let t = tokens(theme);
        container::Style {
            background: Some((if mood == Mood::Quiet { t.raised } else { mood_color(mood, &t) }).into()),
            text_color: Some(on_mood(mood, &t)),
            border: Border { radius: 4.0.into(), ..Default::default() },
            ..Default::default()
        }
    }
}

/// A badge's colours on a square block, e.g. an exam's date.
pub fn badge_tile(mood: Mood) -> impl Fn(&Theme) -> container::Style {
    move |theme| container::Style { border: Border { radius: CONTROL.into(), ..Default::default() }, ..badge(mood)(theme) }
}

pub fn mark_color(mood: Mood, t: &Tokens) -> Color {
    if mood == Mood::Quiet { mix(t.raised, t.text, 0.06) } else { mood_color(mood, t) }
}

/// A filled block in a status colour, e.g. the unread dot.
pub fn mark(mood: Mood) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let t = tokens(theme);
        let color = mark_color(mood, &t);
        container::Style { background: Some(color.into()), border: Border { radius: 2.0.into(), ..Default::default() }, ..Default::default() }
    }
}

/// How good a share of the marks is.
pub fn score_mood(share: f32) -> Mood {
    match share {
        s if s >= 0.8 => Mood::Good,
        s if s >= 0.6 => Mood::Fair,
        s if s >= 0.5 => Mood::Notice,
        _ => Mood::Danger,
    }
}

/// A whole card that can be clicked.
pub fn card_button(theme: &Theme, status: button::Status) -> button::Style {
    let t = tokens(theme);
    let card = panel(theme);
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some((if hovered { t.surface_hover } else { t.surface }).into()),
        text_color: t.text,
        border: card.border,
        shadow: card.shadow,
    }
}

/// A round button holding only an icon.
pub fn round_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let t = tokens(theme);
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some((if active { t.accent } else if hovered { mix(t.raised, t.text, 0.08) } else { t.raised }).into()),
            text_color: t.text,
            border: Border { radius: CONTROL.into(), ..Default::default() },
            shadow: Shadow::default(),
        }
    }
}

/// The scrollbar: thin, quiet, and the accent while it's dragged.
pub fn scroll(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let t = tokens(theme);
    let (hot, dragged) = match status {
        scrollable::Status::Active => (false, false),
        scrollable::Status::Hovered { is_horizontal_scrollbar_hovered: h, is_vertical_scrollbar_hovered: v } => (h || v, false),
        scrollable::Status::Dragged { .. } => (true, true),
    };
    let color = if dragged { t.link } else { mix(t.bg, t.text, if hot { 0.4 } else { 0.22 }) };
    let rail = scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller { color, border: Border { radius: 8.0.into(), ..Default::default() } },
    };
    scrollable::Style { container: container::Style::default(), vertical_rail: rail, horizontal_rail: rail, gap: None }
}

/// A readable colour for a GUC letter grade on this theme's panels, from green
/// for an A to red for an F. Anything else (e.g. a pass) keeps the normal text colour.
pub fn grade_color(letter: &str, theme: &Theme) -> Color {
    let t = tokens(theme);
    let pick = |dark: u32, light: u32, sage: u32| hex(if t.sage { sage } else if t.dark { dark } else { light });
    match letter.trim().chars().next().map(|c| c.to_ascii_uppercase()) {
        Some('A') => pick(0x5BC98A, 0x17693A, 0x3E6B4A),
        Some('B') => pick(0x63B3F2, 0x1A5FA8, 0x3F6470),
        Some('C') => pick(0xE8C14A, 0x7E5A00, 0x75610F),
        Some('D') => pick(0xF2944F, 0xA8480A, 0x9A5420),
        Some('F') => pick(0xF0726A, 0xB3261E, 0xA3392A),
        _ => t.text,
    }
}

/// A letter grade's chip.
pub fn grade_chip(letter: &str) -> impl Fn(&Theme) -> container::Style + use<> {
    let letter = letter.to_string();
    move |theme| {
        let t = tokens(theme);
        let color = grade_color(&letter, theme);
        container::Style {
            background: Some((if color == t.text { t.raised } else { color }).into()),
            text_color: Some(if color == t.text { t.text } else { on(color) }),
            border: Border { radius: 4.0.into(), ..Default::default() },
            ..Default::default()
        }
    }
}

/// A switch's track and knob, `on` of the way from off to on.
pub fn switch(t: &Tokens, on: f32) -> (Color, Color) {
    (mix(mix(t.raised, t.text, 0.18), t.accent, on), mix(t.text, t.on_accent, on))
}

/// A loading placeholder, `wave` of the way through its pulse. It shows
/// shapes, not text, so it stays faint.
pub fn bone(t: &Tokens, wave: f32) -> Color {
    mix(t.surface, mix(t.raised, t.text, 0.04), 0.35 + 0.65 * wave)
}

pub fn check(theme: &Theme, status: checkbox::Status) -> checkbox::Style {
    let t = tokens(theme);
    let (checkbox::Status::Active { is_checked } | checkbox::Status::Hovered { is_checked } | checkbox::Status::Disabled { is_checked }) = status;
    let hovered = matches!(status, checkbox::Status::Hovered { .. });
    checkbox::Style {
        background: (if is_checked { t.accent } else if hovered { mix(t.raised, t.text, 0.1) } else { t.raised }).into(),
        icon_color: t.on_accent,
        border: Border { color: if is_checked { t.link } else { mix(t.border, t.text, 0.2) }, width: 1.0, radius: 5.0.into() },
        text_color: None,
    }
}

/// A theme's card in the Settings picker.
pub fn theme_card(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let t = tokens(theme);
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: (selected || hovered).then(|| (if selected { t.raised } else { t.surface_hover }).into()),
            text_color: t.text,
            border: Border { color: if selected { t.link } else { Color::TRANSPARENT }, width: 2.0, radius: CARD.into() },
            shadow: Shadow::default(),
        }
    }
}

/// A flat block of colour, for drawing theme previews.
pub fn swatch(color: Color, radius: f32, border: Option<Color>) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(color.into()),
        border: Border { color: border.unwrap_or(Color::TRANSPARENT), width: if border.is_some() { 1.0 } else { 0.0 }, radius: radius.into() },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grades_get_distinct_colours() {
        let theme = AppTheme::Dark.build();
        let colours = ["A+", "B", "C-", "D+", "F"].map(|g| grade_color(g, &theme));
        for (i, a) in colours.iter().enumerate() {
            assert!(colours[i + 1..].iter().all(|b| a != b));
        }
        assert_eq!(grade_color("a-", &theme), grade_color("A", &theme));
        assert_eq!(grade_color("Pass", &theme), tokens(&theme).text);
    }

    #[test]
    fn one_semesters_courses_look_different() {
        let tones = ["CSEN 701", "DMET 702", "DMET 703", "DMET 704", "DMET 706"].map(tone);
        for (i, a) in tones.iter().enumerate() {
            assert!(tones[i + 1..].iter().all(|b| a != b));
        }
        assert_eq!(tone("DMET 702"), tone("DMET702"));
    }

    #[test]
    fn every_theme_is_readable() {
        let mut failures = Vec::new();
        for choice in AppTheme::ALL {
            let t = tokens(&choice.build());
            let mut pending = Vec::new();
            let mut check = |what: &'static str, fg: Color, bg: Color| pending.push((what, fg, bg));
            for (what, fg, bg) in [
                ("text on background", t.text, t.bg),
                ("text on panel", t.text, t.surface),
                ("muted on background", t.muted, t.bg),
                ("muted on panel", t.muted, t.surface),
                ("muted on table header", t.muted, t.surface_hover),
                ("text on button", t.text, t.raised),
                ("nav label", mix(t.surface, t.text, 0.84), t.surface),
                ("link on panel", t.link, t.surface),
                ("link on background", t.link, t.bg),
                ("link on selected item", t.link, t.raised),
                ("muted on raised", t.muted, t.raised),
                ("muted on selected item", t.muted, t.raised),
                ("muted on sidebar", t.rail_muted, t.rail),
                ("nav label on sidebar", mix(t.rail, t.rail_text, 0.88), t.rail),
                ("button label", t.on_accent, t.accent),
                ("grade A", grade_color("A-", &choice.build()), t.surface),
                ("grade B", grade_color("B+", &choice.build()), t.surface),
                ("grade C", grade_color("C", &choice.build()), t.surface),
                ("grade D", grade_color("D", &choice.build()), t.surface),
                ("grade F", grade_color("F", &choice.build()), t.surface),
            ] {
                check(what, fg, bg);
            }
            for i in 0..TONES.len() {
                check("course code on its tile", on(tone_color(i, &t)), tone_color(i, &t));
            }
            for mood in [Mood::Good, Mood::Fair, Mood::Notice, Mood::Warning, Mood::Danger, Mood::Accent] {
                let color = mood_color(mood, &t);
                check("badge", if mood == Mood::Accent { t.on_accent } else { on(color) }, color);
            }
            for (what, fg, bg) in pending {
                let ratio = contrast(fg, bg);
                if ratio < 4.5 {
                    failures.push(format!("{}: {what} is only {ratio:.2}:1", choice.name()));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("
"));
    }
}
