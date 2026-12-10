use crate::Message;
use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        text::{self, Renderer as _},
        widget::{self, tree, Operation, Tree},
        Clipboard, Layout, Renderer as _, Shell, Widget,
    },
    keyboard::{self, key::Named},
    widget::{overlay::menu, pick_list as native},
    Border, Element, Event, Font, Length, Padding, Pixels, Point, Rectangle, Size, Theme,
};
use std::{rc::Rc, time::Duration};
const MENU_HEIGHT: f32 = 300.0;
const TYPEAHEAD_TIMEOUT: Duration = Duration::from_millis(700);

pub(crate) fn pick_list<'a, T: Clone + ToString + PartialEq + 'a>(
    options: Vec<T>,
    selected: Option<T>,
    on_select: impl Fn(T) -> Message + 'a,
) -> PickList<'a, T> {
    let on_select: Rc<dyn Fn(T) -> Message + 'a> = Rc::new(on_select);
    let callback = on_select.clone();
    PickList {
        inner: native::PickList::new(options.clone(), selected.clone(), move |value| {
            callback(value)
        }),
        options,
        selected,
        on_select,
        padding: iced::widget::button::DEFAULT_PADDING,
        font: None,
        text_size: None,
        line_height: text::LineHeight::default(),
        menu_style: Box::new(super::design::menu),
    }
}
pub(crate) struct PickList<'a, T: Clone + ToString + PartialEq> {
    inner: native::PickList<'a, T, Vec<T>, T, Message>,
    options: Vec<T>,
    selected: Option<T>,
    on_select: Rc<dyn Fn(T) -> Message + 'a>,
    padding: Padding,
    font: Option<Font>,
    text_size: Option<Pixels>,
    line_height: text::LineHeight,
    menu_style: Box<dyn Fn(&Theme) -> menu::Style + 'a>,
}
impl<'a, T: Clone + ToString + PartialEq + 'a> PickList<'a, T> {
    pub(crate) fn width(mut self, width: impl Into<Length>) -> Self {
        self.inner = self.inner.width(width);
        self
    }
    pub(crate) fn padding(mut self, padding: impl Into<Padding>) -> Self {
        let padding = padding.into();
        self.padding = padding;
        self.inner = self.inner.padding(padding);
        self
    }
    pub(crate) fn text_line_height(mut self, height: text::LineHeight) -> Self {
        self.line_height = height;
        self.inner = self.inner.text_line_height(height);
        self
    }
    pub(crate) fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.inner = self.inner.placeholder(placeholder);
        self
    }
    pub(crate) fn handle(mut self, handle: native::Handle<Font>) -> Self {
        self.inner = self.inner.handle(handle);
        self
    }
    pub(crate) fn font(mut self, font: Font) -> Self {
        self.font = Some(font);
        self.inner = self.inner.font(font);
        self
    }
    pub(crate) fn text_size(mut self, size: impl Into<Pixels>) -> Self {
        let size = size.into();
        self.text_size = Some(size);
        self.inner = self.inner.text_size(size);
        self
    }
    pub(crate) fn style(
        mut self,
        style: impl Fn(&Theme, native::Status) -> native::Style + 'a,
    ) -> Self {
        self.inner = self.inner.style(style);
        self
    }
    pub(crate) fn menu_style(mut self, style: impl Fn(&Theme) -> menu::Style + 'a) -> Self {
        self.menu_style = Box::new(style);
        self
    }
}
impl<'a, T: Clone + ToString + PartialEq + 'a> From<PickList<'a, T>> for Element<'a, Message> {
    fn from(select: PickList<'a, T>) -> Self {
        Element::new(Select {
            inner: select.inner.into(),
            options: select.options,
            selected: select.selected,
            on_select: select.on_select,
            padding: select.padding,
            font: select.font,
            text_size: select.text_size,
            line_height: select.line_height,
            menu_style: select.menu_style,
        })
    }
}
struct Select<'a, T> {
    inner: Element<'a, Message>,
    options: Vec<T>,
    selected: Option<T>,
    on_select: Rc<dyn Fn(T) -> Message + 'a>,
    padding: Padding,
    font: Option<Font>,
    text_size: Option<Pixels>,
    line_height: text::LineHeight,
    menu_style: Box<dyn Fn(&Theme) -> menu::Style + 'a>,
}
#[derive(Default)]
struct Navigation {
    active: Option<usize>,
    prefix: String,
    typed_at: Option<iced::time::Instant>,
    scroll: f32,
    reveal: bool,
}
impl Navigation {
    fn step(&mut self, delta: isize, count: usize) {
        if count == 0 {
            self.active = None;
            return;
        }
        self.active = Some(match self.active {
            Some(i) => (i as isize + delta).clamp(0, count as isize - 1) as usize,
            None => {
                if delta < 0 {
                    count - 1
                } else {
                    0
                }
            }
        });
        self.reveal = true;
    }
    fn search<T: ToString>(
        &mut self,
        options: &[T],
        value: &str,
        now: iced::time::Instant,
    ) -> bool {
        if self
            .typed_at
            .is_none_or(|at| now.duration_since(at) > TYPEAHEAD_TIMEOUT)
        {
            self.prefix.clear();
        }
        self.typed_at = Some(now);
        let value = value.to_lowercase();
        let cycle = self.prefix == value;
        if !cycle {
            self.prefix.push_str(&value);
        }
        let start = if self.prefix.chars().count() == 1 || cycle {
            self.active.map(|i| i + 1).unwrap_or(0)
        } else {
            self.active.unwrap_or(0)
        };
        for offset in 0..options.len() {
            let index = (start + offset) % options.len();
            if options[index]
                .to_string()
                .to_lowercase()
                .starts_with(&self.prefix)
            {
                self.active = Some(index);
                self.reveal = true;
                return true;
            }
        }
        false
    }
    fn ensure_visible(&mut self, row: f32, height: f32, count: usize) {
        if self.reveal {
            if let Some(index) = self.active {
                let top = index as f32 * row;
                if top < self.scroll {
                    self.scroll = top;
                } else if top + row > self.scroll + height {
                    self.scroll = top + row - height;
                }
            }
            self.reveal = false;
        }
        self.scroll = self
            .scroll
            .clamp(0.0, (count as f32 * row - height).max(0.0));
    }
}
struct State {
    id: widget::Id,
    focused: bool,
    visible: bool,
    pointer: bool,
    open: bool,
    nav: Navigation,
    touch: Option<(Point, bool)>,
    scroll_drag: Option<(f32, f32)>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            id: widget::Id::unique(),
            focused: false,
            visible: false,
            pointer: false,
            open: false,
            nav: Navigation::default(),
            touch: None,
            scroll_drag: None,
        }
    }
}
impl widget::operation::focusable::Focusable for State {
    fn is_focused(&self) -> bool {
        self.focused
    }
    fn focus(&mut self) {
        self.focused = true;
        self.visible = !self.pointer;
        self.pointer = false;
    }
    fn unfocus(&mut self) {
        self.focused = false;
        self.visible = false;
        self.open = false;
        self.pointer = false;
        self.scroll_drag = None;
        self.touch = None;
        self.nav.prefix.clear();
        self.nav.typed_at = None;
    }
}
impl<T: Clone + ToString + PartialEq> Widget<Message, Theme, iced::Renderer> for Select<'_, T> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.inner)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.inner));
        let state = tree.state.downcast_mut::<State>();
        if !state.open {
            state.nav.active = self
                .selected
                .as_ref()
                .and_then(|value| self.options.iter().position(|option| option == value));
        }
        if state.nav.active.is_some_and(|i| i >= self.options.len()) {
            state.open = false;
            state.nav.active = None;
        }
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
        _: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        if self.options.is_empty() {
            return;
        }
        let id = state.id.clone();
        operation.focusable(Some(&id), layout.bounds(), state);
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
        let state = tree.state.downcast_mut::<State>();
        let pressed = match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => cursor.position(),
            Event::Touch(iced::touch::Event::FingerPressed { position, .. }) => Some(*position),
            _ => None,
        };
        if let Some(point) = pressed {
            if layout.bounds().contains(point) && !self.options.is_empty() {
                state.pointer = true;
                state.focus();
                state.open = !state.open;
                state.nav.active = self
                    .selected
                    .as_ref()
                    .and_then(|v| self.options.iter().position(|o| o == v));
                state.nav.reveal = true;
                shell.publish(Message::FocusControl(state.id.clone()));
                shell.capture_event();
                shell.request_redraw();
                return;
            } else {
                state.unfocus();
            }
        }
        if state.focused {
            if let Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat,
                ..
            }) = event
            {
                if *repeat && matches!(key, keyboard::Key::Named(Named::Enter | Named::Space)) {
                    shell.capture_event();
                    return;
                }
                if modifiers.command() || modifiers.control() || modifiers.alt() {
                    return;
                }
                match key {
                    keyboard::Key::Named(
                        Named::Enter
                        | Named::Space
                        | Named::ArrowDown
                        | Named::ArrowUp
                        | Named::Home
                        | Named::End,
                    ) => {
                        state.open = true;
                        state.nav.prefix.clear();
                        state.nav.active = self
                            .selected
                            .as_ref()
                            .and_then(|v| self.options.iter().position(|o| o == v));
                        if *key == keyboard::Key::Named(Named::Home) {
                            state.nav.active = (!self.options.is_empty()).then_some(0);
                        }
                        if *key == keyboard::Key::Named(Named::End) {
                            state.nav.active = self.options.len().checked_sub(1);
                        }
                        state.nav.reveal = true;
                        shell.capture_event();
                        shell.request_redraw();
                        return;
                    }
                    keyboard::Key::Character(value) => {
                        if state
                            .nav
                            .search(&self.options, value, iced::time::Instant::now())
                        {
                            if let Some(i) = state.nav.active {
                                shell.publish((self.on_select)(self.options[i].clone()));
                            }
                        }
                        shell.capture_event();
                        shell.request_redraw();
                        return;
                    }
                    _ => {}
                }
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
        let state = tree.state.downcast_ref::<State>();
        if state.open || state.focused && state.visible {
            let d = super::design::Design::of(theme);
            renderer.fill_quad(
                renderer::Quad {
                    bounds: layout.bounds(),
                    border: Border {
                        color: d.color("blue"),
                        width: 2.0,
                        radius: d.px("radius-input").into(),
                    },
                    ..Default::default()
                },
                iced::Color::TRANSPARENT,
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
        let state = tree.state.downcast_mut::<State>();
        if !state.open || self.options.is_empty() {
            return None;
        }
        Some(overlay::Element::new(Box::new(Menu {
            state,
            options: &self.options,
            on_select: &*self.on_select,
            target: layout.bounds() + translation,
            viewport: *viewport,
            padding: self.padding,
            font: self.font.unwrap_or_else(|| renderer.default_font()),
            text_size: self.text_size.unwrap_or_else(|| renderer.default_size()),
            line_height: self.line_height,
            style: &*self.menu_style,
        })))
    }
}
struct Menu<'a, T> {
    state: &'a mut State,
    options: &'a [T],
    on_select: &'a dyn Fn(T) -> Message,
    target: Rectangle,
    viewport: Rectangle,
    padding: Padding,
    font: Font,
    text_size: Pixels,
    line_height: text::LineHeight,
    style: &'a dyn Fn(&Theme) -> menu::Style,
}
impl<T: Clone + ToString> Menu<'_, T> {
    fn row_height(&self) -> f32 {
        f32::from(self.line_height.to_absolute(self.text_size))
            + self.padding.top
            + self.padding.bottom
    }
    fn index(&self, bounds: Rectangle, point: Point) -> Option<usize> {
        if !bounds.contains(point) {
            return None;
        }
        let i = ((point.y - bounds.y + self.state.nav.scroll) / self.row_height()) as usize;
        (i < self.options.len()).then_some(i)
    }
    fn scrollbar(&self, bounds: Rectangle) -> Option<Rectangle> {
        let content = self.options.len() as f32 * self.row_height();
        if content <= bounds.height {
            return None;
        }
        let height = (bounds.height * bounds.height / content)
            .max(18.0)
            .min(bounds.height);
        Some(Rectangle {
            x: bounds.x + bounds.width - 7.0,
            y: bounds.y
                + self.state.nav.scroll / (content - bounds.height) * (bounds.height - height),
            width: 6.0,
            height,
        })
    }
    fn select(&mut self, index: usize, shell: &mut Shell<'_, Message>) {
        if let Some(value) = self.options.get(index) {
            shell.publish((self.on_select)(value.clone()));
        }
        self.state.open = false;
        shell.capture_event();
        shell.request_redraw();
    }
}
impl<T: Clone + ToString> overlay::Overlay<Message, Theme, iced::Renderer> for Menu<'_, T> {
    fn layout(&mut self, _: &iced::Renderer, bounds: Size) -> layout::Node {
        let below =
            (self.viewport.y + self.viewport.height - self.target.y - self.target.height).max(0.0);
        let above = (self.target.y - self.viewport.y).max(0.0);
        let height = (self.options.len() as f32 * self.row_height())
            .min(MENU_HEIGHT)
            .min(below.max(above));
        let width = self.target.width.min(bounds.width);
        self.state
            .nav
            .ensure_visible(self.row_height(), height, self.options.len());
        let y = if below >= height {
            self.target.y + self.target.height
        } else {
            self.target.y - height
        };
        layout::Node::new(Size::new(width, height)).move_to(Point::new(
            self.target.x.clamp(0.0, (bounds.width - width).max(0.0)),
            y,
        ))
    }
    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &iced::Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        let bounds = layout.bounds();
        match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat,
                ..
            }) => {
                if *repeat && matches!(key, keyboard::Key::Named(Named::Enter | Named::Space)) {
                    shell.capture_event();
                    return;
                }
                if modifiers.command() || modifiers.control() || modifiers.alt() {
                    return;
                }
                let page = (bounds.height / self.row_height()).floor().max(1.0) as isize;
                match key {
                    keyboard::Key::Named(Named::ArrowDown) => {
                        self.state.nav.step(1, self.options.len())
                    }
                    keyboard::Key::Named(Named::ArrowUp) => {
                        self.state.nav.step(-1, self.options.len())
                    }
                    keyboard::Key::Named(Named::PageDown) => {
                        self.state.nav.step(page, self.options.len())
                    }
                    keyboard::Key::Named(Named::PageUp) => {
                        self.state.nav.step(-page, self.options.len())
                    }
                    keyboard::Key::Named(Named::Home) => {
                        self.state.nav.active = Some(0);
                        self.state.nav.reveal = true;
                    }
                    keyboard::Key::Named(Named::End) => {
                        self.state.nav.active = self.options.len().checked_sub(1);
                        self.state.nav.reveal = true;
                    }
                    keyboard::Key::Named(Named::Enter | Named::Space) => {
                        if let Some(i) = self.state.nav.active {
                            self.select(i, shell);
                        }
                        return;
                    }
                    keyboard::Key::Named(Named::Escape) => {
                        self.state.open = false;
                    }
                    keyboard::Key::Named(Named::Tab) => {
                        self.state.open = false;
                        shell.request_redraw();
                        return;
                    }
                    keyboard::Key::Character(value) => {
                        self.state
                            .nav
                            .search(self.options, value, iced::time::Instant::now());
                    }
                    _ => return,
                }
                self.state
                    .nav
                    .ensure_visible(self.row_height(), bounds.height, self.options.len());
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some((start, offset)) = self.state.scroll_drag {
                    if let Some(thumb) = self.scrollbar(bounds) {
                        let extent = self.options.len() as f32 * self.row_height() - bounds.height;
                        self.state.nav.scroll = (offset
                            + (position.y - start) * extent
                                / (bounds.height - thumb.height).max(1.0))
                        .clamp(0.0, extent);
                        shell.capture_event();
                        shell.request_redraw();
                    }
                    return;
                }
                if self
                    .scrollbar(bounds)
                    .is_some_and(|thumb| position.x >= thumb.x - 2.0)
                {
                    return;
                }
                if let Some(i) = self.index(bounds, *position) {
                    if self.state.nav.active != Some(i) {
                        self.state.nav.active = Some(i);
                        shell.request_redraw();
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if self.state.scroll_drag.take().is_some() =>
            {
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let (Some(point), Some(thumb)) = (cursor.position(), self.scrollbar(bounds)) {
                    if bounds.contains(point) && point.x >= thumb.x - 2.0 {
                        if !thumb.contains(point) {
                            let extent =
                                self.options.len() as f32 * self.row_height() - bounds.height;
                            self.state.nav.scroll = ((point.y - bounds.y - thumb.height / 2.0)
                                * extent
                                / (bounds.height - thumb.height).max(1.0))
                            .clamp(0.0, extent);
                        }
                        self.state.scroll_drag = Some((point.y, self.state.nav.scroll));
                        shell.capture_event();
                        shell.request_redraw();
                        return;
                    }
                }
                if let Some(i) = cursor.position().and_then(|p| self.index(bounds, p)) {
                    self.select(i, shell);
                } else {
                    self.state.open = false;
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if cursor.is_over(bounds) => {
                let y = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y * self.row_height(),
                    mouse::ScrollDelta::Pixels { y, .. } => *y,
                };
                self.state.nav.scroll = (self.state.nav.scroll - y).clamp(
                    0.0,
                    (self.options.len() as f32 * self.row_height() - bounds.height).max(0.0),
                );
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Touch(iced::touch::Event::FingerPressed { position, .. }) => {
                self.state.touch = Some((*position, false));
                if !bounds.contains(*position) {
                    self.state.open = false;
                }
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Touch(iced::touch::Event::FingerMoved { position, .. }) => {
                if let Some((previous, _)) = self.state.touch {
                    let delta = position.y - previous.y;
                    self.state.nav.scroll = (self.state.nav.scroll - delta).clamp(
                        0.0,
                        (self.options.len() as f32 * self.row_height() - bounds.height).max(0.0),
                    );
                    self.state.touch = Some((*position, true));
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            Event::Touch(iced::touch::Event::FingerLifted { position, .. }) => {
                if let Some(index) = self
                    .state
                    .touch
                    .take()
                    .filter(|(_, moved)| !moved)
                    .and_then(|_| self.index(bounds, *position))
                {
                    self.select(index, shell);
                }
            }
            _ => {}
        }
    }
    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
    ) {
        let bounds = layout.bounds();
        let style = (self.style)(theme);
        let row = self.row_height();
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: style.border,
                shadow: style.shadow,
                ..Default::default()
            },
            style.background,
        );
        renderer.with_layer(bounds, |renderer| {
            let first = (self.state.nav.scroll / row).floor() as usize;
            let last = ((self.state.nav.scroll + bounds.height) / row).ceil() as usize;
            for index in first..last.min(self.options.len()) {
                let b = Rectangle {
                    x: bounds.x,
                    y: bounds.y + index as f32 * row - self.state.nav.scroll,
                    width: bounds.width,
                    height: row,
                };
                let active = self.state.nav.active == Some(index);
                if active {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle {
                                x: b.x + style.border.width,
                                width: (b.width - 2.0 * style.border.width).max(0.0),
                                ..b
                            },
                            border: Border {
                                radius: style.border.radius,
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                        style.selected_background,
                    );
                }
                renderer.fill_text(
                    text::Text {
                        content: self.options[index].to_string(),
                        bounds: Size::new(
                            (bounds.width - self.padding.left - self.padding.right).max(0.0),
                            row,
                        ),
                        size: self.text_size,
                        line_height: self.line_height,
                        font: self.font,
                        align_x: text::Alignment::Default,
                        align_y: iced::alignment::Vertical::Center,
                        shaping: text::Shaping::Advanced,
                        wrapping: text::Wrapping::None,
                    },
                    Point::new(b.x + self.padding.left, b.center_y()),
                    if active {
                        style.selected_text_color
                    } else {
                        style.text_color
                    },
                    bounds,
                );
            }
        });
        if let Some(thumb) = self.scrollbar(bounds) {
            let d = super::design::Design::of(theme);
            renderer.fill_quad(
                renderer::Quad {
                    bounds: thumb,
                    border: Border {
                        radius: 3.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                d.color(if self.state.scroll_drag.is_some() {
                    "muted"
                } else {
                    "line-strong"
                }),
            );
        }
    }
    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &iced::Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyboard_navigation_stays_in_range_and_reveals_offscreen_choices() {
        let mut nav = Navigation::default();
        nav.step(1, 0);
        assert_eq!(nav.active, None);
        nav.step(1, 40);
        assert_eq!(nav.active, Some(0));
        nav.step(100, 40);
        assert_eq!(nav.active, Some(39));
        nav.ensure_visible(30.0, 300.0, 40);
        assert_eq!(nav.scroll, 900.0);
        nav.step(-100, 40);
        nav.ensure_visible(30.0, 300.0, 40);
        assert_eq!(nav.active, Some(0));
        assert_eq!(nav.scroll, 0.0);
    }
    #[test]
    fn typeahead_matches_labels_and_cycles_repeated_initials() {
        let options = ["Alpha", "Alpine", "Beta", "Beryl"];
        let mut nav = Navigation::default();
        let now = iced::time::Instant::now();
        assert!(nav.search(&options, "a", now));
        assert_eq!(nav.active, Some(0));
        assert!(nav.search(&options, "a", now));
        assert_eq!(nav.active, Some(1));
        assert!(nav.search(
            &options,
            "b",
            now + TYPEAHEAD_TIMEOUT + Duration::from_millis(1)
        ));
        assert_eq!(nav.active, Some(2));
        assert!(nav.search(
            &options,
            "e",
            now + TYPEAHEAD_TIMEOUT + Duration::from_millis(2)
        ));
        assert_eq!(nav.active, Some(2));
        assert!(nav.search(
            &options,
            "r",
            now + TYPEAHEAD_TIMEOUT + Duration::from_millis(3)
        ));
        assert_eq!(nav.active, Some(3));
    }
}
