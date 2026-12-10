use super::state::Request;
use crate::App;
use pm_protocol::domain::{AgentKind, BucketIcon, ClientMsg, PermissionMode};
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    Buckets,
    #[default]
    Projects,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entity {
    NewBucket,
    NewProject,
    Bucket(u64),
    Project(u64),
}
impl Entity {
    pub fn bucket(self) -> bool {
        matches!(self, Self::NewBucket | Self::Bucket(_))
    }
    pub fn creating(self) -> bool {
        matches!(self, Self::NewBucket | Self::NewProject)
    }
}
#[derive(Debug, Clone)]
pub enum Field {
    Name,
    Bucket,
    Path,
    Worker,
    Agent,
    Profile,
    Permission,
    Replacement,
    IconText,
    IconColor,
    IconImage,
    WorkerPath(u64),
}
#[derive(Debug, Clone)]
pub enum Edit {
    UploadIcon,
    IconLoaded(u64, u64, Result<Option<String>, String>),
    Mode(Mode),
    Query(String),
    Open(Entity),
    Close,
    Field(Field, String),
    Allowed(u64, bool),
    NewDefault(bool),
    Save,
    Delete,
    CancelDelete,
    MakeDefault,
}
pub struct Editor {
    pub entity: Entity,
    pub name: String,
    pub bucket: u64,
    pub path: String,
    pub worker: Option<u64>,
    pub allowed: Vec<u64>,
    pub agent: Option<AgentKind>,
    pub profile: Option<u64>,
    pub permission: PermissionMode,
    pub replacement: Option<u64>,
    pub icon: BucketIcon,
    pub icon_preview: Option<iced::widget::image::Handle>,
    pub worker_paths: BTreeMap<u64, String>,
    pub is_default: bool,
    pub confirm_delete: bool,
}
#[derive(Clone)]
enum Step {
    Command(ClientMsg),
    Http(String, serde_json::Value),
    CreatedAgent(Mode, Option<AgentKind>),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Waiting {
    Control(u64),
    Http,
}
struct Run {
    id: u64,
    steps: VecDeque<Step>,
    waiting: Option<Waiting>,
    created: Option<u64>,
    completed: usize,
    close: bool,
}
#[derive(Default)]
pub struct Catalog {
    pub mode: Mode,
    pub query: String,
    pub editor: Option<Editor>,
    pub error: String,
    pub icon_error: String,
    pub icon_loading: bool,
    pub icon_version: u64,
    run: Option<Run>,
    serial: u64,
}
impl Catalog {
    pub fn busy(&self) -> bool {
        self.run.is_some() || self.icon_loading
    }
}

pub fn next_project_worker(
    allowed: &[u64],
    current: Option<u64>,
    bucket_default: u64,
) -> Option<u64> {
    if current.is_some_and(|id| allowed.contains(&id)) {
        current
    } else if current.is_none() && allowed.contains(&bucket_default) {
        None
    } else {
        allowed.first().copied()
    }
}
fn path_updates(
    stored: &[pm_protocol::domain::ProjectPath],
    edited: &BTreeMap<u64, String>,
    allowed: &[u64],
) -> Vec<(u64, Option<String>)> {
    allowed
        .iter()
        .filter_map(|id| {
            let value = edited.get(id).map(|v| v.trim()).unwrap_or("");
            let previous = stored.iter().find(|v| v.worker_id == *id);
            if !value.is_empty() && previous.map(|v| v.path.as_str()) != Some(value) {
                Some((*id, Some(value.into())))
            } else if value.is_empty() && previous.is_some() {
                Some((*id, None))
            } else {
                None
            }
        })
        .collect()
}
impl App {
    pub fn catalog_edit(&mut self, edit: Edit) {
        if matches!(edit, Edit::Open(_) | Edit::Close | Edit::Mode(_)) {
            self.ui.catalog.icon_version += 1;
            self.ui.catalog.icon_loading = false;
            self.ui.catalog.icon_error.clear();
        }
        match edit {
            Edit::UploadIcon => {}
            Edit::IconLoaded(epoch, version, result) => {
                if epoch
                    != self
                        .backend
                        .epoch
                        .load(std::sync::atomic::Ordering::Relaxed)
                    || version != self.ui.catalog.icon_version
                {
                    return;
                }
                self.ui.catalog.icon_loading = false;
                match result {
                    Ok(Some(image)) => self.catalog_field(Field::IconImage, image),
                    Ok(None) => {}
                    Err(error) => self.ui.catalog.icon_error = error,
                }
            }
            Edit::Mode(mode) => {
                self.ui.catalog.mode = mode;
                self.ui.catalog.editor = None;
                self.ui.catalog.error.clear();
            }
            Edit::Query(value) => self.ui.catalog.query = value,
            Edit::Open(entity) => self.open_catalog(entity),
            Edit::Close => self.ui.catalog.editor = None,
            Edit::NewDefault(value) => {
                if let Some(editor) = self.ui.catalog.editor.as_mut() {
                    editor.is_default = value;
                }
            }
            Edit::CancelDelete => {
                if let Some(editor) = self.ui.catalog.editor.as_mut() {
                    editor.confirm_delete = false;
                }
            }
            Edit::Field(field, value) => self.catalog_field(field, value),
            Edit::Allowed(id, checked) => {
                let Some(editor) = &mut self.ui.catalog.editor else {
                    return;
                };
                if checked {
                    if !editor.allowed.contains(&id) {
                        editor.allowed.push(id);
                    }
                } else {
                    if editor.allowed.len() <= 1 {
                        self.ui.catalog.error = "Select at least one Worker.".into();
                        return;
                    }
                    editor.allowed.retain(|v| *v != id);
                }
                if editor.entity.bucket() {
                    if !editor.worker.is_some_and(|v| editor.allowed.contains(&v)) {
                        editor.worker = editor.allowed.first().copied();
                    }
                } else {
                    let default = self
                        .buckets
                        .get(&editor.bucket)
                        .map(|v| v.default_worker_id)
                        .unwrap_or(0);
                    editor.worker = next_project_worker(&editor.allowed, editor.worker, default);
                }
                if editor
                    .replacement
                    .is_some_and(|v| !editor.allowed.contains(&v))
                {
                    editor.replacement = None;
                }
            }
            Edit::Save => self.save_catalog(),
            Edit::Delete => {
                if self.ui.catalog.busy() {
                    return;
                }
                let Some(editor) = self.ui.catalog.editor.as_mut() else {
                    return;
                };
                if !editor.confirm_delete {
                    editor.confirm_delete = true;
                    return;
                }
                let command = match editor.entity {
                    Entity::Bucket(id) => ClientMsg::DeleteBucket { id },
                    Entity::Project(id) => ClientMsg::DeleteProject { id },
                    _ => return,
                };
                self.run_catalog(vec![Step::Command(command)], true);
            }
            Edit::MakeDefault => {
                if let Some(Editor {
                    entity: Entity::Bucket(id),
                    ..
                }) = self.ui.catalog.editor.as_ref()
                {
                    self.run_catalog(
                        vec![Step::Http(
                            format!("api/buckets/{id}/default"),
                            serde_json::json!({}),
                        )],
                        false,
                    );
                }
            }
        }
    }
    fn open_catalog(&mut self, entity: Entity) {
        if self.ui.catalog.busy() {
            return;
        }
        let bucket_id = self
            .bucket
            .or_else(|| {
                self.buckets
                    .values()
                    .min_by_key(|b| b.position)
                    .map(|b| b.id)
            })
            .unwrap_or(0);
        let first_worker = self.data.workers.keys().next().copied();
        let mut editor = Editor {
            entity,
            name: String::new(),
            bucket: bucket_id,
            path: String::new(),
            worker: None,
            allowed: vec![],
            agent: None,
            profile: None,
            permission: PermissionMode::Inherit,
            replacement: None,
            icon: BucketIcon::default(),
            icon_preview: None,
            worker_paths: BTreeMap::new(),
            is_default: false,
            confirm_delete: false,
        };
        match entity {
            Entity::NewBucket => {
                editor.worker = first_worker;
                editor.allowed = first_worker.into_iter().collect();
                editor.permission = PermissionMode::Default;
                editor.agent = Some(AgentKind::ClaudeCode);
            }
            Entity::NewProject => {
                if let Some(bucket) = self.buckets.get(&bucket_id) {
                    editor.allowed = bucket.allowed_worker_ids.clone();
                }
            }
            Entity::Bucket(id) => {
                let Some(bucket) = self.buckets.get(&id) else {
                    return;
                };
                editor.name = bucket.name.clone();
                editor.bucket = id;
                editor.worker = Some(bucket.default_worker_id);
                editor.allowed = bucket.allowed_worker_ids.clone();
                editor.agent = bucket.default_agent;
                editor.profile = bucket.model_profile_id;
                editor.permission = bucket.permission_mode;
                editor.icon = bucket.icon.clone();
                editor.icon_preview = editor
                    .icon
                    .image
                    .as_deref()
                    .and_then(super::buckets::decode_icon);
                editor.is_default = bucket.is_default;
            }
            Entity::Project(id) => {
                let Some(project) = self.projects.get(&id) else {
                    return;
                };
                editor.name = project.name.clone();
                editor.bucket = project.bucket_id;
                editor.path = project.path.clone();
                editor.worker = project.worker_id;
                editor.allowed = project.allowed_worker_ids.clone();
                editor.agent = project.default_agent;
                editor.profile = project.model_profile_id;
                editor.permission = project.permission_mode;
                editor.worker_paths = project
                    .worker_paths
                    .iter()
                    .map(|v| (v.worker_id, v.path.clone()))
                    .collect();
            }
        }
        self.ui.catalog.error.clear();
        self.ui.catalog.editor = Some(editor);
    }
    fn catalog_field(&mut self, field: Field, value: String) {
        if self.ui.catalog.busy() {
            return;
        }
        let Some(editor) = self.ui.catalog.editor.as_mut() else {
            return;
        };
        match field {
            Field::Name => editor.name = value,
            Field::Bucket => {
                if let Ok(id) = value.parse::<u64>() {
                    if let Some(bucket) = self.buckets.get(&id) {
                        editor.bucket = id;
                        editor.allowed = bucket.allowed_worker_ids.clone();
                        editor.worker = None;
                        editor.worker_paths.clear();
                    }
                }
            }
            Field::Path => editor.path = value,
            Field::Worker => editor.worker = value.parse().ok(),
            Field::Agent => {
                editor.agent = AgentKind::SELECTABLE
                    .iter()
                    .find(|a| a.as_str() == value)
                    .copied()
            }
            Field::Profile => editor.profile = value.parse().ok(),
            Field::Permission => {
                if let Some(mode) = PermissionMode::parse(&value) {
                    editor.permission = mode;
                }
            }
            Field::Replacement => editor.replacement = value.parse().ok(),
            Field::IconText => editor.icon.text = (!value.is_empty()).then_some(value),
            Field::IconColor => editor.icon.color = (!value.is_empty()).then_some(value),
            Field::IconImage => {
                editor.icon_preview = super::buckets::decode_icon(&value);
                editor.icon.image = (!value.is_empty()).then_some(value);
                self.ui.catalog.icon_error.clear();
            }
            Field::WorkerPath(id) => {
                editor.worker_paths.insert(id, value);
            }
        }
    }
    fn save_catalog(&mut self) {
        if self.ui.catalog.busy() {
            return;
        }
        let Some(e) = self.ui.catalog.editor.as_ref() else {
            return;
        };
        if e.allowed.is_empty() {
            self.ui.catalog.error = "Select at least one Worker.".into();
            return;
        }
        if e.entity.creating() && e.name.trim().is_empty() {
            self.ui.catalog.error = "Enter a name.".into();
            return;
        }
        if e.entity.bucket() && !e.worker.is_some_and(|v| e.allowed.contains(&v)) {
            self.ui.catalog.error = "Choose a default Worker from the allowed Workers.".into();
            return;
        }
        let mut steps = vec![];
        match e.entity {
            Entity::NewBucket => {
                steps.push(Step::Command(ClientMsg::CreateBucket {
                    name: e.name.trim().into(),
                    allowed_worker_ids: e.allowed.clone(),
                    default_worker_id: e.worker.unwrap(),
                    is_default: e.is_default,
                }));
                steps.push(Step::CreatedAgent(Mode::Buckets, e.agent));
            }
            Entity::NewProject => {
                steps.push(Step::Command(ClientMsg::CreateProject {
                    bucket_id: e.bucket,
                    name: e.name.trim().into(),
                    path: e.path.trim().into(),
                    worker_id: e.worker,
                    allowed_worker_ids: e.allowed.clone(),
                }));
                steps.push(Step::CreatedAgent(Mode::Projects, e.agent));
            }
            Entity::Bucket(id) => {
                let mut body =
                    serde_json::json!({"worker_id":e.worker,"allowed_worker_ids":e.allowed});
                if let Some(replacement) = e.replacement {
                    body["replacement_worker_id"] = replacement.into();
                }
                steps.extend([
                    Step::Http(format!("api/buckets/{id}/worker"), body),
                    Step::Command(ClientMsg::SetBucketDefaultAgent {
                        bucket_id: id,
                        agent: e.agent,
                    }),
                    Step::Command(ClientMsg::SetBucketModelProfile {
                        bucket_id: id,
                        model_profile_id: e.profile,
                    }),
                    Step::Command(ClientMsg::SetBucketPermissionMode {
                        bucket_id: id,
                        mode: e.permission,
                    }),
                    Step::Command(ClientMsg::SetBucketIcon {
                        bucket_id: id,
                        icon: e.icon.clone(),
                    }),
                ]);
            }
            Entity::Project(id) => {
                let Some(project) = self.projects.get(&id) else {
                    return;
                };
                steps.extend([
                    Step::Command(ClientMsg::UpdateProject {
                        project_id: id,
                        path: Some(e.path.trim().into()),
                        permission_mode: None,
                        worker_id: None,
                    }),
                    Step::Http(
                        format!("api/projects/{id}/worker"),
                        serde_json::json!({"worker_id":e.worker,"allowed_worker_ids":e.allowed}),
                    ),
                ]);
                steps.extend(
                    path_updates(&project.worker_paths, &e.worker_paths, &e.allowed)
                        .into_iter()
                        .map(|(worker, path)| {
                            Step::Command(ClientMsg::SetProjectWorkerPath {
                                project_id: id,
                                worker: worker.to_string(),
                                path,
                            })
                        }),
                );
                steps.extend([
                    Step::Command(ClientMsg::SetProjectDefaultAgent {
                        project_id: id,
                        agent: e.agent,
                    }),
                    Step::Command(ClientMsg::SetProjectModelProfile {
                        project_id: id,
                        model_profile_id: e.profile,
                    }),
                    Step::Command(ClientMsg::SetProjectPermissionMode {
                        project_id: id,
                        mode: e.permission,
                    }),
                ]);
            }
        }
        self.run_catalog(steps, true);
    }
    fn run_catalog(&mut self, steps: Vec<Step>, close: bool) {
        if self.ui.catalog.busy() {
            return;
        }
        self.ui.catalog.serial += 1;
        self.ui.catalog.error.clear();
        self.ui.catalog.run = Some(Run {
            id: self.ui.catalog.serial,
            steps: steps.into(),
            waiting: None,
            created: None,
            completed: 0,
            close,
        });
        self.advance_catalog();
    }
    fn advance_catalog(&mut self) {
        let Some(run) = self.ui.catalog.run.as_mut() else {
            return;
        };
        let Some(step) = run.steps.pop_front() else {
            let close = run.close;
            self.ui.catalog.run = None;
            if close {
                self.ui.catalog.editor = None;
            }
            return;
        };
        match step {
            Step::Http(path, body) => {
                let id = run.id;
                run.waiting = Some(Waiting::Http);
                self.api(Request::Catalog(id), "POST", &path, Some(body));
            }
            Step::Command(command) => {
                run.waiting = Some(Waiting::Control(self.backend.command(command)))
            }
            Step::CreatedAgent(mode, agent) => {
                let Some(id) = run.created else {
                    self.ui.catalog.error = "The controller did not return the created ID. Review the catalog before retrying.".into();
                    self.ui.catalog.run = None;
                    return;
                };
                let command = if mode == Mode::Buckets {
                    ClientMsg::SetBucketDefaultAgent {
                        bucket_id: id,
                        agent,
                    }
                } else {
                    ClientMsg::SetProjectDefaultAgent {
                        project_id: id,
                        agent,
                    }
                };
                run.waiting = Some(Waiting::Control(self.backend.command(command)));
            }
        }
    }
    fn catalog_step_result(&mut self, result: &Result<Option<u64>, String>) {
        let Some(run) = self.ui.catalog.run.as_mut() else {
            return;
        };
        match result {
            Ok(created) => {
                if created.is_some() {
                    run.created = *created;
                }
                run.completed += 1;
                run.waiting = None;
                self.advance_catalog();
            }
            Err(error) => {
                self.ui.catalog.error = if run.completed > 0 {
                    format!("{error} Some earlier changes may already be saved; review the catalog before retrying.")
                } else {
                    error.clone()
                };
                self.ui.catalog.run = None;
            }
        }
    }
    pub fn catalog_command_result(&mut self, seq: u64, result: &Result<Option<u64>, String>) {
        if self
            .ui
            .catalog
            .run
            .as_ref()
            .is_some_and(|run| run.waiting == Some(Waiting::Control(seq)))
        {
            self.catalog_step_result(result);
        }
    }
    pub fn catalog_http_result(&mut self, id: u64, error: Option<String>) {
        if self
            .ui
            .catalog
            .run
            .as_ref()
            .is_some_and(|run| run.id == id && run.waiting == Some(Waiting::Http))
        {
            self.catalog_step_result(&error.map_or(Ok(None), Err));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn removing_a_default_worker_selects_an_allowed_replacement() {
        assert_eq!(super::next_project_worker(&[1, 2], None, 1), None);
        assert_eq!(super::next_project_worker(&[2], None, 1), Some(2));
        assert_eq!(super::next_project_worker(&[2], Some(1), 1), Some(2));
        assert_eq!(super::next_project_worker(&[1, 2], Some(2), 1), Some(2));
    }
    #[test]
    fn worker_path_edits_clear_stored_rows_and_ignore_disallowed_workers() {
        use pm_protocol::domain::ProjectPath;
        let stored = vec![
            ProjectPath {
                worker_id: 1,
                path: "/old".into(),
            },
            ProjectPath {
                worker_id: 2,
                path: "/shared".into(),
            },
        ];
        let edited = [(1, " ".into()), (2, "/shared".into()), (3, " /new ".into())]
            .into_iter()
            .collect();
        assert_eq!(
            super::path_updates(&stored, &edited, &[1, 2]),
            vec![(1, None)]
        );
        assert_eq!(
            super::path_updates(&stored, &edited, &[1, 2, 3]),
            vec![(1, None), (3, Some("/new".into()))]
        );
    }
}
