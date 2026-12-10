use super::{
    design, forms,
    shell::txt,
    spawn::Choice,
    state::{Action, Overlay},
};
use crate::{App, Message};
use iced::{
    widget::{column, container, row, text_editor},
    Element, Fill,
};
use pm_protocol::domain::{ClientMsg, InstructionTarget, SessionRole};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub bucket: u64,
    pub project: Option<u64>,
    pub target: InstructionTarget,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Write,
    Worker,
    Supervisor,
}
#[derive(Debug, Clone)]
pub enum Edit {
    Choose(Selection),
    Discard,
    Content(text_editor::Action),
    Note(String),
    Tab(Tab),
    Save,
    Revert(u64),
}
#[derive(Clone)]
enum Operation {
    History(Selection),
    Preview(Selection, Tab),
    Save(Selection, String, String),
    Revert(Selection),
}
#[derive(Clone, Deserialize)]
struct History {
    revision: u64,
    note: String,
    updated_at_unix_ms: i64,
}
pub struct Draft {
    pub selection: Option<Selection>,
    pub content: text_editor::Content,
    loaded: String,
    revision: u64,
    layer_id: Option<u64>,
    note: String,
    tab: Tab,
    preview: String,
    history: Vec<History>,
    error: String,
    pending: Option<Selection>,
    requests: HashMap<u64, (u64, Operation)>,
    generation: u64,
    latest_preview: Option<u64>,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            selection: None,
            content: text_editor::Content::new(),
            loaded: String::new(),
            revision: 0,
            layer_id: None,
            note: String::new(),
            tab: Tab::Write,
            preview: String::new(),
            history: vec![],
            error: String::new(),
            pending: None,
            requests: HashMap::new(),
            generation: 0,
            latest_preview: None,
        }
    }
}
impl Draft {
    fn dirty(&self) -> bool {
        self.content.text() != self.loaded || !self.note.trim().is_empty()
    }
    fn busy(&self) -> bool {
        self.requests
            .values()
            .any(|v| matches!(&v.1, Operation::Save(..) | Operation::Revert(..)))
    }
}
impl App {
    pub fn prepare_instructions(&mut self) {
        let selection = self.ui.instructions.selection.or_else(|| {
            self.bucket
                .or_else(|| self.buckets.keys().next().copied())
                .map(|bucket| Selection {
                    bucket,
                    project: None,
                    target: InstructionTarget::All,
                })
        });
        if let Some(selection) = selection {
            self.load_instructions(selection);
        }
    }
    fn load_instructions(&mut self, selection: Selection) {
        let layer = self
            .data
            .instructions
            .values()
            .find(|v| {
                v.bucket_id == selection.bucket
                    && v.project_id == selection.project
                    && v.target == selection.target
            })
            .cloned();
        let d = &mut self.ui.instructions;
        d.generation += 1;
        d.latest_preview = None;
        d.selection = Some(selection);
        d.loaded = layer
            .as_ref()
            .map(|v| v.markdown.clone())
            .unwrap_or_default();
        d.content = text_editor::Content::with_text(&d.loaded);
        d.revision = layer.as_ref().map(|v| v.revision).unwrap_or(0);
        d.layer_id = layer.map(|v| v.id);
        d.note.clear();
        d.error.clear();
        d.preview.clear();
        d.history.clear();
        d.tab = Tab::Write;
        if d.layer_id.is_some() {
            let seq = self.backend.command(ClientMsg::ListInstructions {
                bucket_id: selection.bucket,
                project_id: selection.project,
            });
            d.requests
                .insert(seq, (d.generation, Operation::History(selection)));
        }
    }
    pub fn sync_instructions(&mut self) {
        let d = &mut self.ui.instructions;
        if d.busy() {
            return;
        }
        if let Some(selection) = d.selection {
            let layer = self.data.instructions.values().find(|v| {
                v.bucket_id == selection.bucket
                    && v.project_id == selection.project
                    && v.target == selection.target
            });
            if let Some(layer) = layer {
                if layer.markdown == d.loaded {
                    d.revision = layer.revision;
                    d.layer_id = Some(layer.id);
                    return;
                }
            }
            let revision = layer.map(|v| v.revision).unwrap_or(0);
            if !d.dirty() && revision != d.revision {
                self.load_instructions(selection);
            }
        }
    }
    pub fn instruction_edit(&mut self, edit: Edit) {
        match edit {
            Edit::Choose(selection) => {
                if self.ui.instructions.selection == Some(selection) {
                    return;
                }
                if self.ui.instructions.dirty() {
                    self.ui.instructions.pending = Some(selection);
                    self.ui.overlay = Some(Overlay::DiscardInstructions);
                } else {
                    self.load_instructions(selection);
                }
            }
            Edit::Discard => {
                if let Some(selection) = self.ui.instructions.pending.take() {
                    self.load_instructions(selection);
                }
                self.ui.overlay = None;
            }
            Edit::Content(action) => {
                self.ui.instructions.content.perform(action);
            }
            Edit::Note(value) => self.ui.instructions.note = value,
            Edit::Tab(tab) => {
                self.ui.instructions.tab = tab;
                self.ui.instructions.preview.clear();
                if let (Some(selection), Some(role)) = (
                    self.ui.instructions.selection,
                    match tab {
                        Tab::Write => None,
                        Tab::Worker => Some(SessionRole::Worker),
                        Tab::Supervisor => Some(SessionRole::Supervisor),
                    },
                ) {
                    let seq = self.backend.command(ClientMsg::GetEffectiveInstructions {
                        bucket_id: selection.bucket,
                        project_id: selection.project,
                        role,
                    });
                    self.ui.instructions.requests.insert(
                        seq,
                        (
                            self.ui.instructions.generation,
                            Operation::Preview(selection, tab),
                        ),
                    );
                    self.ui.instructions.latest_preview = Some(seq);
                }
            }
            Edit::Save => {
                let d = &mut self.ui.instructions;
                if d.busy() || !d.dirty() {
                    return;
                }
                let Some(selection) = d.selection else {
                    return;
                };
                let markdown = d.content.text();
                let seq = self.backend.command(ClientMsg::SetInstructions {
                    bucket_id: selection.bucket,
                    project_id: selection.project,
                    target: selection.target,
                    markdown: markdown.clone(),
                    expected_revision: d.revision,
                    note: d.note.clone(),
                });
                d.error.clear();
                d.requests.insert(
                    seq,
                    (
                        d.generation,
                        Operation::Save(selection, markdown, d.note.clone()),
                    ),
                );
            }
            Edit::Revert(revision) => {
                let d = &mut self.ui.instructions;
                if d.busy() {
                    return;
                }
                if let (Some(selection), Some(layer_id)) = (d.selection, d.layer_id) {
                    let seq = self.backend.command(ClientMsg::RevertInstructions {
                        layer_id,
                        revision,
                        expected_revision: d.revision,
                        note: format!("revert to revision {revision}"),
                    });
                    d.requests
                        .insert(seq, (d.generation, Operation::Revert(selection)));
                }
            }
        }
    }
    pub fn instruction_result(
        &mut self,
        seq: u64,
        result: &Result<Option<u64>, String>,
        data: &[u8],
    ) {
        let Some((generation, operation)) = self.ui.instructions.requests.remove(&seq) else {
            return;
        };
        if generation != self.ui.instructions.generation {
            return;
        }
        let selection = match &operation {
            Operation::History(s)
            | Operation::Preview(s, _)
            | Operation::Save(s, _, _)
            | Operation::Revert(s) => *s,
        };
        if self.ui.instructions.selection != Some(selection) {
            return;
        }
        if let Err(error) = result {
            self.ui.instructions.error = error.clone();
            return;
        }
        match operation {
            Operation::History(_) => match serde_json::from_slice::<serde_json::Value>(data) {
                Ok(values) => {
                    self.ui.instructions.history = values
                        .as_array()
                        .and_then(|v| {
                            v.iter().find(|v| {
                                v.get("target").and_then(serde_json::Value::as_str)
                                    == Some(selection.target.as_str())
                            })
                        })
                        .and_then(|v| v.get("history"))
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();
                }
                Err(_) => {
                    self.ui.instructions.error =
                        "The controller returned invalid instruction history.".into()
                }
            },
            Operation::Preview(_, tab) => {
                if self.ui.instructions.tab == tab
                    && self.ui.instructions.latest_preview == Some(seq)
                {
                    match String::from_utf8(data.to_vec()) {
                        Ok(text) => self.ui.instructions.preview = text,
                        Err(_) => {
                            self.ui.instructions.error =
                                "The controller returned invalid instruction text.".into()
                        }
                    }
                }
            }
            Operation::Save(_, markdown, note) => {
                self.ui.instructions.loaded = markdown;
                if self.ui.instructions.note == note {
                    self.ui.instructions.note.clear();
                }
                self.sync_instructions();
                let seq = self.backend.command(ClientMsg::ListInstructions {
                    bucket_id: selection.bucket,
                    project_id: selection.project,
                });
                let d = &mut self.ui.instructions;
                d.requests
                    .insert(seq, (d.generation, Operation::History(selection)));
            }
            Operation::Revert(_) => self.load_instructions(selection),
        }
    }
}
fn edit(edit: Edit) -> Action {
    Action::Instruction(edit)
}
/// What the empty editor suggests writing.
const PLACEHOLDER: &str = "# Delivery rules\n\nA worker commit on a task branch is a checkpoint, not delivered work.\nRun the focused checks before you report done.";
const TAB_HEIGHT: f32 = 33.0;
/// `.set-layer-bar .ui-select`: sized to its longest option, at least 150px.
const SELECT_MIN_WIDTH: f32 = 150.0;
/// A select's 10px side padding and the room its arrow keeps.
const SELECT_CHROME: f32 = 40.0;
const TAB_BAR: f32 = 2.0;
/// `.ui-sect` keeps 26px above the history and 8px under its heading.
const HISTORY_GAP: f32 = 26.0;
const HISTORY_HEAD_GAP: f32 = 8.0;

pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let draft = &app.ui.instructions;
    let mut page = column![super::settings::heading(app, "Instructions", "Extra instructions layered onto agents at spawn and resume, never mid-turn. An agent's own CLAUDE.md and AGENTS.md are left alone.")].spacing(22);
    let Some(selection) = draft.selection else {
        return page
            .push(txt(d, "Create a bucket to add instructions.", 13.0))
            .into();
    };
    let buckets: Vec<_> = app
        .buckets
        .values()
        .map(|b| Choice {
            id: b.id.to_string(),
            label: b.name.clone(),
        })
        .collect();
    let selected = buckets
        .iter()
        .find(|v| v.id == selection.bucket.to_string())
        .cloned();
    let mut scopes = vec![Choice {
        id: String::new(),
        label: "Whole bucket".into(),
    }];
    scopes.extend(
        app.projects
            .values()
            .filter(|p| p.bucket_id == selection.bucket)
            .map(|p| Choice {
                id: p.id.to_string(),
                label: format!("Project: {}", p.name),
            }),
    );
    let selected_scope = scopes
        .iter()
        .find(|v| v.id == selection.project.map(|v| v.to_string()).unwrap_or_default())
        .cloned();
    let select_width = |choices: &[super::spawn::Choice]| {
        let widest = choices
            .iter()
            .map(|choice| super::ellipsis::width(&choice.label, 13.0, d.font()))
            .fold(0.0, f32::max);
        (widest + SELECT_CHROME).max(SELECT_MIN_WIDTH)
    };
    let bucket_width = select_width(&buckets);
    let scope_width = select_width(&scopes);
    let choose_bucket = super::select::pick_list(buckets, selected, move |c| {
        Message::Ui(edit(Edit::Choose(Selection {
            bucket: c.id.parse().unwrap_or(selection.bucket),
            project: None,
            ..selection
        })))
    })
    .width(Fill)
    .padding([5, 10])
    .font(d.font())
    .text_size(13)
    .style(design::select)
    .menu_style(design::menu);
    let choose_bucket = container(super::kit::native_select(choose_bucket, d)).width(bucket_width);
    let choose_scope = super::select::pick_list(scopes, selected_scope, move |c| {
        Message::Ui(edit(Edit::Choose(Selection {
            project: c.id.parse().ok(),
            ..selection
        })))
    })
    .width(Fill)
    .padding([5, 10])
    .font(d.font())
    .text_size(13)
    .style(design::select)
    .menu_style(design::menu);
    let choose_scope = container(super::kit::native_select(choose_scope, d)).width(scope_width);
    let targets = forms::segment(
        app,
        [
            (InstructionTarget::All, "Everyone"),
            (InstructionTarget::Worker, "Workers"),
            (InstructionTarget::Supervisor, "Supervisors"),
        ]
        .map(|(target, label)| {
            (
                label,
                edit(Edit::Choose(Selection {
                    target,
                    ..selection
                })),
                target == selection.target,
            )
        }),
    );
    let controls = row![
        txt(d, "Layer for", 12.0),
        choose_bucket,
        txt(d, "›", 12.0),
        choose_scope,
        iced::widget::space::horizontal(),
        txt(d, "Applies to", 12.0),
        targets
    ]
    .spacing(10)
    .align_y(iced::Center);
    let mut tabs = row![].spacing(2).align_y(iced::Center);
    for (tab, label) in [
        (Tab::Write, "Write"),
        (Tab::Worker, "Preview as worker"),
        (Tab::Supervisor, "Preview as supervisor"),
    ] {
        let selected = draft.tab == tab;
        tabs = tabs.push(
            column![
                super::controls::button(txt(d, label, 12.0))
                    .height(TAB_HEIGHT - TAB_BAR)
                    .padding([0, 10])
                    .style(move |theme, status| {
                        let mut style = design::quiet(theme, status);
                        if selected {
                            style.text_color = d.color("bright");
                        }
                        style.background = None;
                        style
                    })
                    .on_press(Message::Ui(edit(Edit::Tab(tab)))),
                container(iced::widget::space::horizontal())
                    .width(Fill)
                    .height(TAB_BAR)
                    .style(move |_| container::Style {
                        background: selected.then(|| d.color("amber").into()),
                        ..Default::default()
                    }),
            ]
            .width(iced::Shrink),
        );
    }
    tabs = tabs.push(iced::widget::space::horizontal()).push(
        txt(
            d,
            if draft.layer_id.is_some() {
                format!("Markdown · revision {}", draft.revision)
            } else {
                "Markdown · new layer, not saved yet".into()
            },
            11.0,
        )
        .color(d.color("dim")),
    );
    let line = || {
        iced::widget::rule::horizontal(1).style(move |_| iced::widget::rule::Style {
            color: d.color("line-soft"),
            snap: true,
            radius: 0.0.into(),
            fill_mode: iced::widget::rule::FillMode::Full,
        })
    };
    let mut editor = column![
        container(controls).padding([10, 14]),
        line(),
        container(tabs).padding([0, 10]),
        line()
    ];
    if draft.tab == Tab::Write {
        editor = editor.push(
            text_editor(&draft.content)
                .placeholder(PLACEHOLDER)
                .font(super::design::MONO)
                .style(design::editor)
                .padding([14, 16])
                .size(13)
                .line_height(iced::widget::text::LineHeight::Relative(1.55))
                .height(300)
                .on_action(|a| Message::Ui(edit(Edit::Content(a)))),
        );
    } else {
        editor = editor.push(
            container(txt(
                d,
                if draft.preview.is_empty() {
                    "No instructions apply to this role here."
                } else {
                    &draft.preview
                },
                13.0,
            ))
            .height(300),
        );
    }
    let save = super::shell::btn_lg(
        d,
        "Save revision",
        (!draft.busy() && draft.dirty()).then_some(Message::Ui(edit(Edit::Save))),
        true,
    );
    editor = editor.push(line()).push(
        container(
            row![
                super::controls::input(
                    "Revision note, for the history below (optional)",
                    &draft.note
                )
                .font(d.font())
                .size(13)
                .padding([5, 10])
                .style(design::input)
                .on_input(|v| Message::Ui(edit(Edit::Note(v)))),
                save,
            ]
            .spacing(8)
            .align_y(iced::Center),
        )
        .padding([10, 16])
        .style(move |_| d.surface("card-foot-bg")),
    );
    page = page.push(container(editor).padding(1).style(move |_| d.card()));
    if !draft.error.is_empty() {
        page = page.push(txt(d, &draft.error, 12.0).color(d.color("red")));
    }
    let mut history_head = row![txt(d, "History", 13.0)
        .font(d.weight(iced::font::Weight::Semibold))
        .line_height(iced::widget::text::LineHeight::Relative(1.5))
        .color(d.color("bright"))]
    .spacing(12)
    .align_y(iced::alignment::Vertical::Bottom);
    if draft.history.is_empty() {
        history_head = history_head.push(
            txt(
                d,
                "Saved revisions of this layer appear here, each with a revert.",
                12.0,
            )
            .line_height(iced::widget::text::LineHeight::Relative(1.5))
            .color(d.color("muted")),
        );
    }
    page = page.push(container(history_head).padding(iced::Padding {
        top: HISTORY_GAP,
        bottom: HISTORY_HEAD_GAP,
        ..Default::default()
    }));
    for revision in &draft.history {
        page = page.push(
            row![
                txt(d, format!("r{}", revision.revision), 12.0).width(50),
                column![
                    txt(
                        d,
                        if revision.note.is_empty() {
                            "No note"
                        } else {
                            &revision.note
                        },
                        13.0
                    ),
                    txt(
                        d,
                        super::format::timestamp(revision.updated_at_unix_ms),
                        11.0
                    )
                    .color(d.color("muted"))
                ]
                .width(Fill),
                forms::action(
                    app,
                    "Revert",
                    edit(Edit::Revert(revision.revision)),
                    draft.busy()
                ),
            ]
            .spacing(10)
            .padding(12),
        );
    }
    page.into()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_text_edits_and_revision_notes_are_unsaved_changes() {
        let mut draft = Draft::default();
        assert!(!draft.dirty());
        draft.note = "Reason for this revision".into();
        assert!(draft.dirty());
        draft.note.clear();
        draft.content = text_editor::Content::with_text("New instructions");
        assert!(draft.dirty());
        draft.loaded = "New instructions".into();
        assert!(!draft.dirty());
    }
}
