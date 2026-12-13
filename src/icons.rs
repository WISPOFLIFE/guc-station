//! The app's icons: one set, drawn on a 24-unit grid with a rounded 1.75 line.

use crate::theme::{self, Mood, Tokens, tokens};
use iced::widget::{Svg, svg};
use iced::{Color, Theme};

#[derive(Clone, Copy)]
pub struct Icon(&'static [u8]);

macro_rules! icon {
    ($name:ident, $body:literal) => {
        pub const $name: Icon = Icon(
            concat!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">"##,
                $body,
                "</svg>"
            )
            .as_bytes(),
        );
    };
}

icon!(HOME, r##"<path d="M4 11.2 12 4.5l8 6.7V18a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2z"/><path d="M9.8 20v-5.2h4.4V20"/>"##);
icon!(MAIL, r##"<rect x="3.5" y="5.5" width="17" height="13" rx="2.5"/><path d="m4.5 7.8 7.5 5.4 7.5-5.4"/>"##);
icon!(FOLDER, r##"<path d="M3.5 17V7a2 2 0 0 1 2-2h3.7l2.2 2.4h7.1a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>"##);
icon!(CALENDAR, r##"<rect x="4" y="5.5" width="16" height="14.5" rx="2.5"/><path d="M4 10.2h16M8.5 3.5v4M15.5 3.5v4"/>"##);
icon!(EXAM, r##"<path d="M9 5H7.5a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2H15"/><rect x="9" y="3.5" width="6" height="3.2" rx="1.2"/><path d="m9.2 13.4 2 2 3.8-4"/>"##);
icon!(GRADES, r##"<path d="M5.5 20v-6M12 20V5M18.5 20v-9.5"/>"##);
icon!(CAP, r##"<path d="m2.8 9.6 9.2-4.4 9.2 4.4-9.2 4.4z"/><path d="M6.6 11.6v4.5c1.4 1.3 3.2 2 5.4 2s4-.7 5.4-2v-4.5M21.2 9.8v4.7"/>"##);
icon!(CHECK, r##"<circle cx="12" cy="12" r="8.2"/><path d="m8.6 12.2 2.4 2.4 4.5-4.8"/>"##);
icon!(CALCULATOR, r##"<rect x="5" y="3.8" width="14" height="16.4" rx="2.5"/><path d="M8.5 8h7M8.7 12.2h.01M12 12.2h.01M15.3 12.2h.01M8.7 16h.01M12 16h.01M15.3 16h.01"/>"##);
icon!(SLIDERS, r##"<path d="M4 8h8.2M16.8 8H20M4 16h3.2M11.8 16H20"/><circle cx="14.5" cy="8" r="2.3"/><circle cx="9.5" cy="16" r="2.3"/>"##);
icon!(CARD, r##"<rect x="3.5" y="5.5" width="17" height="13" rx="2.5"/><path d="M3.5 10h17M7 14.7h3.5"/>"##);
icon!(STAR, r##"<path d="m12 4.2 2.4 4.9 5.4.8-3.9 3.8.9 5.4-4.8-2.6-4.8 2.6.9-5.4-3.9-3.8 5.4-.8z"/>"##);
icon!(BELL, r##"<path d="M6.5 10.2a5.5 5.5 0 0 1 11 0c0 4.6 1.8 5.8 1.8 5.8H4.7s1.8-1.2 1.8-5.8z"/><path d="M10 19.2a2.2 2.2 0 0 0 4 0"/>"##);
icon!(GEAR, r##"<path d="M10.44 5.48L10.64 3.00L13.36 3.00L13.56 5.48A6.7 6.7 0 0 1 15.50 6.29L17.40 4.68L19.32 6.60L17.71 8.50A6.7 6.7 0 0 1 18.52 10.44L21.00 10.64L21.00 13.36L18.52 13.56A6.7 6.7 0 0 1 17.71 15.50L19.32 17.40L17.40 19.32L15.50 17.71A6.7 6.7 0 0 1 13.56 18.52L13.36 21.00L10.64 21.00L10.44 18.52A6.7 6.7 0 0 1 8.50 17.71L6.60 19.32L4.68 17.40L6.29 15.50A6.7 6.7 0 0 1 5.48 13.56L3.00 13.36L3.00 10.64L5.48 10.44A6.7 6.7 0 0 1 6.29 8.50L4.68 6.60L6.60 4.68L8.50 6.29A6.7 6.7 0 0 1 10.44 5.48z"/><circle cx="12" cy="12" r="2.7"/>"##);
icon!(REFRESH, r##"<path d="M19.5 12a7.5 7.5 0 0 1-13.4 4.6M4.5 12a7.5 7.5 0 0 1 13.4-4.6"/><path d="M18.3 3.8v3.8h-3.8M5.7 20.2v-3.8h3.8"/>"##);
icon!(EXTERNAL, r##"<path d="M13.5 5H19v5.5M19 5l-8 8"/><path d="M10 6H7a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2v-3"/>"##);
icon!(CLIP, r##"<path d="m19 11.4-7.2 7.2a4.4 4.4 0 0 1-6.2-6.2l7.6-7.6a3 3 0 0 1 4.2 4.2l-7.5 7.5a1.5 1.5 0 0 1-2.1-2.1l6.8-6.8"/>"##);
icon!(CHEVRON, r##"<path d="m9.5 6 6 6-6 6"/>"##);
icon!(CLOSE, r##"<path d="m7 7 10 10M17 7 7 17"/>"##);
icon!(WARNING, r##"<path d="M12 4.2 20.6 19H3.4z"/><path d="M12 10v4M12 16.6h.01"/>"##);
icon!(BACK, r##"<path d="M19 12H5.5M11 6.2 5.2 12l5.8 5.8"/>"##);
icon!(FILE, r##"<path d="M13.5 4H7.5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2V9z"/><path d="M13.5 4v5h5"/>"##);
icon!(PERSON, r##"<circle cx="12" cy="8.4" r="3.6"/><path d="M5.2 19.5c.6-3.6 3.3-5.5 6.8-5.5s6.2 1.9 6.8 5.5"/>"##);
icon!(PENCIL, r##"<path d="m5 19 .9-3.9L15.6 5.4a1.9 1.9 0 0 1 2.7 0l.3.3a1.9 1.9 0 0 1 0 2.7L8.9 18.1z"/><path d="m13.8 7.2 3 3"/>"##);

fn draw<'a>(icon: Icon, size: f32, color: impl Fn(&Tokens) -> Color + 'a) -> Svg<'a, Theme> {
    svg(svg::Handle::from_memory(icon.0)).width(size).height(size).style(move |theme: &Theme, _| svg::Style { color: Some(color(&tokens(theme))) })
}

pub fn icon<'a>(icon: Icon, size: f32) -> Svg<'a, Theme> {
    draw(icon, size, |t| t.text)
}

pub fn muted<'a>(icon: Icon, size: f32) -> Svg<'a, Theme> {
    draw(icon, size, |t| t.muted)
}

pub fn accent<'a>(icon: Icon, size: f32) -> Svg<'a, Theme> {
    draw(icon, size, |t| t.link)
}

/// On the sidebar.
pub fn rail<'a>(icon: Icon, size: f32) -> Svg<'a, Theme> {
    draw(icon, size, |t| t.rail_muted)
}

/// For the filled primary button.
pub fn on_accent<'a>(icon: Icon, size: f32) -> Svg<'a, Theme> {
    draw(icon, size, |t| t.on_accent)
}

/// On a badge's colour.
pub fn on_mood<'a>(icon: Icon, size: f32, mood: Mood) -> Svg<'a, Theme> {
    draw(icon, size, move |t| theme::on_mood(mood, t))
}
