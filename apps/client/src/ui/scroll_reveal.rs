use crate::Message;

const REVEAL_MARGIN: f32 = 12.0;
/// The offset that brings `target` into view below `inset`, the height of
/// anything pinned over the top of the scrollable.
fn reveal_offset(
    viewport: iced::Rectangle,
    translation: f32,
    target: iced::Rectangle,
    inset: f32,
) -> Option<f32> {
    let start = target.y - viewport.y;
    let end = start + target.height;
    if target.height + REVEAL_MARGIN * 2.0 > viewport.height - inset
        || start - REVEAL_MARGIN < translation + inset
    {
        Some((start - REVEAL_MARGIN - inset).max(0.0))
    } else if end + REVEAL_MARGIN > translation + viewport.height {
        Some((end + REVEAL_MARGIN - viewport.height).max(0.0))
    } else {
        None
    }
}
/// The offset that centers `target` in the part of the viewport below
/// `inset` when it is not already comfortably inside it. A target taller than
/// that part is aligned to its top instead.
fn center_offset(
    viewport: iced::Rectangle,
    translation: f32,
    target: iced::Rectangle,
    inset: f32,
) -> Option<f32> {
    let start = target.y - viewport.y;
    let end = start + target.height;
    let visible = viewport.height - inset;
    if start - REVEAL_MARGIN >= translation + inset
        && end + REVEAL_MARGIN <= translation + viewport.height
    {
        return None;
    }
    if target.height + REVEAL_MARGIN * 2.0 > visible {
        return Some((start - REVEAL_MARGIN - inset).max(0.0));
    }
    Some((start + target.height / 2.0 - inset - visible / 2.0).max(0.0))
}
struct Reveal {
    scroll_id: iced::advanced::widget::Id,
    target_id: iced::advanced::widget::Id,
    scroll: Option<(iced::Rectangle, f32)>,
    target: Option<iced::Rectangle>,
    top: bool,
    center: bool,
    inset: f32,
}
impl iced::advanced::widget::Operation<Message> for Reveal {
    fn traverse(
        &mut self,
        operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<Message>),
    ) {
        operate(self);
    }
    fn container(&mut self, id: Option<&iced::advanced::widget::Id>, bounds: iced::Rectangle) {
        if id == Some(&self.target_id) {
            self.target = Some(bounds);
        }
    }
    fn scrollable(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        bounds: iced::Rectangle,
        _content: iced::Rectangle,
        translation: iced::Vector,
        _state: &mut dyn iced::advanced::widget::operation::scrollable::Scrollable,
    ) {
        if id == Some(&self.scroll_id) {
            self.scroll = Some((bounds, translation.y));
        }
    }
    fn finish(&self) -> iced::advanced::widget::operation::Outcome<Message> {
        use iced::advanced::widget::operation::{scrollable, Outcome};
        match (self.scroll, self.target) {
            (Some((bounds, translation)), Some(target)) => {
                let offset = if self.top {
                    Some((target.y - bounds.y).max(0.0))
                } else if self.center {
                    center_offset(bounds, translation, target, self.inset)
                } else {
                    reveal_offset(bounds, translation, target, self.inset)
                };
                offset
                    .map(|y| {
                        Outcome::Chain(Box::new(scrollable::scroll_to(
                            self.scroll_id.clone(),
                            scrollable::AbsoluteOffset {
                                x: None,
                                y: Some(y),
                            },
                        )))
                    })
                    .unwrap_or(Outcome::None)
            }
            _ => Outcome::None,
        }
    }
}
pub fn reveal(
    scroll_id: impl Into<iced::advanced::widget::Id>,
    target_id: impl Into<iced::advanced::widget::Id>,
) -> iced::Task<Message> {
    iced::advanced::widget::operate(Reveal {
        scroll_id: scroll_id.into(),
        target_id: target_id.into(),
        scroll: None,
        target: None,
        top: false,
        center: false,
        inset: 0.0,
    })
}

/// [`reveal`] for a scrollable with `inset` pixels pinned over its top.
pub fn reveal_below(
    scroll_id: impl Into<iced::advanced::widget::Id>,
    target_id: impl Into<iced::advanced::widget::Id>,
    inset: f32,
) -> iced::Task<Message> {
    iced::advanced::widget::operate(Reveal {
        scroll_id: scroll_id.into(),
        target_id: target_id.into(),
        scroll: None,
        target: None,
        top: false,
        center: false,
        inset,
    })
}

/// [`reveal_below`] that centers the target when it has to scroll.
pub fn center_below(
    scroll_id: impl Into<iced::advanced::widget::Id>,
    target_id: impl Into<iced::advanced::widget::Id>,
    inset: f32,
) -> iced::Task<Message> {
    iced::advanced::widget::operate(Reveal {
        scroll_id: scroll_id.into(),
        target_id: target_id.into(),
        scroll: None,
        target: None,
        top: false,
        center: true,
        inset,
    })
}

pub fn snap(
    scroll_id: impl Into<iced::advanced::widget::Id>,
    target_id: impl Into<iced::advanced::widget::Id>,
) -> iced::Task<Message> {
    iced::advanced::widget::operate(Reveal {
        scroll_id: scroll_id.into(),
        target_id: target_id.into(),
        scroll: None,
        target: None,
        top: true,
        center: false,
        inset: 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_hidden_target_is_centered_and_a_visible_one_stays_put() {
        let viewport = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 600.0));
        let row = |y| iced::Rectangle::new(iced::Point::new(0.0, y), iced::Size::new(800.0, 20.0));
        assert_eq!(center_offset(viewport, 0.0, row(300.0), 100.0), None);
        assert_eq!(
            center_offset(viewport, 0.0, row(1000.0), 100.0),
            Some(660.0)
        );
        assert_eq!(center_offset(viewport, 500.0, row(40.0), 100.0), Some(0.0));
        let tall =
            iced::Rectangle::new(iced::Point::new(0.0, 900.0), iced::Size::new(800.0, 700.0));
        assert_eq!(center_offset(viewport, 0.0, tall, 100.0), Some(788.0));
    }

    #[test]
    fn a_pinned_header_pushes_the_revealed_target_below_it() {
        let viewport = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 600.0));
        let target =
            iced::Rectangle::new(iced::Point::new(0.0, 1_000.0), iced::Size::new(800.0, 80.0));
        let inset = 40.0;
        let below_header = 1_000.0 - REVEAL_MARGIN - inset;
        assert_eq!(
            reveal_offset(viewport, 2_000.0, target, inset),
            Some(below_header),
            "a target above comes back below the header"
        );
        assert_eq!(
            reveal_offset(viewport, 980.0, target, inset),
            Some(below_header),
            "a target under the header moves out from under it"
        );
        assert_eq!(
            reveal_offset(viewport, below_header, target, inset),
            None,
            "once below the header it stays put"
        );
    }

    #[test]
    fn moving_to_an_earlier_result_scrolls_back_from_the_current_offset() {
        let viewport = iced::Rectangle {
            x: 0.0,
            y: 80.0,
            width: 280.0,
            height: 220.0,
        };
        let target = iced::Rectangle {
            x: 0.0,
            y: 380.0,
            width: 280.0,
            height: 60.0,
        };
        assert_eq!(reveal_offset(viewport, 600.0, target, 0.0), Some(288.0));
    }

    #[test]
    fn reveal_leaves_visible_rows_alone_and_handles_targets_taller_than_the_viewport() {
        let viewport = iced::Rectangle {
            x: 20.0,
            y: 100.0,
            width: 600.0,
            height: 400.0,
        };
        let visible = iced::Rectangle {
            x: 40.0,
            y: 150.0,
            width: 500.0,
            height: 200.0,
        };
        assert_eq!(reveal_offset(viewport, 0.0, visible, 0.0), None);
        let below = iced::Rectangle {
            y: 450.0,
            ..visible
        };
        let offset = reveal_offset(viewport, 0.0, below, 0.0).unwrap();
        assert!(below.y - offset >= viewport.y);
        assert!(below.y + below.height - offset <= viewport.y + viewport.height - REVEAL_MARGIN);
        assert_eq!(reveal_offset(viewport, offset, below, 0.0), None);
        let tall = iced::Rectangle {
            height: 600.0,
            ..below
        };
        let offset = reveal_offset(viewport, 0.0, tall, 0.0).unwrap();
        assert_eq!(tall.y - offset, viewport.y + REVEAL_MARGIN);
    }
}
