//! The app's small movements: buttons that ease between states, the highlight
//! that slides along a menu, pages that fade in, bars that fill, toasts that
//! come and go, and the pulsing placeholders shown while something loads.
//!
//! iced 0.13 has no animation of its own, so these widgets keep their own
//! progress and ask for another frame only while something is moving. An idle
//! window is never redrawn because of them.

use crate::theme::{self, Mood, Tokens, tokens};
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, overlay};
use iced::event::{self, Event};
use iced::widget::button::{Status, Style};
use iced::window::{self, RedrawRequest};
use iced::{Background, Border, Color, Element, Length, Padding, Point, Rectangle, Size, Theme, Transformation, Vector, mouse, touch};
use std::cell::Cell;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const HOVER: f32 = 0.12;
const PRESS: f32 = 0.08;
const SLIDE: f32 = 0.20;
const FADE: f32 = 0.20;
const TOAST_IN: f32 = 0.30;
const TOAST_OUT: f32 = 0.22;
const POPUP: f32 = 0.16;
const SWITCH: f32 = 0.15;
const FILL: f32 = 0.50;
/// How far a new page rises as it fades in.
const RISE: f32 = 8.0;
/// How often a placeholder is redrawn. Its pulse is slow, so it needs few frames.
const PULSE_FRAME: Duration = Duration::from_millis(33);

static STILL: AtomicBool = AtomicBool::new(false);

/// Turns movement off, for people who switched it off in Windows.
pub fn set_still(still: bool) {
    STILL.store(still, Ordering::Relaxed);
}

fn still() -> bool {
    STILL.load(Ordering::Relaxed)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A number on its way from one value to another: quick at first, then settling.
#[derive(Debug, Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    start: Instant,
    secs: f32,
}

impl Glide {
    fn at(value: f32) -> Self {
        Glide { from: value, to: value, start: Instant::now(), secs: 0.0 }
    }

    fn run(from: f32, to: f32, secs: f32, delay: f32) -> Self {
        if still() {
            return Self::at(to);
        }
        Glide { from, to, start: Instant::now() + Duration::from_secs_f32(delay), secs }
    }

    /// Heads for `to` from wherever it is now. Does nothing if already heading there.
    fn go(&mut self, to: f32, secs: f32) {
        if self.to != to {
            *self = Self::run(self.value(Instant::now()), to, secs, 0.0);
        }
    }

    fn progress(&self, now: Instant) -> f32 {
        if self.secs <= 0.0 { 1.0 } else { (now.saturating_duration_since(self.start).as_secs_f32() / self.secs).min(1.0) }
    }

    fn value(&self, now: Instant) -> f32 {
        lerp(self.from, self.to, 1.0 - (1.0 - self.progress(now)).powi(3))
    }

    fn moving(&self, now: Instant) -> bool {
        self.from != self.to && self.progress(now) < 1.0
    }
}

/// The moment of a redraw, when the event is one.
fn redraw(event: &Event) -> Option<Instant> {
    match event {
        Event::Window(window::Event::RedrawRequested(now)) => Some(*now),
        _ => None,
    }
}

/// Scales about the middle of `bounds`.
fn scaled(bounds: Rectangle, scale: f32) -> Transformation {
    let middle = bounds.center();
    Transformation::translate(middle.x * (1.0 - scale), middle.y * (1.0 - scale)) * Transformation::scale(scale)
}

// ---------------------------------------------------------------- buttons

type StyleFn<'a> = Box<dyn Fn(&Theme, Status) -> Style + 'a>;

/// iced's button, except that it eases between its styles and gives a little
/// when pressed.
pub struct Button<'a, Message, Renderer = iced::Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    on_press: Option<Message>,
    width: Length,
    padding: Padding,
    clip: bool,
    style: StyleFn<'a>,
}

pub fn button<'a, Message, Renderer: renderer::Renderer>(content: impl Into<Element<'a, Message, Theme, Renderer>>) -> Button<'a, Message, Renderer> {
    let content = content.into();
    let width = content.as_widget().size_hint().width.fluid();
    Button { content, on_press: None, width, padding: Padding::from([5, 10]), clip: false, style: Box::new(iced::widget::button::primary) }
}

impl<'a, Message, Renderer> Button<'a, Message, Renderer> {
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    pub fn clip(mut self, clip: bool) -> Self {
        self.clip = clip;
        self
    }

    pub fn style(mut self, style: impl Fn(&Theme, Status) -> Style + 'a) -> Self {
        self.style = Box::new(style);
        self
    }

    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }

    /// Without a message the button is disabled.
    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }
}

struct ButtonState {
    is_pressed: bool,
    hover: Glide,
    press: Glide,
    /// The mouse was over it at the last frame, whether or not something covers it.
    under: bool,
    /// The same, unless something covers it, which only drawing finds out.
    reached: Cell<bool>,
}

fn blend_color(a: Color, b: Color, t: f32) -> Color {
    Color { r: lerp(a.r, b.r, t), g: lerp(a.g, b.g, t), b: lerp(a.b, b.b, t), a: lerp(a.a, b.a, t) }
}

/// No background fades as the other one's colour, see-through, so it doesn't pass through grey.
fn blend_background(a: Option<Background>, b: Option<Background>, t: f32) -> Option<Background> {
    let clear = |c: Color| Color { a: 0.0, ..c };
    match (a, b) {
        (Some(Background::Color(a)), Some(Background::Color(b))) => Some(blend_color(a, b, t).into()),
        (None, Some(Background::Color(b))) => Some(blend_color(clear(b), b, t).into()),
        (Some(Background::Color(a)), None) => Some(blend_color(a, clear(a), t).into()),
        (a, b) => if t < 0.5 { a } else { b },
    }
}

fn blend(a: Style, b: Style, t: f32) -> Style {
    if t <= 0.0 {
        return a;
    }
    Style {
        background: blend_background(a.background, b.background, t),
        text_color: blend_color(a.text_color, b.text_color, t),
        border: Border { color: blend_color(a.border.color, b.border.color, t), width: lerp(a.border.width, b.border.width, t), radius: b.border.radius },
        shadow: b.shadow,
    }
}

impl<Message: Clone, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer> for Button<'_, Message, Renderer> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ButtonState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(ButtonState { is_pressed: false, hover: Glide::at(0.0), press: Glide::at(0.0), under: false, reached: Cell::new(false) })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.content.as_widget().size_hint().height.fluid())
    }

    fn layout(&self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let height = self.content.as_widget().size_hint().height.fluid();
        layout::padded(limits, self.width, height, self.padding, |limits| self.content.as_widget().layout(&mut tree.children[0], renderer, limits))
    }

    fn operate(&self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        operation.container(None, layout.bounds(), &mut |operation| {
            self.content.as_widget().operate(&mut tree.children[0], layout.children().next().unwrap(), renderer, operation);
        });
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> event::Status {
        let inside = layout.children().next().unwrap();
        let taken = self.content.as_widget_mut().on_event(&mut tree.children[0], event.clone(), inside, cursor, renderer, clipboard, shell, viewport);
        if taken == event::Status::Captured {
            return taken;
        }

        let state = tree.state.downcast_mut::<ButtonState>();
        let over = cursor.is_over(layout.bounds());
        if let Some(now) = redraw(&event) {
            if over != state.under {
                state.under = over;
                shell.request_redraw(RedrawRequest::NextFrame);
            }
            let over = over && state.reached.get() && self.on_press.is_some();
            let pressed = over && state.is_pressed;
            state.hover.go(if over { 1.0 } else { 0.0 }, HOVER);
            state.press.go(if pressed { 1.0 } else { 0.0 }, if pressed { PRESS } else { HOVER });
            if state.hover.moving(now) || state.press.moving(now) {
                shell.request_redraw(RedrawRequest::NextFrame);
            }
            return event::Status::Ignored;
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) | Event::Touch(touch::Event::FingerPressed { .. }) if over && self.on_press.is_some() => {
                state.is_pressed = true;
                event::Status::Captured
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) | Event::Touch(touch::Event::FingerLifted { .. }) if state.is_pressed => {
                state.is_pressed = false;
                match &self.on_press {
                    Some(message) => {
                        if over {
                            shell.publish(message.clone());
                        }
                        event::Status::Captured
                    }
                    None => event::Status::Ignored,
                }
            }
            Event::Touch(touch::Event::FingerLost { .. }) => {
                state.is_pressed = false;
                event::Status::Ignored
            }
            _ => event::Status::Ignored,
        }
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, _style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_ref::<ButtonState>();
        let now = Instant::now();
        let (hover, press) = (state.hover.value(now), state.press.value(now));
        state.reached.set(cursor.is_over(bounds));
        let style = if self.on_press.is_none() {
            (self.style)(theme, Status::Disabled)
        } else {
            let hovered = blend((self.style)(theme, Status::Active), (self.style)(theme, Status::Hovered), hover);
            blend(hovered, (self.style)(theme, Status::Pressed), press)
        };

        let face = |renderer: &mut Renderer| {
            if style.background.is_some() || style.border.width > 0.0 || style.shadow.color.a > 0.0 {
                renderer.fill_quad(Quad { bounds, border: style.border, shadow: style.shadow }, style.background.unwrap_or(Background::Color(Color::TRANSPARENT)));
            }
            let viewport = if self.clip { bounds.intersection(viewport).unwrap_or(*viewport) } else { *viewport };
            let text = renderer::Style { text_color: style.text_color };
            self.content.as_widget().draw(&tree.children[0], renderer, theme, &text, layout.children().next().unwrap(), cursor, &viewport);
        };
        if press > 0.0 && bounds.width > 0.0 {
            // The same small give at the edges, however wide the button is.
            let give = (3.0 / bounds.width).min(0.04) * press;
            renderer.with_transformation(scaled(bounds, 1.0 - give), face);
        } else {
            face(renderer);
        }
    }

    fn mouse_interaction(&self, _tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, _viewport: &Rectangle, _renderer: &Renderer) -> mouse::Interaction {
        if self.on_press.is_some() && cursor.is_over(layout.bounds()) { mouse::Interaction::Pointer } else { mouse::Interaction::default() }
    }

    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'_>, renderer: &Renderer, translation: Vector) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), renderer, translation)
    }
}

impl<'a, Message: Clone + 'a, Renderer: renderer::Renderer + 'a> From<Button<'a, Message, Renderer>> for Element<'a, Message, Theme, Renderer> {
    fn from(button: Button<'a, Message, Renderer>) -> Self {
        Element::new(button)
    }
}

// ---------------------------------------------------------------- wrappers

/// The parts of `Widget` that pass straight through to `content`, for the
/// wrappers below that only change how it's drawn.
macro_rules! pass_through {
    () => {
        fn children(&self) -> Vec<Tree> {
            vec![Tree::new(&self.content)]
        }

        fn size(&self) -> Size<Length> {
            self.content.as_widget().size()
        }

        fn size_hint(&self) -> Size<Length> {
            self.content.as_widget().size_hint()
        }

        fn operate(&self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
            self.content.as_widget().operate(&mut tree.children[0], layout, renderer, operation);
        }

        fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer) -> mouse::Interaction {
            self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
        }

        fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'_>, renderer: &Renderer, translation: Vector) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
            self.content.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, translation)
        }

        fn on_event(
            &mut self,
            tree: &mut Tree,
            event: Event,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            renderer: &Renderer,
            clipboard: &mut dyn Clipboard,
            shell: &mut Shell<'_, Message>,
            viewport: &Rectangle,
        ) -> event::Status {
            if redraw(&event).is_some_and(|now| Self::moving(tree, now)) {
                shell.request_redraw(RedrawRequest::NextFrame);
            }
            self.content.as_widget_mut().on_event(&mut tree.children[0], event, layout, cursor, renderer, clipboard, shell, viewport)
        }
    };
}

/// What something sits on, which it fades in from.
pub type Ground = fn(&Tokens) -> Color;
pub const PAGE: Ground = |t| t.bg;
pub const CARD: Ground = |t| t.surface;

/// Names what's being shown, so a change of it can be noticed.
pub fn key(of: impl std::fmt::Debug) -> String {
    format!("{of:?}")
}

/// Fades its content in, rising slightly, when it first appears and whenever
/// `key` changes.
pub struct Reveal<'a, Message, Renderer> {
    key: String,
    ground: Ground,
    content: Element<'a, Message, Theme, Renderer>,
}

pub fn reveal<'a, Message: 'a, Renderer: renderer::Renderer + 'a>(key: String, ground: Ground, content: impl Into<Element<'a, Message, Theme, Renderer>>) -> Element<'a, Message, Theme, Renderer> {
    Element::new(Reveal { key, ground, content: content.into() })
}

struct RevealState {
    key: String,
    shown: Glide,
}

impl<Message, Renderer> Reveal<'_, Message, Renderer> {
    fn moving(tree: &Tree, now: Instant) -> bool {
        tree.state.downcast_ref::<RevealState>().shown.moving(now)
    }
}

impl<Message, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer> for Reveal<'_, Message, Renderer> {
    pass_through!();

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<RevealState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(RevealState { key: self.key.clone(), shown: Glide::run(0.0, 1.0, FADE, 0.0) })
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<RevealState>();
        if state.key == self.key {
            tree.diff_children(std::slice::from_ref(&self.content));
        } else {
            state.key = self.key.clone();
            state.shown = Glide::run(0.0, 1.0, FADE, 0.0);
            // Something else now, so it starts afresh: its bars fill up again too.
            tree.children = vec![Tree::new(&self.content)];
        }
    }

    fn layout(&self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget().layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        let shown = tree.state.downcast_ref::<RevealState>().shown.value(Instant::now());
        let content = |renderer: &mut Renderer| self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
        if shown >= 1.0 {
            return content(renderer);
        }
        let Some(visible) = layout.bounds().intersection(viewport) else { return };
        renderer.with_layer(visible, |renderer| renderer.with_translation(Vector::new(0.0, RISE * (1.0 - shown)), content));
        // iced can't make a whole widget see-through, so what's behind it is drawn over it instead.
        renderer.with_layer(visible, |renderer| {
            let veil = Color { a: 1.0 - shown, ..(self.ground)(&tokens(theme)) };
            renderer.fill_quad(Quad { bounds: visible, ..Default::default() }, veil);
        });
    }
}

/// A pop-up over the dimmed page: the page darkens as the card grows into place.
pub struct Popup<'a, Message, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
}

pub fn popup<'a, Message: 'a, Renderer: renderer::Renderer + 'a>(content: impl Into<Element<'a, Message, Theme, Renderer>>) -> Element<'a, Message, Theme, Renderer> {
    Element::new(Popup { content: content.into() })
}

impl<Message, Renderer> Popup<'_, Message, Renderer> {
    fn moving(tree: &Tree, now: Instant) -> bool {
        tree.state.downcast_ref::<Glide>().moving(now)
    }
}

impl<Message, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer> for Popup<'_, Message, Renderer> {
    pass_through!();

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Glide>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Glide::run(0.0, 1.0, POPUP, 0.0))
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn layout(&self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget().layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        let shown = tree.state.downcast_ref::<Glide>().value(Instant::now());
        let bounds = layout.bounds();
        renderer.fill_quad(Quad { bounds, ..Default::default() }, Color { a: 0.55 * shown, ..Color::BLACK });
        let content = |renderer: &mut Renderer| self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
        if shown >= 1.0 { content(renderer) } else { renderer.with_transformation(scaled(bounds, lerp(0.95, 1.0, shown)), content) }
    }
}

/// A row or column of choices with the highlight drawn behind the active one.
/// When another is picked, the highlight slides over to it.
pub struct Slide<'a, Message, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    active: Option<usize>,
}

/// `active` counts the children of `content`, which is a `Row` or `Column`.
pub fn slide<'a, Message: 'a, Renderer: renderer::Renderer + 'a>(content: impl Into<Element<'a, Message, Theme, Renderer>>, active: Option<usize>) -> Element<'a, Message, Theme, Renderer> {
    Element::new(Slide { content: content.into(), active })
}

struct SlideState {
    active: Option<usize>,
    from: Rectangle,
    /// Where the active choice is, once laid out.
    to: Option<Rectangle>,
    moved: Glide,
}

impl SlideState {
    fn highlight(&self, now: Instant) -> Option<Rectangle> {
        let (a, b, t) = (self.from, self.to?, self.moved.value(now));
        Some(Rectangle { x: lerp(a.x, b.x, t), y: lerp(a.y, b.y, t), width: lerp(a.width, b.width, t), height: lerp(a.height, b.height, t) })
    }
}

impl<Message, Renderer> Slide<'_, Message, Renderer> {
    fn moving(tree: &Tree, now: Instant) -> bool {
        tree.state.downcast_ref::<SlideState>().moved.moving(now)
    }
}

impl<Message, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer> for Slide<'_, Message, Renderer> {
    pass_through!();

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<SlideState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(SlideState { active: self.active, from: Rectangle::default(), to: None, moved: Glide::at(1.0) })
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<SlideState>();
        if state.active != self.active {
            state.active = self.active;
            // With nowhere to come from, it simply appears.
            state.moved = match state.highlight(Instant::now()) {
                Some(here) => {
                    state.from = here;
                    Glide::run(0.0, 1.0, SLIDE, 0.0)
                }
                None => Glide::at(1.0),
            };
        }
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn layout(&self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let node = self.content.as_widget().layout(&mut tree.children[0], renderer, limits);
        tree.state.downcast_mut::<SlideState>().to = self.active.and_then(|i| node.children().get(i)).map(layout::Node::bounds);
        node
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        let (state, now) = (tree.state.downcast_ref::<SlideState>(), Instant::now());
        if let Some((highlight, spot)) = state.highlight(now).zip(state.to) {
            let accent = tokens(theme).accent;
            let mut light = |at: Rectangle, strength: f32| {
                let bounds = at + (layout.position() - Point::ORIGIN);
                renderer.fill_quad(Quad { bounds, border: Border { radius: theme::CONTROL.into(), ..Default::default() }, ..Default::default() }, Color { a: strength, ..accent });
            };
            // The new choice's label is already in the highlight's colours, so its
            // spot lights up at once for it to be read by.
            if state.moved.moving(now) {
                light(spot, (0.5 + state.moved.value(now)).min(1.0));
            }
            light(highlight, 1.0);
        }
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }
}

// ---------------------------------------------------------------- toasts

/// A toast's slide in from the window's edge, its time on screen, and its
/// slide out. The ones above it move up and down smoothly as it comes and goes.
pub struct Toast<'a, Message, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    id: u64,
    life: Option<f32>,
    leaving: bool,
    on_time_up: Message,
    on_gone: Message,
}

/// The gap under each toast.
pub const TOAST_GAP: f32 = 10.0;
/// How far past its own width a toast starts, to clear the window's edge and its shadow.
const OFF_EDGE: f32 = 60.0;

/// `life` is how many seconds it stays, or none to stay until closed. Time
/// stands still while the mouse is on it.
pub fn toast<'a, Message: Clone + 'a, Renderer: renderer::Renderer + 'a>(
    id: u64,
    life: Option<f32>,
    leaving: bool,
    on_time_up: Message,
    on_gone: Message,
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Element<'a, Message, Theme, Renderer> {
    Element::new(Toast { content: content.into(), id, life, leaving, on_time_up, on_gone })
}

struct ToastState {
    id: u64,
    shown: Glide,
    /// Whether the layout already has the final height.
    settled: bool,
    life: Option<f32>,
    /// Seconds still to go, as of `counted`.
    left: f32,
    counted: Instant,
    held: bool,
}

impl ToastState {
    fn new(id: u64, life: Option<f32>) -> Self {
        ToastState { id, shown: Glide::run(0.0, 1.0, TOAST_IN, 0.0), settled: false, life, left: life.unwrap_or(0.0), counted: Instant::now(), held: false }
    }
}

impl<Message: Clone, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer> for Toast<'_, Message, Renderer> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ToastState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(ToastState::new(self.id, self.life))
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<ToastState>();
        if state.id != self.id {
            *state = ToastState::new(self.id, self.life);
        } else if state.life != self.life {
            // What it was waiting for is done, so its time starts now.
            (state.life, state.left, state.counted) = (self.life, self.life.unwrap_or(0.0), Instant::now());
        }
        if self.leaving && state.shown.to != 0.0 {
            state.shown.go(0.0, TOAST_OUT);
            state.settled = false;
        }
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.content.as_widget().size().width, Length::Shrink)
    }

    fn layout(&self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let shown = tree.state.downcast_ref::<ToastState>().shown.value(Instant::now());
        let card = self.content.as_widget().layout(&mut tree.children[0], renderer, limits);
        let size = card.size();
        layout::Node::with_children(Size::new(size.width, (size.height + TOAST_GAP) * shown), vec![card])
    }

    fn operate(&self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.content.as_widget().operate(&mut tree.children[0], layout.children().next().unwrap(), renderer, operation);
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> event::Status {
        let card = layout.children().next().unwrap();
        let over = cursor.is_over(card.bounds());
        let state = tree.state.downcast_mut::<ToastState>();
        if let Some(now) = redraw(&event) {
            if !state.settled {
                state.settled = !state.shown.moving(now);
                shell.invalidate_layout();
                if !state.settled {
                    shell.request_redraw(RedrawRequest::NextFrame);
                } else if self.leaving {
                    shell.publish(self.on_gone.clone());
                }
            }
            if state.life.is_some() && !self.leaving {
                if !state.held {
                    state.left -= now.saturating_duration_since(state.counted).as_secs_f32();
                }
                (state.counted, state.held) = (now, over);
                if state.left <= 0.0 {
                    shell.publish(self.on_time_up.clone());
                } else if !over {
                    shell.request_redraw(RedrawRequest::At(now + Duration::from_secs_f32(state.left)));
                }
            }
        }
        let pressed = matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_)) | Event::Touch(touch::Event::FingerPressed { .. }));
        let status = self.content.as_widget_mut().on_event(&mut tree.children[0], event, card, cursor, renderer, clipboard, shell, viewport);
        // A click on the card isn't meant for the page under it.
        if pressed && over { event::Status::Captured } else { status }
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer) -> mouse::Interaction {
        let card = layout.children().next().unwrap();
        let inside = self.content.as_widget().mouse_interaction(&tree.children[0], card, cursor, viewport, renderer);
        if cursor.is_over(card.bounds()) { inside.max(mouse::Interaction::Idle) } else { inside }
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        let card = layout.children().next().unwrap();
        let away = 1.0 - tree.state.downcast_ref::<ToastState>().shown.value(Instant::now());
        let content = |renderer: &mut Renderer| self.content.as_widget().draw(&tree.children[0], renderer, theme, style, card, cursor, viewport);
        if away > 0.0 { renderer.with_translation(Vector::new((card.bounds().width + OFF_EDGE) * away, 0.0), content) } else { content(renderer) }
    }
}

// ---------------------------------------------------------------- bars and switches

/// A solid bar that fills up to `share` when it appears.
pub struct Bar {
    width: Length,
    height: f32,
    share: f32,
    mood: Mood,
    delay: f32,
}

pub fn bar(width: impl Into<Length>, height: f32, share: f32, mood: Mood) -> Bar {
    Bar { width: width.into(), height, share: share.clamp(0.0, 1.0), mood, delay: 0.0 }
}

impl Bar {
    /// Seconds to wait first, so bars in a row fill one after another.
    pub fn delay(mut self, secs: f32) -> Self {
        self.delay = secs;
        self
    }
}

impl<Message, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer> for Bar {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Glide>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Glide::run(0.0, self.share, FILL, self.delay))
    }

    fn diff(&self, tree: &mut Tree) {
        tree.state.downcast_mut::<Glide>().go(self.share, FILL);
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Fixed(self.height))
    }

    fn layout(&self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, self.width, self.height)
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) -> event::Status {
        if redraw(&event).is_some_and(|now| tree.state.downcast_ref::<Glide>().moving(now)) {
            shell.request_redraw(RedrawRequest::NextFrame);
        }
        event::Status::Ignored
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, _style: &renderer::Style, layout: Layout<'_>, _cursor: mouse::Cursor, _viewport: &Rectangle) {
        let t = tokens(theme);
        let bounds = layout.bounds();
        let border = Border { radius: 2.0.into(), ..Default::default() };
        renderer.fill_quad(Quad { bounds, border, ..Default::default() }, theme::mark_color(Mood::Quiet, &t));
        let width = bounds.width * tree.state.downcast_ref::<Glide>().value(Instant::now());
        if width > 0.5 {
            renderer.fill_quad(Quad { bounds: Rectangle { width, ..bounds }, border, ..Default::default() }, theme::mark_color(self.mood, &t));
        }
    }
}

impl<'a, Message: 'a, Renderer: renderer::Renderer + 'a> From<Bar> for Element<'a, Message, Theme, Renderer> {
    fn from(bar: Bar) -> Self {
        Element::new(bar)
    }
}

/// An on/off switch whose knob slides across. Only the picture: the button
/// around it does the switching.
pub struct Switch {
    pub on: bool,
}

const SWITCH_SIZE: Size = Size::new(32.0, 18.0);

impl<Message, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer> for Switch {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Glide>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Glide::at(if self.on { 1.0 } else { 0.0 }))
    }

    fn diff(&self, tree: &mut Tree) {
        tree.state.downcast_mut::<Glide>().go(if self.on { 1.0 } else { 0.0 }, SWITCH);
    }

    fn size(&self) -> Size<Length> {
        Size::new(SWITCH_SIZE.width.into(), SWITCH_SIZE.height.into())
    }

    fn layout(&self, _tree: &mut Tree, _renderer: &Renderer, _limits: &layout::Limits) -> layout::Node {
        layout::Node::new(SWITCH_SIZE)
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) -> event::Status {
        if redraw(&event).is_some_and(|now| tree.state.downcast_ref::<Glide>().moving(now)) {
            shell.request_redraw(RedrawRequest::NextFrame);
        }
        event::Status::Ignored
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, _style: &renderer::Style, layout: Layout<'_>, _cursor: mouse::Cursor, _viewport: &Rectangle) {
        const GAP: f32 = 3.0;
        let on = tree.state.downcast_ref::<Glide>().value(Instant::now());
        let (track, knob) = theme::switch(&tokens(theme), on);
        let bounds = layout.bounds();
        let size = bounds.height - GAP * 2.0;
        let square = |radius: f32| Border { radius: radius.into(), ..Default::default() };
        renderer.fill_quad(Quad { bounds, border: square(theme::CONTROL), ..Default::default() }, track);
        let x = lerp(bounds.x + GAP, bounds.x + bounds.width - GAP - size, on);
        renderer.fill_quad(Quad { bounds: Rectangle { x, y: bounds.y + GAP, width: size, height: size }, border: square(theme::CONTROL - 2.0), ..Default::default() }, knob);
    }
}

impl<'a, Message: 'a, Renderer: renderer::Renderer + 'a> From<Switch> for Element<'a, Message, Theme, Renderer> {
    fn from(switch: Switch) -> Self {
        Element::new(switch)
    }
}

// ---------------------------------------------------------------- placeholders

/// Every placeholder keeps the same time, so the pulse crosses the page as one wave.
static PULSE: LazyLock<Instant> = LazyLock::new(Instant::now);

/// A block standing in for something that's still loading.
pub struct Bone {
    width: Length,
    height: f32,
}

pub fn bone(width: impl Into<Length>, height: f32) -> Bone {
    Bone { width: width.into(), height }
}

/// How bright the wave is at a point, from 0 to 1.
fn pulse(at: Point, secs: f32) -> f32 {
    let phase = secs / 1.6 - (at.x + at.y * 0.5) / 1400.0;
    0.5 + 0.5 * (phase * std::f32::consts::TAU).sin()
}

impl<Message, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer> for Bone {
    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Fixed(self.height))
    }

    fn layout(&self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, self.width, self.height)
    }

    fn on_event(
        &mut self,
        _tree: &mut Tree,
        event: Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) -> event::Status {
        if let Some(now) = redraw(&event).filter(|_| !still()) {
            shell.request_redraw(RedrawRequest::At(now + PULSE_FRAME));
        }
        event::Status::Ignored
    }

    fn draw(&self, _tree: &Tree, renderer: &mut Renderer, theme: &Theme, _style: &renderer::Style, layout: Layout<'_>, _cursor: mouse::Cursor, _viewport: &Rectangle) {
        let bounds = layout.bounds();
        let wave = if still() { 0.5 } else { pulse(bounds.center(), PULSE.elapsed().as_secs_f32()) };
        let radius = (self.height / 2.0).min(theme::CONTROL);
        renderer.fill_quad(Quad { bounds, border: Border { radius: radius.into(), ..Default::default() }, ..Default::default() }, theme::bone(&tokens(theme), wave));
    }
}

impl<'a, Message: 'a, Renderer: renderer::Renderer + 'a> From<Bone> for Element<'a, Message, Theme, Renderer> {
    fn from(bone: Bone) -> Self {
        Element::new(bone)
    }
}

// iced's stand-in renderer for tests only exists in debug builds.
#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use iced::advanced::clipboard;
    use iced::widget::{Column, Space};

    const AREA: Size = Size::new(200.0, 200.0);

    /// A widget on its own, without a window.
    struct Stage {
        tree: Tree,
        node: layout::Node,
    }

    /// What one event led to.
    struct Outcome {
        messages: Vec<u8>,
        redraw: Option<RedrawRequest>,
        relayout: bool,
    }

    impl Stage {
        fn new(element: &Element<'_, u8, Theme, ()>) -> Self {
            let mut stage = Stage { tree: Tree::new(element), node: layout::Node::default() };
            stage.lay_out(element);
            stage
        }

        fn lay_out(&mut self, element: &Element<'_, u8, Theme, ()>) {
            self.node = element.as_widget().layout(&mut self.tree, &(), &layout::Limits::new(Size::ZERO, AREA));
        }

        fn show(&mut self, element: &Element<'_, u8, Theme, ()>) {
            self.tree.diff(element);
            self.lay_out(element);
        }

        fn send(&mut self, element: &mut Element<'_, u8, Theme, ()>, event: Event, at: Point) -> Outcome {
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            element.as_widget_mut().on_event(&mut self.tree, event, Layout::new(&self.node), mouse::Cursor::Available(at), &(), &mut clipboard::Null, &mut shell, &Rectangle::with_size(AREA));
            let (redraw, relayout) = (shell.redraw_request(), shell.is_layout_invalid());
            Outcome { messages, redraw, relayout }
        }

        fn frame(&mut self, element: &mut Element<'_, u8, Theme, ()>, at: Point, later: f32) -> Outcome {
            self.send(element, Event::Window(window::Event::RedrawRequested(Instant::now() + Duration::from_secs_f32(later))), at)
        }
    }

    const ON: Point = Point::new(5.0, 5.0);
    const OFF: Point = Point::new(150.0, 150.0);
    const DOWN: Event = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    const UP: Event = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));

    fn sample(message: Option<u8>) -> Element<'static, u8, Theme, ()> {
        button(Space::new(40, 20)).on_press_maybe(message).into()
    }

    #[test]
    fn button_presses_only_when_released_over_it() {
        let mut b = sample(Some(7));
        let mut stage = Stage::new(&b);
        assert!(stage.send(&mut b, DOWN, ON).messages.is_empty());
        assert_eq!(stage.send(&mut b, UP, ON).messages, [7]);
        stage.send(&mut b, DOWN, ON);
        assert!(stage.send(&mut b, UP, OFF).messages.is_empty());

        let mut disabled = sample(None);
        let mut stage = Stage::new(&disabled);
        stage.send(&mut disabled, DOWN, ON);
        assert!(stage.send(&mut disabled, UP, ON).messages.is_empty());
    }

    #[test]
    fn frames_stop_once_nothing_moves() {
        let mut b = sample(Some(7));
        let mut stage = Stage::new(&b);
        assert_eq!(stage.frame(&mut b, OFF, 0.0).redraw, None);
        // Covered: one more frame to find that out, then nothing.
        assert_eq!(stage.frame(&mut b, ON, 0.0).redraw, Some(RedrawRequest::NextFrame));
        assert_eq!(stage.frame(&mut b, ON, 0.0).redraw, None);
        stage.tree.state.downcast_ref::<ButtonState>().reached.set(true);
        assert_eq!(stage.frame(&mut b, ON, 0.0).redraw, Some(RedrawRequest::NextFrame));
        assert_eq!(stage.frame(&mut b, ON, 1.0).redraw, None);

        let mut page: Element<'_, u8, Theme, ()> = reveal(key(1), PAGE, Space::new(40, 20));
        let mut stage = Stage::new(&page);
        assert_eq!(stage.frame(&mut page, OFF, 0.0).redraw, Some(RedrawRequest::NextFrame));
        assert_eq!(stage.frame(&mut page, OFF, 1.0).redraw, None);
    }

    #[test]
    fn reveal_replays_only_for_something_new() {
        let page = |k: u8| -> Element<'_, u8, Theme, ()> { reveal(key(k), PAGE, Space::new(40, 20)) };
        let shown = |stage: &Stage| stage.tree.state.downcast_ref::<RevealState>().shown;
        let mut stage = Stage::new(&page(1));
        stage.tree.state.downcast_mut::<RevealState>().shown = Glide::at(1.0);
        stage.show(&page(1));
        assert!(!shown(&stage).moving(Instant::now()));
        stage.show(&page(2));
        assert!(shown(&stage).moving(Instant::now()));
    }

    #[test]
    fn highlight_slides_to_the_new_choice() {
        let menu = |active| -> Element<'_, u8, Theme, ()> {
            let items = (0..3).map(|_| Space::new(40, 20).into());
            slide(Column::with_children(items), active)
        };
        let at = |stage: &Stage, later: f32| stage.tree.state.downcast_ref::<SlideState>().highlight(Instant::now() + Duration::from_secs_f32(later)).map(|r| r.y);
        let mut stage = Stage::new(&menu(Some(0)));
        assert_eq!(at(&stage, 0.0), Some(0.0));
        stage.show(&menu(Some(2)));
        assert!(at(&stage, 0.0).unwrap() < 30.0);
        assert!((1.0..40.0).contains(&at(&stage, 0.05).unwrap()));
        assert_eq!(at(&stage, 1.0), Some(40.0));
        stage.show(&menu(None));
        assert_eq!(at(&stage, 0.0), None);
    }

    const TIME_UP: u8 = 1;
    const GONE: u8 = 2;

    fn note(life: Option<f32>, leaving: bool) -> Element<'static, u8, Theme, ()> {
        toast(9, life, leaving, TIME_UP, GONE, Space::new(100, 30))
    }

    #[test]
    fn toast_leaves_when_its_time_is_up() {
        let mut t = note(Some(5.0), false);
        let mut stage = Stage::new(&t);
        assert!(stage.frame(&mut t, OFF, 0.0).relayout);
        let resting = stage.frame(&mut t, OFF, 1.0);
        assert!(resting.messages.is_empty() && matches!(resting.redraw, Some(RedrawRequest::At(_))));
        assert_eq!(stage.frame(&mut t, OFF, 5.5).messages, [TIME_UP]);

        let mut leaving = note(Some(5.0), true);
        stage.show(&leaving);
        assert!(stage.frame(&mut leaving, OFF, 0.0).messages.is_empty());
        let last = stage.frame(&mut leaving, OFF, 1.0);
        assert_eq!((last.messages, last.redraw), (vec![GONE], None));
    }

    #[test]
    fn toast_waits_while_the_mouse_is_on_it() {
        let mut t = note(Some(5.0), false);
        let mut stage = Stage::new(&t);
        stage.frame(&mut t, OFF, 1.0);
        assert_eq!(stage.frame(&mut t, ON, 2.0).redraw, None);
        assert!(stage.frame(&mut t, OFF, 60.0).messages.is_empty());
        assert_eq!(stage.frame(&mut t, OFF, 64.0).messages, [TIME_UP]);
    }

    #[test]
    fn toast_without_a_time_stays_until_it_gets_one() {
        let mut busy = note(None, false);
        let mut stage = Stage::new(&busy);
        assert!(stage.frame(&mut busy, OFF, 600.0).messages.is_empty());
        let mut done = note(Some(5.0), false);
        stage.show(&done);
        assert!(stage.frame(&mut done, OFF, 1.0).messages.is_empty());
        assert_eq!(stage.frame(&mut done, OFF, 6.0).messages, [TIME_UP]);
    }

    #[test]
    fn pulse_stays_in_range() {
        for i in 0..200 {
            let wave = pulse(Point::new(i as f32 * 13.0, i as f32 * 5.0), i as f32 * 0.1);
            assert!((0.0..=1.0).contains(&wave));
        }
    }
}
