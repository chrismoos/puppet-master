//! The bucket and session switcher card the rail's search button opens.

use super::design::{self, Design, RAIL_WIDTH};
use super::session_search::Choice;
use super::shell::{session_bucket, txt, BODY_LINE_HEIGHT};
use super::state::Action;
use crate::{App, Message};
use iced::widget::{button, column, container, mouse_area, row, scrollable, space, text_input};
use iced::{Border, Element, Fill, Length};

/// `.sb-switcher.is-inline` insets the card 6px from the top and 8px from
/// each side of the session column.
const INSET_TOP: f32 = 6.0;
const INSET_SIDE: f32 = 8.0;
const SIDEBAR_BORDER: f32 = 1.0;
const MENU_MAX_HEIGHT: f32 = 520.0;
const MENU_MAX_VIEWPORT: f32 = 0.7;
const SEARCH_PADDING: f32 = 6.0;
const INPUT_HEIGHT: f32 = 30.0;
const INPUT_PADDING_Y: f32 = 4.0;
/// The right padding also reserves the 1em a search field keeps for its
/// clear button, which clips a long placeholder.
const INPUT_PADDING_X: f32 = 8.0;
const LIST_PADDING: f32 = 4.0;
const ITEM_PADDING: [f32; 2] = [5.0, 8.0];
const COLUMN_GAP: f32 = 6.0;
const NEEDS_COLUMN: f32 = 18.0;
const COUNT_CHARS: f32 = 3.0;
const ITEM_SIZE: f32 = 13.0;
const SMALL_SIZE: f32 = 11.0;
const LABEL_SIZE: f32 = 10.0;
const CURRENT_BAR: f32 = 2.0;
const PILL_SIZE: f32 = 16.0;

/// Where the card sits and how wide it is, given the sidebar's total width.
pub fn frame(app: &App) -> (f32, f32, f32) {
    placement(
        app.ui.sidebar_width,
        app.ui.sidebar_style == super::appearance::SidebarStyle::Rail,
    )
}

fn placement(sidebar_width: f32, rail: bool) -> (f32, f32, f32) {
    let rail = if rail { RAIL_WIDTH } else { 0.0 };
    let width = (sidebar_width - rail - SIDEBAR_BORDER - 2.0 * INSET_SIDE).max(0.0);
    (rail + INSET_SIDE, design::TOPBAR_HEIGHT + INSET_TOP, width)
}

fn current(app: &App, choice: Choice) -> bool {
    match choice {
        Choice::AllBuckets => app.ui.all && !app.ui.needs_scope,
        Choice::NeedsYou => app.ui.needs_scope,
        Choice::Bucket(id) => !app.ui.all && !app.ui.needs_scope && app.bucket == Some(id),
        Choice::Session(_) | Choice::AllResults => false,
    }
}

fn needs_pill(d: Design, count: usize) -> Element<'static, Message> {
    let cell = container(if count == 0 {
        Element::from(space::horizontal().width(0))
    } else {
        container(
            txt(d, count.to_string(), LABEL_SIZE)
                .font(d.weight(iced::font::Weight::Bold))
                .line_height(iced::widget::text::LineHeight::Absolute(PILL_SIZE.into()))
                .color(d.color("accent-ink")),
        )
        .padding([0.0, 4.0])
        .height(PILL_SIZE)
        .center_x(Length::Shrink)
        .style(move |_| container::Style {
            background: Some(d.color("amber").into()),
            border: Border {
                radius: (PILL_SIZE / 2.0).into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
    });
    cell.width(NEEDS_COLUMN)
        .align_x(iced::alignment::Horizontal::Right)
        .into()
}

fn item(
    d: Design,
    content: Element<'static, Message>,
    choice: Choice,
    active: bool,
    is_current: bool,
) -> Element<'static, Message> {
    let entry = button(content)
        .padding(ITEM_PADDING)
        .width(Fill)
        .style(move |_, _| {
            let (background, border) = if is_current {
                (Some(d.color("selected-tint").into()), Border::default())
            } else if active {
                (
                    Some(d.color("hover-tint").into()),
                    Border {
                        color: d.color("line"),
                        width: 1.0,
                        radius: 0.0.into(),
                    },
                )
            } else {
                (None, Border::default())
            };
            button::Style {
                background,
                text_color: d.color(if is_current { "bright" } else { "text" }),
                border: Border {
                    radius: d.px("radius-btn").into(),
                    ..border
                },
                ..Default::default()
            }
        })
        .on_press(Message::Ui(Action::PickSearchChoice(choice)));
    let entry: Element<'static, Message> = if is_current {
        iced::widget::stack![
            entry,
            container(space::horizontal())
                .width(CURRENT_BAR)
                .height(Fill)
                .style(move |_| container::Style {
                    background: Some(d.color("amber").into()),
                    ..Default::default()
                })
        ]
        .into()
    } else {
        entry.into()
    };
    container(
        mouse_area(entry).on_move(move |_| Message::Ui(Action::HighlightSearchChoice(choice))),
    )
    .id(choice.id())
    .into()
}

/// Chromium's search-field clear button: a 10px blue-gray cross.
const CLEAR_SIZE: f32 = 10.0;
const CLEAR_INSET: f32 = 11.0;
const CLEAR_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><path d="M1 1L9 9M9 1L1 9" stroke="#3c66ab" stroke-width="2"/></svg>"##;

fn clear_glyph() -> Element<'static, Message> {
    use std::sync::OnceLock;
    static HANDLE: OnceLock<iced::widget::svg::Handle> = OnceLock::new();
    iced::widget::svg(
        HANDLE
            .get_or_init(|| iced::widget::svg::Handle::from_memory(CLEAR_SVG))
            .clone(),
    )
    .width(CLEAR_SIZE)
    .height(CLEAR_SIZE)
    .into()
}

pub fn view(app: &App) -> Element<'static, Message> {
    let d = app.ui.design;
    let (_, _, width) = frame(app);
    let line =
        |size: f32| iced::widget::text::LineHeight::Absolute((size * BODY_LINE_HEIGHT).into());
    let inner = width - 2.0 * SIDEBAR_BORDER - 2.0 * LIST_PADDING - 2.0 * ITEM_PADDING[1];
    let count_width = d.ch(ITEM_SIZE) * COUNT_CHARS;
    let columns_name = inner - 2.0 * COLUMN_GAP - NEEDS_COLUMN - count_width;
    let searching = !app.ui.search.trim().is_empty();
    let choices = app.search_choices();
    let active_index = app.ui.search_index.min(choices.len().saturating_sub(1));
    let mut list = column![];
    let mut previous_group = None;
    for (index, choice) in choices.iter().copied().enumerate() {
        let group = match choice {
            Choice::Bucket(_) => Some("Buckets"),
            Choice::Session(_) => Some("Sessions"),
            _ => None,
        };
        let labeled = match group {
            Some("Buckets") => searching,
            Some(_) => true,
            None => false,
        };
        if labeled && group != previous_group {
            list = list.push(
                container(
                    txt(d, d.label(group.unwrap_or_default()), LABEL_SIZE)
                        .font(d.font())
                        .line_height(line(LABEL_SIZE))
                        .color(d.color("muted")),
                )
                .padding(iced::Padding {
                    top: 8.0,
                    right: 8.0,
                    bottom: 2.0,
                    left: 8.0,
                }),
            );
        }
        previous_group = group;
        let is_current = current(app, choice);
        let name_font = if is_current {
            d.weight(iced::font::Weight::Bold)
        } else {
            d.font()
        };
        let name = |label: &str, max: f32| {
            txt(
                d,
                super::ellipsis::fit(label, ITEM_SIZE, name_font, max),
                ITEM_SIZE,
            )
            .font(name_font)
            .line_height(line(ITEM_SIZE))
            .wrapping(iced::widget::text::Wrapping::None)
        };
        let content: Element<'static, Message> = match choice {
            Choice::Session(id) => {
                let title = app
                    .rows
                    .iter()
                    .find(|row| row.id == id)
                    .map(|row| row.title.clone())
                    .unwrap_or_default();
                let bucket = session_bucket(app, id)
                    .and_then(|id| app.buckets.get(&id))
                    .map(|bucket| bucket.name.clone());
                let bucket_max = inner * 0.4;
                let mut entry = row![container(name(&title, inner)).width(Fill)]
                    .spacing(8)
                    .align_y(iced::Center);
                if let Some(bucket) = bucket {
                    entry = entry.push(
                        txt(
                            d,
                            super::ellipsis::fit(&bucket, SMALL_SIZE, d.font(), bucket_max),
                            SMALL_SIZE,
                        )
                        .color(d.color("muted"))
                        .wrapping(iced::widget::text::Wrapping::None),
                    );
                }
                entry.into()
            }
            Choice::AllResults => name(
                &super::session_search::show_all_label(app.ui.session_search.total),
                inner,
            )
            .color(d.color("blue"))
            .into(),
            scope => {
                let label = match scope {
                    Choice::AllBuckets => "All buckets".to_owned(),
                    Choice::NeedsYou => "Needs you".to_owned(),
                    Choice::Bucket(id) => app.buckets[&id].name.clone(),
                    _ => unreachable!(),
                };
                let (needs, live) =
                    super::session_search::choice_counts(scope, &app.ui.session_status.buckets)
                        .unwrap_or_default();
                row![
                    container(name(&label, columns_name)).width(Fill),
                    needs_pill(d, needs),
                    container(
                        txt(
                            d,
                            live.map(|count| count.to_string()).unwrap_or_default(),
                            SMALL_SIZE
                        )
                        .font(name_font)
                        .line_height(line(SMALL_SIZE))
                        .color(d.color("muted"))
                    )
                    .width(count_width),
                ]
                .spacing(COLUMN_GAP)
                .align_y(iced::Center)
                .into()
            }
        };
        list = list.push(item(d, content, choice, index == active_index, is_current));
        if !searching && choice == Choice::NeedsYou {
            list =
                list.push(
                    container(container(space::horizontal()).width(Fill).height(1).style(
                        move |_| container::Style {
                            background: Some(d.color("line-soft").into()),
                            ..Default::default()
                        },
                    ))
                    .padding([4, 0]),
                );
        }
    }
    if searching {
        let search = &app.ui.session_search;
        let (status, color) = if let Some(error) = &search.error {
            (error.clone(), "red")
        } else if search.pending.is_some() {
            ("searching…".to_owned(), "muted")
        } else if choices.is_empty() {
            ("no matches".to_owned(), "muted")
        } else {
            (String::new(), "muted")
        };
        if !status.is_empty() {
            list = list
                .push(container(txt(d, status, SMALL_SIZE).color(d.color(color))).padding([4, 8]));
        }
    }
    let input = super::controls::input("Find a bucket or session", &app.ui.search)
        .id("session-search")
        .font(d.font())
        .size(ITEM_SIZE)
        .line_height(iced::widget::text::LineHeight::Absolute(
            (INPUT_HEIGHT - 2.0 * INPUT_PADDING_Y).into(),
        ))
        .padding(iced::Padding {
            top: INPUT_PADDING_Y,
            bottom: INPUT_PADDING_Y,
            left: INPUT_PADDING_X,
            right: INPUT_PADDING_X + ITEM_SIZE,
        })
        .style(move |theme, status| text_input::Style {
            background: d.color("panel").into(),
            value: d.color("text"),
            ..design::input(theme, status)
        })
        .on_input(|s| Message::Ui(Action::Search(s)))
        .on_submit(Message::Ui(Action::OpenSearchResult));
    let clear: Element<'static, Message> = if app.ui.search.is_empty() {
        space::horizontal().width(0).into()
    } else {
        button(clear_glyph())
            .padding(0)
            .style(|_, _| button::Style::default())
            .on_press(Message::Ui(Action::Search(String::new())))
            .into()
    };
    let field = iced::widget::stack![
        super::controls::focus_target(input, "session-search"),
        container(clear)
            .width(Fill)
            .height(INPUT_HEIGHT)
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::Center)
            .padding(iced::Padding {
                right: CLEAR_INSET,
                ..Default::default()
            }),
    ];
    let search = container(field).padding(SEARCH_PADDING).width(Fill);
    let divider = container(space::horizontal())
        .width(Fill)
        .height(1)
        .style(move |_| container::Style {
            background: Some(d.color("line-soft").into()),
            ..Default::default()
        });
    let max_height = (app.ui.viewport.height * MENU_MAX_VIEWPORT).min(MENU_MAX_HEIGHT);
    container(column![
        search,
        divider,
        scrollable(list.padding(LIST_PADDING))
            .id(super::session_search::SCROLL_ID)
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new().width(0).scroller_width(0)
            )),
    ])
    .width(width)
    .max_height(max_height)
    .padding(SIDEBAR_BORDER)
    .style(move |_| container::Style {
        background: Some(d.color("panel-2").into()),
        border: Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-menu").into(),
        },
        shadow: d.shadow("shadow-md"),
        ..Default::default()
    })
    .into()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_card_insets_into_the_session_column_like_the_inline_switcher() {
        assert_eq!(super::placement(304.0, true), (66.0, 52.0, 229.0));
        assert_eq!(super::placement(304.0, false), (8.0, 52.0, 287.0));
        assert_eq!(super::placement(10.0, true).2, 0.0);
    }
}
