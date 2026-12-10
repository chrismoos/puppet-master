use super::{
    controls::button,
    design::{self, Design, TOPBAR_HEIGHT},
    shell::{txt, BODY_LINE_HEIGHT},
    state::Action,
};
use crate::{App, Message};
use iced::{
    font::Weight,
    widget::{
        button as native_button, column, container, mouse_area, opaque, rich_text, row, space, svg,
        text::{LineHeight, Span, Wrapping},
    },
    Border, Color, Element, Fill, Font, Shadow, Vector,
};
use pm_protocol::domain::{
    AgentNotificationLink, AgentNotificationLinkKind, SecurityNoticeKind, SessionAlert,
    SessionAlertKind, SessionState,
};

pub const MAX_VISIBLE: usize = 3;
/// Longest card body in chars, ellipsis included, as the dashboard cuts it.
const BODY_MAX_CHARS: usize = 180;
const ELLIPSIS: char = '…';

const ATTENTION_MS: i64 = 9_000;
const FAILED_MS: i64 = 7_000;
const FINISHED_MS: i64 = 5_000;
const MINUTE_MS: i64 = 60_000;
const HOUR_MINUTES: i64 = 60;

pub struct Approval {
    pub id: String,
    pub title: String,
    pub body: String,
}

pub enum Subject {
    Session(SessionAlert),
    Approval(Approval),
}

pub struct Card {
    pub subject: Subject,
    duration: i64,
    raised: i64,
    remaining: i64,
    running: Option<i64>,
}

fn lifetime(kind: SessionAlertKind) -> i64 {
    match kind {
        SessionAlertKind::NeedsInput | SessionAlertKind::Message => ATTENTION_MS,
        SessionAlertKind::Failed => FAILED_MS,
        SessionAlertKind::Completed => FINISHED_MS,
    }
}

impl Card {
    pub fn new(alert: SessionAlert, now: i64) -> Self {
        let duration = lifetime(alert.kind);
        Self::with_subject(Subject::Session(alert), duration, now)
    }

    pub fn approval(approval: Approval, now: i64) -> Self {
        Self::with_subject(Subject::Approval(approval), ATTENTION_MS, now)
    }

    fn with_subject(subject: Subject, duration: i64, now: i64) -> Self {
        Self {
            subject,
            duration,
            remaining: duration,
            raised: now,
            running: None,
        }
    }

    pub fn session(&self) -> Option<&SessionAlert> {
        match &self.subject {
            Subject::Session(alert) => Some(alert),
            Subject::Approval(_) => None,
        }
    }

    pub fn age(&self, now: i64) -> String {
        let minutes = now.saturating_sub(self.raised) / MINUTE_MS;
        match minutes {
            n if n < 1 => "just now".into(),
            n if n < HOUR_MINUTES => format!("{n}m ago"),
            n => format!("{}h ago", n / HOUR_MINUTES),
        }
    }

    fn elapsed(&self, now: i64) -> i64 {
        self.running
            .map_or(0, |start| now.saturating_sub(start).max(0))
    }

    fn update_timer(&mut self, now: i64, visible: bool, paused: bool) -> bool {
        if !visible {
            self.remaining = self.duration;
            self.running = None;
        } else if paused {
            self.remaining = self.remaining.saturating_sub(self.elapsed(now));
            self.running = None;
        } else if self.running.is_none() {
            self.running = Some(now);
        }
        self.remaining > self.elapsed(now)
    }
}

pub fn expire(cards: &mut Vec<Card>, now: i64, paused: bool) {
    let mut index = 0;
    cards.retain_mut(|card| {
        let keep = card.update_timer(now, index < MAX_VISIBLE, paused);
        index += usize::from(keep);
        keep
    });
}

pub fn security_title(kind: SecurityNoticeKind) -> &'static str {
    match kind {
        SecurityNoticeKind::DeviceEnrolled => "A device was enrolled",
        SecurityNoticeKind::HostEnrolled => "A worker joined",
        SecurityNoticeKind::HostKeyReplaced => "A worker was replaced",
        SecurityNoticeKind::InstructionsRewritten => "Standing instructions were rewritten",
    }
}

pub fn message<'a>(
    alert: &'a SessionAlert,
    session: Option<&'a pm_protocol::domain::Session>,
) -> (&'a str, Option<&'a str>) {
    let heading = match alert.kind {
        SessionAlertKind::NeedsInput => "Needs input",
        SessionAlertKind::Failed => "Session failed",
        SessionAlertKind::Completed => "Session finished",
        SessionAlertKind::Message => alert
            .notification
            .as_ref()
            .map_or("Message", |message| message.title.as_str()),
    };
    let body = match alert.kind {
        SessionAlertKind::Message => alert
            .notification
            .as_ref()
            .map(|message| message.body.as_str()),
        SessionAlertKind::Failed => session.map(|session| session.state_detail.as_str()),
        _ => session.map(|session| session.headline.as_str()),
    };
    (heading, body)
}

pub fn keep_alert(alert: &SessionAlert, shown: Option<u64>, state: Option<SessionState>) -> bool {
    match alert.kind {
        SessionAlertKind::Message => alert.notification.is_some(),
        SessionAlertKind::NeedsInput => {
            shown != Some(alert.session_id) && state == Some(SessionState::NeedsInput)
        }
        _ => shown != Some(alert.session_id),
    }
}

/// What a card is about, which picks its tile color, glyph and label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    NeedsInput,
    Approval,
    Failed,
    Finished,
    Message,
}

impl Kind {
    pub fn of(card: &Card) -> Self {
        match &card.subject {
            Subject::Approval(_) => Self::Approval,
            Subject::Session(alert) => match alert.kind {
                SessionAlertKind::NeedsInput => Self::NeedsInput,
                SessionAlertKind::Failed => Self::Failed,
                SessionAlertKind::Completed => Self::Finished,
                SessionAlertKind::Message => Self::Message,
            },
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsInput => "needs you",
            Self::Approval => "approval",
            Self::Message => "message",
            Self::Failed => "failed",
            Self::Finished => "finished",
        }
    }

    fn tile(self) -> &'static str {
        match self {
            Self::NeedsInput => "tile-amber",
            Self::Approval => "tile-violet",
            Self::Failed => "tile-red",
            Self::Finished => "tile-green",
            Self::Message => "tile-blue",
        }
    }

    fn glyph(self) -> &'static [&'static str] {
        match self {
            Self::NeedsInput => &[
                "M9.1 9.2a3 3 0 1 1 4.3 2.7c-.9.4-1.4 1.1-1.4 2v.6",
                "M12 17.6h.01",
            ],
            Self::Approval => &[
                "M12 3.2l7 2.9v5.1c0 4.4-2.9 7.9-7 9.6-4.1-1.7-7-5.2-7-9.6V6.1l7-2.9z",
                "M9 12.2l2.1 2.1 4-4.2",
            ],
            Self::Failed => &["M7.5 7.5l9 9", "M16.5 7.5l-9 9"],
            Self::Finished => &["M5.5 12.6l4.2 4.2 8.8-9.3"],
            Self::Message => &[
                "M6.5 16V11a5.5 5.5 0 0 1 11 0v5l1.5 2h-14z",
                "M10 20.5a2 2 0 0 0 4 0",
            ],
        }
    }
}

pub fn link_label(kind: AgentNotificationLinkKind) -> &'static str {
    match kind {
        AgentNotificationLinkKind::Page => "published page",
        AgentNotificationLinkKind::Preview => "preview",
        AgentNotificationLinkKind::Item => "board item",
    }
}

/// Cards past the visible three, counted in the footer.
pub fn hidden_count(total: usize) -> usize {
    total.saturating_sub(MAX_VISIBLE)
}

/// The footer with Dismiss all appears once two cards are up.
pub fn shows_footer(total: usize) -> bool {
    total > 1
}

/// Every card under the newest keeps its body to one line.
pub fn is_compact(index: usize) -> bool {
    index > 0
}

/// CSS `white-space: normal`: runs of whitespace read as one space.
pub fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_body(text: &str) -> String {
    if text.chars().count() <= BODY_MAX_CHARS {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(BODY_MAX_CHARS - 1).collect();
    cut.truncate(cut.trim_end().len());
    cut.push(ELLIPSIS);
    cut
}

/// A card's bold lead-in and body, worded as the dashboard words them. The
/// session is its `(state_detail, headline)` when it is known.
pub fn card_text(
    alert: &SessionAlert,
    session: Option<(&str, &str)>,
) -> (Option<String>, Option<String>) {
    let present = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
    match alert.kind {
        SessionAlertKind::Message => alert.notification.as_ref().map_or((None, None), |message| {
            (present(&message.title), present(&message.body))
        }),
        SessionAlertKind::NeedsInput => (
            None,
            session
                .and_then(|(detail, headline)| present(detail).or_else(|| present(headline)))
                .map(|text| truncate_body(&super::format::report_text(&text))),
        ),
        SessionAlertKind::Failed => (
            None,
            Some(session.and_then(|(detail, _)| present(detail)).map_or_else(
                || "failed".into(),
                |detail| truncate_body(&super::format::report_text(&detail)),
            )),
        ),
        SessionAlertKind::Completed => (None, session.and_then(|(_, headline)| present(headline))),
    }
}

/// The link a native card can open: a published page or a preview. Board
/// items are dashboard routes the native client has no view for.
pub fn card_link(alert: &SessionAlert) -> Option<&AgentNotificationLink> {
    alert
        .notification
        .as_ref()
        .and_then(|message| message.link.as_ref())
        .filter(|link| {
            !link.url.is_empty()
                && matches!(
                    link.kind,
                    AgentNotificationLinkKind::Page | AgentNotificationLinkKind::Preview
                )
        })
}

/// `.alert-stack`: `top: calc(var(--topbar-height) + 10px)`, `right: 14px`,
/// `width: min(480px, 100vw - 28px)`, `gap: 10px`.
const STACK_WIDTH: f32 = 480.0;
const STACK_EDGE: f32 = 14.0;
const STACK_TOP: f32 = 10.0;
const STACK_GAP: f32 = 10.0;
/// `.alert-card`: 1px border at `--bright` 9%, 16px radius, `--panel` mixed
/// with 6% `--bright` at 94% opacity, 9% and 97% under the pointer.
const CARD_BORDER: f32 = 1.0;
const CARD_RADIUS: f32 = 16.0;
const CARD_EDGE_PCT: f32 = 9.0;
const CARD_TINT_PCT: f32 = 6.0;
const CARD_OPACITY_PCT: f32 = 94.0;
const CARD_HOVER_TINT_PCT: f32 = 9.0;
const CARD_HOVER_OPACITY_PCT: f32 = 97.0;
/// `.alert-card-icon`: a 34px tile 12px down a 56px column, 9px radius, a
/// top-to-bottom gradient from the tile mixed 72% with `--tile-ink`, and a
/// `0 1px 2px` shadow of black at 25%. Its glyph is 18px, stroked 2.2 on 24.
const ICON_COLUMN: f32 = 56.0;
const TILE_SIZE: f32 = 34.0;
const TILE_TOP: f32 = 12.0;
const TILE_RADIUS: f32 = 9.0;
const TILE_MIX_PCT: f32 = 72.0;
const TILE_GRADIENT_DEGREES: f32 = 180.0;
const TILE_SHADOW_Y: f32 = 1.0;
/// Twice the CSS 2px blur, as iced fades a shadow over half its radius.
const TILE_SHADOW_BLUR: f32 = 4.0;
const TILE_SHADOW_PCT: f32 = 25.0;
const GLYPH_SIZE: f32 = 18.0;
const GLYPH_STROKE: f32 = 2.2;
/// `.alert-card-head`: `padding: 12px 10px 0 0`, `gap: 8px`, a 13px semibold
/// title and an 11px age.
const HEAD_TOP: f32 = 12.0;
const HEAD_RIGHT: f32 = 10.0;
const HEAD_GAP: f32 = 8.0;
const TITLE_SIZE: f32 = 13.0;
const AGE_SIZE: f32 = 11.0;
/// `.alert-card-close`: a 24px circle at `--bright` 8%, `margin: -4px -2px
/// -4px 0`, a light 16px × with `line-height: 1`, shown while the card is hovered.
const CLOSE_SIZE: f32 = 24.0;
const CLOSE_INSET_Y: f32 = 4.0;
const CLOSE_INSET_RIGHT: f32 = 2.0;
const CLOSE_GLYPH: f32 = 16.0;
const CLOSE_FILL_PCT: f32 = 8.0;
/// `.alert-card-body`: 12.5px at 1.45, `margin: 2px 14px 13px 0`, two lines,
/// or one in a compact card.
const BODY_SIZE: f32 = 12.5;
const BODY_LINE: f32 = 1.45;
const BODY_TOP: f32 = 2.0;
const BODY_RIGHT: f32 = 14.0;
const BODY_BOTTOM: f32 = 13.0;
const BODY_LINES: usize = 2;
/// `.alert-card-link`: `margin: -4px 14px 13px 0`, `padding: 7px 10px`, 12px,
/// `--bright` 5% fill and 9% border, 8px radius, `--blue` 55% border on hover.
const LINK_PULL: f32 = 4.0;
const LINK_PAD_Y: f32 = 7.0;
const LINK_PAD_X: f32 = 10.0;
const LINK_SIZE: f32 = 12.0;
const LINK_FILL_PCT: f32 = 5.0;
const LINK_EDGE_PCT: f32 = 9.0;
const LINK_HOVER_PCT: f32 = 55.0;
const LINK_RADIUS: f32 = 8.0;
const LINK_GAP: f32 = 8.0;
/// `.alert-card-link-icon`: 18px, 4px radius, a bold 11px ↗ on `--blue` 18%.
const LINK_ICON: f32 = 18.0;
const LINK_ICON_RADIUS: f32 = 4.0;
const LINK_ICON_SIZE: f32 = 11.0;
const LINK_ICON_FILL_PCT: f32 = 18.0;
const LINK_KIND_SIZE: f32 = 11.0;
/// `.alert-stack-more` and `.alert-stack-clear`: `padding: 3px 10px`, 11.5px,
/// a 1px `--line` border, fully rounded, 6px apart.
const PILL_PAD_Y: f32 = 3.0;
const PILL_PAD_X: f32 = 10.0;
const PILL_SIZE: f32 = 11.5;
const PILL_RADIUS: f32 = 999.0;
const FOOTER_GAP: f32 = 6.0;

fn card_width(viewport: f32) -> f32 {
    STACK_WIDTH.min(viewport - 2.0 * STACK_EDGE).max(0.0)
}

/// `color-mix(in srgb, color-mix(in srgb, var(--panel), var(--bright) tint%), transparent)`
/// at `opacity` percent.
fn card_fill(d: Design, tint: f32, opacity: f32) -> Color {
    let fill = design::over(design::mix(d.color("bright"), tint), d.color("panel"));
    design::mix(fill, opacity)
}

fn tile(d: Design, kind: Kind) -> Element<'static, Message> {
    let base = d.color(kind.tile());
    let ink = d.color("tile-ink");
    let top = design::over(design::mix(base, TILE_MIX_PCT), ink);
    let paths: String = kind
        .glyph()
        .iter()
        .map(|path| format!("<path d='{path}'/>"))
        .collect();
    let channel = |value: f32| (value * 255.0).round() as u8;
    let glyph = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='rgb({},{},{})' stroke-width='{GLYPH_STROKE}' stroke-linecap='round' stroke-linejoin='round'>{paths}</svg>",
        channel(ink.r),
        channel(ink.g),
        channel(ink.b),
    );
    let gradient = iced::gradient::Linear::new(iced::Degrees(TILE_GRADIENT_DEGREES))
        .add_stop(0.0, top)
        .add_stop(1.0, base);
    container(
        svg(svg::Handle::from_memory(glyph.into_bytes()))
            .width(GLYPH_SIZE)
            .height(GLYPH_SIZE),
    )
    .center_x(TILE_SIZE)
    .center_y(TILE_SIZE)
    .style(move |_| container::Style {
        background: Some(iced::Background::Gradient(gradient.into())),
        border: Border {
            radius: TILE_RADIUS.into(),
            ..Default::default()
        },
        shadow: Shadow {
            color: design::mix(Color::BLACK, TILE_SHADOW_PCT),
            offset: Vector::new(0.0, TILE_SHADOW_Y),
            blur_radius: TILE_SHADOW_BLUR,
        },
        ..Default::default()
    })
    .into()
}

fn close_button(d: Design, dismiss: Action) -> Element<'static, Message> {
    let glyph = Font {
        weight: Weight::Light,
        ..design::system_ui()
    };
    button(
        container(
            iced::widget::text("×")
                .size(CLOSE_GLYPH)
                .line_height(LineHeight::Absolute(CLOSE_GLYPH.into()))
                .font(glyph),
        )
        .center_x(Fill)
        .center_y(Fill),
    )
    .padding(0)
    .width(CLOSE_SIZE)
    .height(CLOSE_SIZE)
    .style(move |_, status| native_button::Style {
        background: Some(design::mix(d.color("bright"), CLOSE_FILL_PCT).into()),
        text_color: d.color(
            if matches!(
                status,
                native_button::Status::Hovered | native_button::Status::Pressed
            ) {
                "bright"
            } else {
                "muted"
            },
        ),
        border: Border {
            radius: (CLOSE_SIZE / 2.0).into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .on_press(Message::Ui(dismiss))
    .into()
}

fn link_row<'a>(
    d: Design,
    link: &'a AgentNotificationLink,
    width: f32,
    open: Action,
) -> Element<'a, Message> {
    let kind = link_label(link.kind);
    let title_font = d.weight(Weight::Semibold);
    let title_max = width
        - 2.0 * (LINK_PAD_X + CARD_BORDER)
        - LINK_ICON
        - 2.0 * LINK_GAP
        - super::ellipsis::width(kind, LINK_KIND_SIZE, d.font());
    let blue = d.color("blue");
    let mark = container(
        txt(d, "↗", LINK_ICON_SIZE)
            .font(d.weight(Weight::Bold))
            .line_height(LineHeight::Absolute(LINK_ICON_SIZE.into()))
            .color(blue),
    )
    .center_x(LINK_ICON)
    .center_y(LINK_ICON)
    .style(move |_| container::Style {
        background: Some(design::mix(blue, LINK_ICON_FILL_PCT).into()),
        border: Border {
            radius: LINK_ICON_RADIUS.into(),
            ..Default::default()
        },
        ..Default::default()
    });
    let content = row![
        mark,
        txt(
            d,
            super::ellipsis::fit(&link.title, LINK_SIZE, title_font, title_max.max(0.0)),
            LINK_SIZE
        )
        .font(title_font)
        .wrapping(Wrapping::None)
        .color(d.color("bright"))
        .width(Fill),
        txt(d, kind, LINK_KIND_SIZE).color(d.color("muted")),
    ]
    .spacing(LINK_GAP)
    .align_y(iced::Center);
    button(content)
        .padding(design::inside_border([LINK_PAD_Y, LINK_PAD_X], CARD_BORDER))
        .width(Fill)
        .style(move |_, status| {
            let hovered = matches!(
                status,
                native_button::Status::Hovered | native_button::Status::Pressed
            );
            native_button::Style {
                background: Some(design::mix(d.color("bright"), LINK_FILL_PCT).into()),
                text_color: d.color("text"),
                border: Border {
                    color: if hovered {
                        design::over(
                            design::mix(d.color("blue"), LINK_HOVER_PCT),
                            d.color("line"),
                        )
                    } else {
                        design::mix(d.color("bright"), LINK_EDGE_PCT)
                    },
                    width: CARD_BORDER,
                    radius: LINK_RADIUS.into(),
                },
                ..Default::default()
            }
        })
        .on_press(Message::Ui(open))
        .into()
}

struct CardView<'a> {
    kind: Kind,
    title: String,
    heading: Option<String>,
    body: Option<String>,
    link: Option<(&'a AgentNotificationLink, Action)>,
    open: Action,
    dismiss: Action,
}

fn card_view<'a>(
    d: Design,
    card: CardView<'a>,
    age: String,
    compact: bool,
    width: f32,
) -> Element<'a, Message> {
    let content_width = width - 2.0 * CARD_BORDER - ICON_COLUMN;
    let title_font = d.weight(Weight::Semibold);
    let close_flow = CLOSE_SIZE - CLOSE_INSET_RIGHT;
    let title_max = content_width
        - HEAD_RIGHT
        - 2.0 * HEAD_GAP
        - close_flow
        - super::ellipsis::width(&age, AGE_SIZE, d.font());
    let head = container(
        row![
            txt(
                d,
                super::ellipsis::fit(&card.title, TITLE_SIZE, title_font, title_max.max(0.0)),
                TITLE_SIZE
            )
            .font(title_font)
            .wrapping(Wrapping::None)
            .color(d.color("bright"))
            .width(Fill),
            txt(d, age, AGE_SIZE).color(d.color("muted")),
            space()
                .width(close_flow)
                .height(CLOSE_SIZE - 2.0 * CLOSE_INSET_Y),
        ]
        .spacing(HEAD_GAP)
        .align_y(iced::Center),
    )
    .padding(iced::Padding {
        top: HEAD_TOP,
        right: HEAD_RIGHT,
        ..Default::default()
    });
    let mut text = column![head].width(Fill);
    let body_width = content_width - BODY_RIGHT;
    let heading = card.heading.map(|heading| collapse_whitespace(&heading));
    let body = card.body.map(|body| collapse_whitespace(&body));
    if heading.is_some() || body.is_some() {
        let strong = d.weight(Weight::Semibold);
        let separator = if heading.is_some() && body.is_some() {
            " "
        } else {
            ""
        };
        let spans = [
            (heading.as_deref().unwrap_or_default(), strong),
            (separator, d.font()),
            (body.as_deref().unwrap_or_default(), d.font()),
        ];
        let lines = if compact { 1 } else { BODY_LINES };
        let kept = super::ellipsis::clamp(&spans, BODY_SIZE, body_width.max(0.0), lines);
        let [lead, gap, rest]: [String; 3] = kept.try_into().unwrap_or_default();
        let paragraph = rich_text([
            Span::<'static, ()>::new(lead)
                .font(strong)
                .color(d.color("bright")),
            Span::new(gap),
            Span::new(rest),
        ])
        .size(BODY_SIZE)
        .font(d.font())
        .line_height(LineHeight::Relative(BODY_LINE))
        .wrapping(if compact {
            Wrapping::None
        } else {
            Wrapping::WordOrGlyph
        })
        .color(d.color("text"))
        .width(Fill);
        text = text.push(container(paragraph).padding(iced::Padding {
            top: BODY_TOP,
            right: BODY_RIGHT,
            bottom: if card.link.is_some() {
                BODY_BOTTOM - LINK_PULL
            } else {
                BODY_BOTTOM
            },
            left: 0.0,
        }));
    }
    if let Some((link, open)) = card.link {
        text = text.push(
            container(link_row(d, link, body_width, open)).padding(iced::Padding {
                right: BODY_RIGHT,
                bottom: BODY_BOTTOM,
                ..Default::default()
            }),
        );
    }
    let base = button(row![
        container(tile(d, card.kind))
            .center_x(ICON_COLUMN)
            .padding(iced::Padding {
                top: TILE_TOP,
                ..Default::default()
            }),
        text,
    ])
    .padding(CARD_BORDER)
    .width(width)
    .style(move |_, status| {
        let hovered = matches!(
            status,
            native_button::Status::Hovered | native_button::Status::Pressed
        );
        let (tint, opacity) = if hovered {
            (CARD_HOVER_TINT_PCT, CARD_HOVER_OPACITY_PCT)
        } else {
            (CARD_TINT_PCT, CARD_OPACITY_PCT)
        };
        native_button::Style {
            background: Some(card_fill(d, tint, opacity).into()),
            text_color: d.color("text"),
            border: Border {
                color: design::mix(d.color("bright"), CARD_EDGE_PCT),
                width: CARD_BORDER,
                radius: CARD_RADIUS.into(),
            },
            shadow: d.shadow("shadow-md"),
            ..Default::default()
        }
    })
    .on_press(Message::Ui(card.open));
    let head_line = TITLE_SIZE * BODY_LINE_HEIGHT;
    let close_top = CARD_BORDER + HEAD_TOP + (head_line - (CLOSE_SIZE - 2.0 * CLOSE_INSET_Y)) / 2.0
        - CLOSE_INSET_Y;
    let close = container(close_button(d, card.dismiss))
        .width(Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .padding(iced::Padding {
            top: close_top,
            right: CARD_BORDER + HEAD_RIGHT - CLOSE_INSET_RIGHT,
            ..Default::default()
        });
    iced::widget::hover(base, close)
}

fn card_content<'a>(app: &'a App, card: &'a Card) -> CardView<'a> {
    let kind = Kind::of(card);
    match &card.subject {
        Subject::Approval(approval) => CardView {
            kind,
            title: approval.title.clone(),
            heading: None,
            body: Some(approval.body.clone()).filter(|body| !body.trim().is_empty()),
            link: None,
            open: Action::Approval(approval.id.clone()),
            dismiss: Action::DismissApprovalAlert(approval.id.clone()),
        },
        Subject::Session(alert) => {
            let session = app.sessions.get(&alert.session_id);
            let (heading, body) = card_text(
                alert,
                session.map(|session| (session.state_detail.as_str(), session.headline.as_str())),
            );
            CardView {
                kind,
                title: session
                    .map(crate::session_name)
                    .unwrap_or_else(|| format!("session #{}", alert.session_id)),
                heading,
                body,
                link: card_link(alert).map(|link| {
                    (
                        link,
                        Action::OpenAlertLink(alert.session_id, alert.kind, link.url.clone()),
                    )
                }),
                open: Action::OpenAlert(alert.session_id, alert.kind),
                dismiss: Action::DismissAlert(alert.session_id, alert.kind),
            }
        }
    }
}

fn pill<'a>(d: Design, label: String, dismiss_all: bool) -> Element<'a, Message> {
    let padding = design::inside_border([PILL_PAD_Y, PILL_PAD_X], CARD_BORDER);
    let border = Border {
        color: d.color("line"),
        width: CARD_BORDER,
        radius: PILL_RADIUS.into(),
    };
    if !dismiss_all {
        return container(txt(d, label, PILL_SIZE).color(d.color("muted")))
            .padding(padding)
            .style(move |_| container::Style {
                background: Some(d.color("panel").into()),
                border,
                shadow: d.shadow("shadow-md"),
                ..Default::default()
            })
            .into();
    }
    button(txt(d, label, PILL_SIZE))
        .padding(padding)
        .style(move |_, status| native_button::Style {
            background: Some(d.color("panel-2").into()),
            text_color: d.color(
                if matches!(
                    status,
                    native_button::Status::Hovered | native_button::Status::Pressed
                ) {
                    "bright"
                } else {
                    "text"
                },
            ),
            border,
            ..Default::default()
        })
        .on_press(Message::Ui(Action::DismissAllAlerts))
        .into()
}

/// `.alert-stack`: the newest three cards at the top right, older ones with a
/// one-line body, then a count of the rest and Dismiss all.
pub fn view(app: &App, below_topbar: bool) -> Element<'_, Message> {
    let d = app.ui.design;
    let width = card_width(app.ui.viewport.width);
    let total = app.ui.alerts.len();
    let mut cards = column![].spacing(STACK_GAP).width(width);
    for (index, card) in app.ui.alerts.iter().take(MAX_VISIBLE).enumerate() {
        cards = cards.push(card_view(
            d,
            card_content(app, card),
            card.age(app.ui.now),
            is_compact(index),
            width,
        ));
    }
    if shows_footer(total) {
        let mut footer = row![space::horizontal()]
            .spacing(FOOTER_GAP)
            .align_y(iced::Center);
        let hidden = hidden_count(total);
        if hidden > 0 {
            footer = footer.push(pill(d, format!("+{hidden} more"), false));
        }
        cards = cards.push(footer.push(pill(d, "Dismiss all".into(), true)));
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let cards = iced::widget::stack![
        cards,
        crate::page_pane::cover_probe(crate::page_pane::ALERT_COVER)
    ];
    let stack = mouse_area(cards)
        .on_enter(Message::Ui(Action::AlertHover(true)))
        .on_exit(Message::Ui(Action::AlertHover(false)));
    container(opaque(stack))
        .width(Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .padding(iced::Padding {
            top: if below_topbar {
                TOPBAR_HEIGHT + STACK_TOP
            } else {
                STACK_TOP
            },
            right: STACK_EDGE,
            ..Default::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pm_protocol::domain::AgentNotification;

    #[test]
    fn visible_alerts_pause_and_hidden_cards_get_their_own_display_time() {
        let card = |id, kind| {
            Card::new(
                SessionAlert {
                    session_id: id,
                    kind,
                    notification: None,
                },
                0,
            )
        };
        let mut cards = vec![
            card(1, SessionAlertKind::Completed),
            card(2, SessionAlertKind::Failed),
            card(3, SessionAlertKind::Message),
            card(4, SessionAlertKind::Completed),
        ];
        expire(&mut cards, 0, false);
        expire(&mut cards, 4_000, true);
        expire(&mut cards, 14_000, false);
        assert_eq!(cards.len(), 4);
        expire(&mut cards, 15_000, false);
        assert_eq!(
            cards
                .iter()
                .map(|card| card.session().unwrap().session_id)
                .collect::<Vec<_>>(),
            [2, 3, 4]
        );
        expire(&mut cards, 19_999, false);
        assert_eq!(cards[0].session().unwrap().session_id, 4);
        expire(&mut cards, 20_000, false);
        assert!(cards.is_empty());
    }

    #[test]
    fn attention_alerts_clear_when_seen_or_resolved_but_messages_remain() {
        let mut alert = SessionAlert {
            session_id: 7,
            kind: SessionAlertKind::NeedsInput,
            notification: None,
        };
        assert!(keep_alert(&alert, Some(6), Some(SessionState::NeedsInput)));
        assert!(!keep_alert(&alert, Some(7), Some(SessionState::NeedsInput)));
        assert!(!keep_alert(&alert, None, Some(SessionState::Working)));
        alert.kind = SessionAlertKind::Message;
        alert.notification = Some(AgentNotification {
            title: "Ready".into(),
            body: "Build finished".into(),
            link: None,
        });
        assert!(keep_alert(&alert, Some(7), Some(SessionState::Working)));
    }

    fn alert(kind: SessionAlertKind) -> SessionAlert {
        SessionAlert {
            session_id: 3,
            kind,
            notification: None,
        }
    }

    #[test]
    fn cards_are_worded_like_the_dashboard() {
        let needs = alert(SessionAlertKind::NeedsInput);
        assert_eq!(
            card_text(&needs, Some(("  Type into &amp; run?  ", "Working"))),
            (None, Some("Type into & run?".into()))
        );
        assert_eq!(
            card_text(&needs, Some(("", "Fixing the build"))),
            (None, Some("Fixing the build".into()))
        );
        assert_eq!(card_text(&needs, None), (None, None));
        let failed = alert(SessionAlertKind::Failed);
        assert_eq!(
            card_text(&failed, Some(("", "x"))),
            (None, Some("failed".into()))
        );
        assert_eq!(card_text(&failed, None), (None, Some("failed".into())));
        assert_eq!(
            card_text(&failed, Some(("exit 2", ""))),
            (None, Some("exit 2".into()))
        );
        let finished = alert(SessionAlertKind::Completed);
        assert_eq!(card_text(&finished, Some(("", " "))), (None, None));
        assert_eq!(
            card_text(&finished, Some(("ignored", "Shipped it"))),
            (None, Some("Shipped it".into()))
        );
        let mut message = alert(SessionAlertKind::Message);
        message.notification = Some(AgentNotification {
            title: "Deploy finished".into(),
            body: "  ".into(),
            link: None,
        });
        assert_eq!(
            card_text(&message, None),
            (Some("Deploy finished".into()), None)
        );
    }

    #[test]
    fn long_bodies_are_cut_to_the_dashboard_limit_with_an_ellipsis() {
        let detail = "word ".repeat(60);
        let (_, body) = card_text(&alert(SessionAlertKind::NeedsInput), Some((&detail, "")));
        let body = body.unwrap();
        assert_eq!(body.chars().count(), BODY_MAX_CHARS);
        assert!(body.ends_with("word…"), "{body}");
        assert_eq!(collapse_whitespace(" a\n\n b\tc "), "a b c");
    }

    #[test]
    fn only_pages_and_previews_become_card_links() {
        use pm_protocol::domain::AgentNotificationLink;
        let mut message = alert(SessionAlertKind::Message);
        let with_link = |kind, url: &str| AgentNotification {
            title: "Ready".into(),
            body: String::new(),
            link: Some(AgentNotificationLink {
                kind,
                title: "report".into(),
                url: url.into(),
            }),
        };
        message.notification = Some(with_link(AgentNotificationLinkKind::Page, "https://r/"));
        assert_eq!(
            card_link(&message).map(|link| link_label(link.kind)),
            Some("published page")
        );
        message.notification = Some(with_link(AgentNotificationLinkKind::Preview, "https://p/"));
        assert_eq!(
            card_link(&message).map(|link| link_label(link.kind)),
            Some("preview")
        );
        message.notification = Some(with_link(
            AgentNotificationLinkKind::Item,
            "/bucket/1/item/4",
        ));
        assert!(card_link(&message).is_none());
        message.notification = Some(with_link(AgentNotificationLinkKind::Page, ""));
        assert!(card_link(&message).is_none());
    }

    #[test]
    fn each_card_kind_has_its_own_label_tile_and_glyph() {
        let kinds = [
            Kind::of(&Card::new(alert(SessionAlertKind::NeedsInput), 0)),
            Kind::of(&Card::approval(
                Approval {
                    id: "a".into(),
                    title: "t".into(),
                    body: "b".into(),
                },
                0,
            )),
            Kind::of(&Card::new(alert(SessionAlertKind::Failed), 0)),
            Kind::of(&Card::new(alert(SessionAlertKind::Completed), 0)),
            Kind::of(&Card::new(alert(SessionAlertKind::Message), 0)),
        ];
        assert_eq!(
            kinds.map(Kind::label),
            ["needs you", "approval", "failed", "finished", "message"]
        );
        let tiles: std::collections::HashSet<_> = kinds.iter().map(|kind| kind.tile()).collect();
        let glyphs: std::collections::HashSet<_> = kinds.iter().map(|kind| kind.glyph()).collect();
        assert_eq!(tiles.len(), kinds.len());
        assert_eq!(glyphs.len(), kinds.len());
    }

    #[test]
    fn the_stack_compacts_older_cards_and_counts_the_rest() {
        assert_eq!(
            (0..3).map(is_compact).collect::<Vec<_>>(),
            [false, true, true]
        );
        assert!(!shows_footer(1));
        assert!(shows_footer(2));
        assert_eq!(hidden_count(2), 0);
        assert_eq!(hidden_count(5), 2);
        assert_eq!(card_width(1280.0), STACK_WIDTH);
        assert_eq!(card_width(400.0), 400.0 - 2.0 * STACK_EDGE);
    }

    #[test]
    fn age_reads_like_the_dashboard() {
        let card = Card::new(alert(SessionAlertKind::Completed), 0);
        assert_eq!(card.age(30_000), "just now");
        assert_eq!(card.age(2 * MINUTE_MS), "2m ago");
        assert_eq!(card.age(125 * MINUTE_MS), "2h ago");
    }
}
