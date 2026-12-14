use crate::Message;
use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        widget::{self, tree, Operation, Tree},
        Clipboard, Layout, Renderer as _, Shell, Widget,
    },
    widget::button as native,
    Border, Color, Element, Event, Length, Padding, Rectangle, Size, Theme,
};

/// Whether the latest input came from the keyboard, which is when the
/// browser's `:focus-visible` draws a focus ring.
static KEYBOARD_MODALITY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The next programmatic focus draws its ring, which a click that opens a card would otherwise hide.
pub(crate) fn keyboard_focus() {
    KEYBOARD_MODALITY.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn note_modality(event: &Event) {
    use std::sync::atomic::Ordering;
    match event {
        Event::Keyboard(iced::keyboard::Event::KeyPressed { .. }) => {
            KEYBOARD_MODALITY.store(true, Ordering::Relaxed)
        }
        Event::Mouse(mouse::Event::ButtonPressed(_))
        | Event::Touch(iced::touch::Event::FingerPressed { .. }) => {
            KEYBOARD_MODALITY.store(false, Ordering::Relaxed)
        }
        _ => {}
    }
}

/// `outline: 2px solid var(--blue); outline-offset: 1px`.
const FOCUS_RING_WIDTH: f32 = 2.0;
const FOCUS_RING_OFFSET: f32 = 1.0;

#[derive(Default)]
struct FocusState {
    id: Option<widget::Id>,
    focused: bool,
    visible: bool,
    pointer: bool,
    enter: bool,
    space: bool,
}
impl widget::operation::focusable::Focusable for FocusState {
    fn is_focused(&self) -> bool {
        self.focused
    }
    fn focus(&mut self) {
        self.focused = true;
        self.visible =
            !self.pointer && KEYBOARD_MODALITY.load(std::sync::atomic::Ordering::Relaxed);
        self.pointer = false;
    }
    fn unfocus(&mut self) {
        self.focused = false;
        self.visible = false;
        self.pointer = false;
        self.enter = false;
        self.space = false;
    }
}
impl FocusState {
    fn activation(&mut self, key: iced::keyboard::key::Named, down: bool) -> bool {
        use iced::keyboard::key::Named;
        match key {
            Named::Enter => {
                let fire = down && !self.enter;
                self.enter = down;
                fire
            }
            Named::Space => {
                let fire = !down && self.space;
                self.space = down;
                fire
            }
            _ => false,
        }
    }
}
pub(crate) struct Button<'a> {
    inner: native::Button<'a, Message>,
    id: Option<widget::Id>,
    press: Option<Message>,
}
pub(crate) fn button<'a>(content: impl Into<Element<'a, Message>>) -> Button<'a> {
    Button {
        inner: native::Button::new(content),
        id: None,
        press: None,
    }
}
impl<'a> Button<'a> {
    pub(crate) fn id(mut self, id: impl Into<widget::Id>) -> Self {
        self.id = Some(id.into());
        self
    }
    pub(crate) fn padding(mut self, value: impl Into<Padding>) -> Self {
        self.inner = self.inner.padding(value);
        self
    }
    pub(crate) fn width(mut self, value: impl Into<Length>) -> Self {
        self.inner = self.inner.width(value);
        self
    }
    pub(crate) fn height(mut self, value: impl Into<Length>) -> Self {
        self.inner = self.inner.height(value);
        self
    }
    pub(crate) fn style(
        mut self,
        style: impl Fn(&Theme, native::Status) -> native::Style + 'a,
    ) -> Self {
        self.inner = self.inner.style(style);
        self
    }
    pub(crate) fn on_press(self, message: Message) -> Self {
        self.on_press_maybe(Some(message))
    }
    pub(crate) fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.inner = self.inner.on_press_maybe(message.clone());
        self.press = message;
        self
    }
}
impl<'a> From<Button<'a>> for Element<'a, Message> {
    fn from(button: Button<'a>) -> Self {
        Element::new(Focus {
            inner: button.inner.into(),
            id: button.id,
            press: button.press,
            space_only: false,
        })
    }
}
pub(crate) fn region<'a>(
    inner: impl Into<Element<'a, Message>>,
    press: Option<Message>,
) -> Element<'a, Message> {
    Element::new(Focus {
        inner: inner.into(),
        id: None,
        press,
        space_only: false,
    })
}
struct Focus<'a> {
    inner: Element<'a, Message>,
    id: Option<widget::Id>,
    press: Option<Message>,
    space_only: bool,
}
impl Widget<Message, Theme, iced::Renderer> for Focus<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<FocusState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(FocusState {
            id: Some(self.id.clone().unwrap_or_else(widget::Id::unique)),
            ..Default::default()
        })
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.inner)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.inner));
    }
    fn size(&self) -> Size<Length> {
        self.inner.as_widget().size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.inner
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<FocusState>();
        if self.press.is_some() {
            let id = state.id.clone();
            operation.focusable(id.as_ref(), layout.bounds(), state);
        }
        self.inner
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        use widget::operation::focusable::Focusable;
        note_modality(event);
        let state = tree.state.downcast_mut::<FocusState>();
        if matches!(
            event,
            Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab),
                ..
            })
        ) && state.focused
        {
            state.visible = true;
        }
        if self.press.is_none() {
            state.unfocus();
        }
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                | Event::Touch(iced::touch::Event::FingerPressed { .. })
        ) {
            let point = match event {
                Event::Touch(iced::touch::Event::FingerPressed { position, .. }) => Some(*position),
                _ => cursor.position(),
            };
            if self.press.is_some() && point.is_some_and(|point| layout.bounds().contains(point)) {
                state.focused = true;
                state.visible = false;
                state.pointer = true;
                if let Some(id) = &state.id {
                    shell.publish(Message::FocusControl(id.clone()));
                }
            } else {
                state.unfocus();
            }
        }
        if matches!(event, Event::Window(iced::window::Event::Unfocused)) {
            state.enter = false;
            state.space = false;
        }
        if state.focused && self.press.is_some() {
            let key = match event {
                Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key: iced::keyboard::Key::Named(key),
                    ..
                }) => Some((*key, true)),
                Event::Keyboard(iced::keyboard::Event::KeyReleased {
                    key: iced::keyboard::Key::Named(key),
                    ..
                }) => Some((*key, false)),
                _ => None,
            };
            if let Some((key, down)) = key.filter(|(key, _)| {
                matches!(
                    key,
                    iced::keyboard::key::Named::Enter | iced::keyboard::key::Named::Space
                )
            }) {
                if self.space_only && key == iced::keyboard::key::Named::Enter {
                    return;
                }
                if state.activation(key, down) {
                    shell.publish(self.press.clone().unwrap());
                }
                shell.capture_event();
                shell.request_redraw();
                return;
            }
        }
        self.inner.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.inner.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        let state = tree.state.downcast_ref::<FocusState>();
        if state.focused && state.visible && self.press.is_some() {
            let d = super::design::Design::of(theme);
            let target = if self.space_only {
                layout
                    .children()
                    .next()
                    .map(|child| child.bounds())
                    .unwrap_or(layout.bounds())
            } else {
                layout.bounds()
            };
            let grow = FOCUS_RING_WIDTH + FOCUS_RING_OFFSET;
            renderer.fill_quad(
                renderer::Quad {
                    bounds: target.expand(grow),
                    border: Border {
                        color: d.color("blue"),
                        width: FOCUS_RING_WIDTH,
                        radius: (d.px("radius-btn") + grow).into(),
                    },
                    ..Default::default()
                },
                Color::TRANSPARENT,
            );
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.inner.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut Tree,
        layout: Layout<'a>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: iced::Vector,
    ) -> Option<overlay::Element<'a, Message, Theme, iced::Renderer>> {
        self.inner.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

pub(crate) fn gate<'a>(
    inner: impl Into<Element<'a, Message>>,
    blocked: bool,
) -> Element<'a, Message> {
    Element::new(Gate {
        inner: inner.into(),
        blocked,
        target: None,
        pass_escape: false,
        right_press: None,
        cancel: None,
        commit: None,
        shell_shortcuts: false,
    })
}
pub(crate) fn with_shell_shortcuts(inner: Element<'_, Message>) -> Element<'_, Message> {
    Element::new(Gate {
        inner,
        blocked: false,
        target: None,
        pass_escape: false,
        right_press: None,
        cancel: None,
        commit: None,
        shell_shortcuts: true,
    })
}

pub(crate) fn on_right_press<'a>(
    inner: Element<'a, Message>,
    action: impl Fn(iced::Point) -> Message + 'a,
) -> Element<'a, Message> {
    Element::new(Gate {
        inner,
        blocked: false,
        target: None,
        pass_escape: false,
        right_press: Some(Box::new(action)),
        cancel: None,
        commit: None,
        shell_shortcuts: false,
    })
}

fn right_press_point(
    event: &Event,
    cursor: mouse::Cursor,
    bounds: Rectangle,
    viewport: &Rectangle,
) -> Option<iced::Point> {
    if matches!(
        event,
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))
    ) {
        cursor
            .position_over(bounds)
            .filter(|point| viewport.contains(*point))
    } else {
        None
    }
}

struct Gate<'a> {
    inner: Element<'a, Message>,
    blocked: bool,
    target: Option<widget::Id>,
    pass_escape: bool,
    right_press: Option<Box<dyn Fn(iced::Point) -> Message + 'a>>,
    cancel: Option<Message>,
    commit: Option<Message>,
    shell_shortcuts: bool,
}
/// `event` with ⌘ reported as Ctrl. The browser build's text fields read Ctrl
/// as the command key on every platform, so on a Mac ⌘A, ⌘C and ⌘V need it.
fn command_as_control(event: &Event) -> Option<Event> {
    use iced::keyboard::{Event as Keyboard, Modifiers};
    let swap = |modifiers: Modifiers| {
        modifiers
            .logo()
            .then(|| (modifiers - Modifiers::LOGO) | Modifiers::CTRL)
    };
    let Event::Keyboard(keyboard) = event else {
        return None;
    };
    let mut keyboard = keyboard.clone();
    let modifiers = match &mut keyboard {
        Keyboard::KeyPressed { modifiers, .. }
        | Keyboard::KeyReleased { modifiers, .. }
        | Keyboard::ModifiersChanged(modifiers) => modifiers,
    };
    *modifiers = swap(*modifiers)?;
    Some(Event::Keyboard(keyboard))
}

fn browser_mac_command(event: &Event) -> Option<Event> {
    if cfg!(target_arch = "wasm32") && crate::keys::history_platform_is_mac() {
        command_as_control(event)
    } else {
        None
    }
}

#[derive(Default)]
struct InputBlur {
    focused: bool,
}

impl InputBlur {
    fn observe(&mut self, focused: bool) -> bool {
        std::mem::replace(&mut self.focused, focused) && !focused
    }
}

impl Widget<Message, Theme, iced::Renderer> for Gate<'_> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<InputBlur>()
    }
    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(InputBlur::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.inner)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.inner));
    }
    fn size(&self) -> Size<Length> {
        self.inner.as_widget().size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.inner
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.inner
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if self.shell_shortcuts {
            if let Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key,
                physical_key,
                modifiers,
                repeat,
                ..
            }) = event
            {
                if crate::keys::sidebar_shortcut(key, *physical_key, *modifiers) {
                    if !repeat {
                        shell.publish(Message::Ui(super::state::Action::ToggleSidebar));
                    }
                    shell.capture_event();
                    return;
                }
            }
        }
        if (self.pass_escape || self.cancel.is_some())
            && matches!(
                event,
                Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                    ..
                })
            )
        {
            if !self.blocked {
                if let Some(message) = &self.cancel {
                    type Paragraph = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph;
                    let input = tree.children[0]
                        .state
                        .downcast_mut::<iced::widget::text_input::State<Paragraph>>();
                    if input.is_focused() {
                        input.unfocus();
                        tree.state.downcast_mut::<InputBlur>().observe(false);
                        shell.publish(message.clone());
                        shell.capture_event();
                    }
                }
            }
            return;
        }
        if self.blocked && !matches!(event, Event::Window(_)) {
            return;
        }
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        ) && cursor.is_over(layout.bounds())
        {
            if let Some(id) = &self.target {
                shell.publish(Message::FocusControl(id.clone()));
            }
        }
        if let Some(action) = &self.right_press {
            if let Some(point) = right_press_point(event, cursor, layout.bounds(), viewport) {
                shell.publish(action(point));
                shell.capture_event();
                return;
            }
        }
        let remapped = browser_mac_command(event);
        self.inner.as_widget_mut().update(
            &mut tree.children[0],
            remapped.as_ref().unwrap_or(event),
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if let Some(commit) = &self.commit {
            type Paragraph = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph;
            let focused = tree.children[0]
                .state
                .downcast_ref::<iced::widget::text_input::State<Paragraph>>()
                .is_focused();
            if tree.state.downcast_mut::<InputBlur>().observe(focused) && !self.blocked {
                shell.publish(commit.clone());
            }
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.inner.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            if self.blocked {
                mouse::Cursor::Unavailable
            } else {
                cursor
            },
            viewport,
        );
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if self.blocked {
            mouse::Interaction::None
        } else {
            self.inner.as_widget().mouse_interaction(
                &tree.children[0],
                layout,
                cursor,
                viewport,
                renderer,
            )
        }
    }
    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut Tree,
        layout: Layout<'a>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: iced::Vector,
    ) -> Option<overlay::Element<'a, Message, Theme, iced::Renderer>> {
        if self.blocked {
            None
        } else {
            self.inner.as_widget_mut().overlay(
                &mut tree.children[0],
                layout,
                renderer,
                viewport,
                translation,
            )
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn losing_focus_cancels_a_pending_space_and_only_keyboard_focus_has_a_ring() {
        use iced::advanced::widget::operation::focusable::Focusable;
        use iced::keyboard::key::Named;
        let key = iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(Named::Tab),
            modified_key: iced::keyboard::Key::Named(Named::Tab),
            physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::Tab),
            location: iced::keyboard::Location::Standard,
            modifiers: iced::keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        });
        let click =
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left));
        let mut state = super::FocusState::default();
        super::note_modality(&key);
        state.pointer = true;
        state.focus();
        assert!(!state.visible);
        state.activation(Named::Space, true);
        state.unfocus();
        assert!(!state.activation(Named::Space, false));
        state.focus();
        assert!(state.visible);
        state.unfocus();
        super::note_modality(&click);
        state.focus();
        assert!(!state.visible);
    }
    #[test]
    fn enter_activates_once_and_space_activates_on_release() {
        use iced::keyboard::key::Named;
        let mut state = super::FocusState::default();
        assert!(state.activation(Named::Enter, true));
        assert!(!state.activation(Named::Enter, true));
        assert!(!state.activation(Named::Enter, false));
        assert!(!state.activation(Named::Space, true));
        assert!(!state.activation(Named::Space, true));
        assert!(state.activation(Named::Space, false));
        assert!(!state.activation(Named::Space, false));
    }
}

pub(crate) const MODAL_SCOPE: &str = "pm-modal-focus";
pub(crate) fn focus(id: widget::Id, modal: bool) -> iced::Task<Message> {
    if modal {
        iced::advanced::widget::operate(widget::operation::scope(
            widget::Id::new(MODAL_SCOPE),
            widget::operation::focusable::focus(id),
        ))
    } else {
        iced::widget::operation::focus(id)
    }
}
pub(crate) const SHEET_SCOPE: &str = "pm-sheet-focus";
pub(crate) fn next_focus(backward: bool, modal: bool) -> iced::Task<Message> {
    if modal {
        next_focus_in(backward, MODAL_SCOPE)
    } else if backward {
        iced::widget::operation::focus_previous()
    } else {
        iced::widget::operation::focus_next()
    }
}

pub(crate) fn focus_target<'a>(
    inner: impl Into<Element<'a, Message>>,
    id: impl Into<widget::Id>,
) -> Element<'a, Message> {
    Element::new(Gate {
        inner: inner.into(),
        blocked: false,
        target: Some(id.into()),
        pass_escape: true,
        right_press: None,
        cancel: None,
        commit: None,
        shell_shortcuts: false,
    })
}

pub(crate) fn first_modal_focus() -> iced::Task<Message> {
    iced::advanced::widget::operate(widget::operation::scope(
        widget::Id::new(MODAL_SCOPE),
        widget::operation::focusable::unfocus(),
    ))
    .chain(next_focus(false, true))
}
pub(crate) fn release_focus() -> iced::Task<Message> {
    iced::advanced::widget::operate(widget::operation::focusable::unfocus())
}

pub(crate) fn next_focus_in(backward: bool, scope: &'static str) -> iced::Task<Message> {
    if backward {
        iced::advanced::widget::operate(widget::operation::scope(
            widget::Id::new(scope),
            widget::operation::focusable::focus_previous(),
        ))
    } else {
        iced::advanced::widget::operate(widget::operation::scope(
            widget::Id::new(scope),
            widget::operation::focusable::focus_next(),
        ))
    }
}

pub(crate) fn input<'a>(placeholder: &str, value: &str) -> Input<'a> {
    Input(iced::widget::text_input(placeholder, value))
}
pub(crate) struct Input<'a>(iced::widget::TextInput<'a, Message>);
impl<'a> Input<'a> {
    pub(crate) fn id(mut self, id: impl Into<widget::Id>) -> Self {
        self.0 = self.0.id(id);
        self
    }
    pub(crate) fn font(mut self, font: iced::Font) -> Self {
        self.0 = self.0.font(font);
        self
    }
    pub(crate) fn size(mut self, size: impl Into<iced::Pixels>) -> Self {
        self.0 = self.0.size(size);
        self
    }
    pub(crate) fn width(mut self, width: impl Into<Length>) -> Self {
        self.0 = self.0.width(width);
        self
    }
    pub(crate) fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.0 = self.0.padding(padding);
        self
    }
    pub(crate) fn line_height(mut self, height: iced::widget::text::LineHeight) -> Self {
        self.0 = self.0.line_height(height);
        self
    }
    pub(crate) fn align_center(mut self) -> Self {
        self.0 = self.0.align_x(iced::alignment::Horizontal::Center);
        self
    }
    pub(crate) fn secure(mut self, secure: bool) -> Self {
        self.0 = self.0.secure(secure);
        self
    }
    pub(crate) fn style(
        mut self,
        style: impl Fn(&Theme, iced::widget::text_input::Status) -> iced::widget::text_input::Style + 'a,
    ) -> Self {
        self.0 = self.0.style(style);
        self
    }
    pub(crate) fn on_input(mut self, on_input: impl Fn(String) -> Message + 'a) -> Self {
        self.0 = self.0.on_input(on_input);
        self
    }
    pub(crate) fn on_submit(mut self, message: Message) -> Self {
        self.0 = self.0.on_submit(message);
        self
    }
    pub(crate) fn commit_on_blur(
        self,
        commit: Message,
        cancel: Message,
        blocked: bool,
    ) -> Element<'a, Message> {
        Element::new(Gate {
            inner: self.0.into(),
            blocked,
            target: None,
            pass_escape: false,
            right_press: None,
            cancel: Some(cancel),
            commit: Some(commit),
            shell_shortcuts: false,
        })
    }
}
impl<'a> From<Input<'a>> for Element<'a, Message> {
    fn from(input: Input<'a>) -> Self {
        Element::new(Gate {
            inner: input.0.into(),
            blocked: false,
            target: None,
            pass_escape: true,
            right_press: None,
            cancel: None,
            commit: None,
            shell_shortcuts: false,
        })
    }
}
/// Chromium's native checkbox colors, which the dashboard leaves unstyled.
pub(crate) fn native_checkbox_style(
    theme: &iced::Theme,
    status: iced::widget::checkbox::Status,
) -> iced::widget::checkbox::Style {
    use iced::widget::checkbox::Status;
    let dark = super::design::Design::of(theme).dark;
    let rgb = iced::Color::from_rgb8;
    let (checked, hovered, disabled) = match status {
        Status::Active { is_checked } => (is_checked, false, false),
        Status::Hovered { is_checked } => (is_checked, true, false),
        Status::Disabled { is_checked } => (is_checked, false, true),
    };
    let (fill, border, mark) = match (dark, checked, hovered) {
        (false, true, false) => (
            rgb(0x00, 0x75, 0xff),
            rgb(0x00, 0x75, 0xff),
            rgb(0xff, 0xff, 0xff),
        ),
        (false, true, true) => (
            rgb(0x00, 0x5c, 0xc8),
            rgb(0x00, 0x5c, 0xc8),
            rgb(0xff, 0xff, 0xff),
        ),
        (false, false, false) => (
            rgb(0xff, 0xff, 0xff),
            rgb(0x76, 0x76, 0x76),
            rgb(0xff, 0xff, 0xff),
        ),
        (false, false, true) => (
            rgb(0xff, 0xff, 0xff),
            rgb(0x4f, 0x4f, 0x4f),
            rgb(0xff, 0xff, 0xff),
        ),
        (true, true, false) => (
            rgb(0x99, 0xc8, 0xff),
            rgb(0x99, 0xc8, 0xff),
            rgb(0x3b, 0x3b, 0x3b),
        ),
        (true, true, true) => (
            rgb(0xd1, 0xe6, 0xff),
            rgb(0xd1, 0xe6, 0xff),
            rgb(0x3b, 0x3b, 0x3b),
        ),
        (true, false, false) => (
            rgb(0x3b, 0x3b, 0x3b),
            rgb(0x85, 0x85, 0x85),
            rgb(0x3b, 0x3b, 0x3b),
        ),
        (true, false, true) => (
            rgb(0x3b, 0x3b, 0x3b),
            rgb(0xac, 0xac, 0xac),
            rgb(0x3b, 0x3b, 0x3b),
        ),
    };
    let alpha = if disabled { 0.5 } else { 1.0 };
    iced::widget::checkbox::Style {
        background: fill.scale_alpha(alpha).into(),
        icon_color: mark.scale_alpha(alpha),
        border: iced::Border {
            color: border.scale_alpha(alpha),
            width: 1.0,
            radius: NATIVE_CHECKBOX_RADIUS.into(),
        },
        text_color: None,
    }
}
const NATIVE_CHECKBOX_RADIUS: f32 = 2.0;

pub(crate) fn checkbox<'a>(checked: bool) -> Checkbox<'a> {
    Checkbox {
        inner: iced::widget::checkbox(checked).style(native_checkbox_style),
        checked,
        press: None,
    }
}
pub(crate) struct Checkbox<'a> {
    inner: iced::widget::Checkbox<'a, Message>,
    checked: bool,
    press: Option<Message>,
}
impl<'a> Checkbox<'a> {
    pub(crate) fn size(mut self, size: f32) -> Self {
        self.inner = self.inner.size(size);
        self
    }

    pub(crate) fn text_size(mut self, size: impl Into<iced::Pixels>) -> Self {
        self.inner = self.inner.text_size(size);
        self
    }
    pub(crate) fn label(mut self, label: impl iced::advanced::text::IntoFragment<'a>) -> Self {
        self.inner = self.inner.label(label);
        self
    }
    pub(crate) fn on_toggle_maybe(self, on_toggle: Option<impl Fn(bool) -> Message + 'a>) -> Self {
        match on_toggle {
            Some(on_toggle) => self.on_toggle(on_toggle),
            None => self,
        }
    }
    pub(crate) fn on_toggle(mut self, on_toggle: impl Fn(bool) -> Message + 'a) -> Self {
        self.press = Some(on_toggle(!self.checked));
        self.inner = self.inner.on_toggle(on_toggle);
        self
    }
}
impl<'a> From<Checkbox<'a>> for Element<'a, Message> {
    fn from(checkbox: Checkbox<'a>) -> Self {
        Element::new(Focus {
            inner: checkbox.inner.into(),
            id: None,
            press: checkbox.press,
            space_only: true,
        })
    }
}

#[cfg(test)]
mod context_tests {
    use super::*;

    #[test]
    fn command_reaches_a_field_as_control_and_other_keys_pass_unchanged() {
        use iced::keyboard::{key, Event as Keyboard, Key, Location, Modifiers};
        let press = |modifiers| {
            Event::Keyboard(Keyboard::KeyPressed {
                key: Key::Character("a".into()),
                modified_key: Key::Character("a".into()),
                physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                location: Location::Standard,
                modifiers,
                text: None,
                repeat: false,
            })
        };
        let Some(Event::Keyboard(Keyboard::KeyPressed { modifiers, .. })) =
            command_as_control(&press(Modifiers::LOGO | Modifiers::SHIFT))
        else {
            panic!("a command chord is remapped");
        };
        assert_eq!(modifiers, Modifiers::CTRL | Modifiers::SHIFT);
        assert!(command_as_control(&press(Modifiers::SHIFT)).is_none());
        assert!(
            command_as_control(&Event::Keyboard(Keyboard::ModifiersChanged(
                Modifiers::LOGO
            )))
            .is_some()
        );
    }

    #[test]
    fn input_blur_reports_each_focus_loss_once() {
        let mut blur = InputBlur::default();
        assert!(!blur.observe(false));
        assert!(!blur.observe(true));
        assert!(!blur.observe(true));
        assert!(blur.observe(false));
        assert!(!blur.observe(false));
    }

    #[test]
    fn right_click_uses_the_window_position_only_inside_the_visible_heading() {
        let bounds = Rectangle::new(iced::Point::new(200.0, 40.0), Size::new(300.0, 24.0));
        let viewport = Rectangle::new(iced::Point::ORIGIN, Size::new(400.0, 400.0));
        let right = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right));
        let left = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        let inside = iced::Point::new(340.0, 50.0);
        assert_eq!(
            right_press_point(&right, mouse::Cursor::Available(inside), bounds, &viewport),
            Some(inside)
        );
        assert_eq!(
            right_press_point(&left, mouse::Cursor::Available(inside), bounds, &viewport),
            None
        );
        let clipped = iced::Point::new(450.0, 50.0);
        assert_eq!(
            right_press_point(&right, mouse::Cursor::Available(clipped), bounds, &viewport),
            None
        );
    }
}
