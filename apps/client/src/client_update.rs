use iced::widget::markdown;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const RELEASE_BASE_URL: &str = "https://dl.puppet-master.xyz";
pub const STABLE_CHANNEL: &str = "stable";
pub const DEV_CHANNEL: &str = "dev";
pub const CHANNEL_OPTIONS: &[&str] = &[STABLE_CHANNEL, DEV_CHANNEL];
pub const CLIENT_CHECK_INTERVAL_SECS: u64 = 6 * 60 * 60;

#[cfg(not(target_arch = "wasm32"))]
const RELEASE_PUBLIC_KEY: &str = match option_env!("PM_RELEASE_PUBKEY") {
    Some(key) if !key.is_empty() => key,
    _ => include_str!("../../../crates/pm-daemon/src/release_pubkey.txt"),
};
#[cfg(not(target_arch = "wasm32"))]
const KEY_UNSET: &str = "unset";
#[cfg(not(target_arch = "wasm32"))]
const CHANNEL_PREF_FILE: &str = "client-update-channel.txt";
#[cfg(not(target_arch = "wasm32"))]
const AUTO_CHECK_PREF_FILE: &str = "client-update-auto-check.txt";
#[cfg(target_os = "macos")]
const EXPECTED_BUNDLE_ID: &str = "com.puppet-master.client";

pub fn client_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn client_git_rev() -> &'static str {
    env!("PM_GIT_REV")
}

pub fn client_build_version() -> &'static str {
    concat!(env!("CARGO_PKG_VERSION"), "+", env!("PM_GIT_REV"))
}

pub fn release_base_url() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(url) = std::env::var("PM_CLIENT_UPDATE_BASE_URL") {
        let trimmed = url.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    RELEASE_BASE_URL.to_owned()
}

pub const fn target_triple() -> &'static str {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "aarch64-apple-darwin"
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "x86_64-unknown-linux-gnu"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "aarch64-unknown-linux-gnu"
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64")
    )))]
    {
        "unsupported"
    }
}

pub fn is_valid_channel_name(name: &str) -> bool {
    let valid_chars = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    valid_chars && !matches!(name, STABLE_CHANNEL | "latest" | "channels")
}

pub fn normalize_channel(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == STABLE_CHANNEL {
        STABLE_CHANNEL.to_owned()
    } else if is_valid_channel_name(trimmed) {
        trimmed.to_owned()
    } else {
        STABLE_CHANNEL.to_owned()
    }
}

pub fn manifest_url(base_url: &str, channel: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if channel == STABLE_CHANNEL || !is_valid_channel_name(channel) {
        format!("{base}/client/latest.json")
    } else {
        format!("{base}/client/channels/{channel}.json")
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseNote {
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    pub notes: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClientArtifact {
    pub path: String,
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub dmg_path: Option<String>,
    #[serde(default)]
    pub dmg_sha256: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClientRelease {
    pub version: String,
    #[serde(default)]
    pub artifacts: BTreeMap<String, ClientArtifact>,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub promoted_from: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub recent_notes: Vec<ReleaseNote>,
}

impl ClientRelease {
    pub fn artifact_for_this_host(&self) -> Option<&ClientArtifact> {
        self.artifacts.get(target_triple())
    }

    pub fn dmg_url(&self, base_url: &str) -> Option<String> {
        let artifact = self.artifact_for_this_host()?;
        let dmg_path = artifact.dmg_path.as_deref()?;
        Some(format!(
            "{}/{}",
            base_url.trim_end_matches('/'),
            dmg_path.trim_start_matches('/')
        ))
    }

    pub fn notes_since(&self, current_version: &str) -> Vec<ReleaseNote> {
        let mut entries: Vec<ReleaseNote> = if !self.recent_notes.is_empty() {
            self.recent_notes
                .iter()
                .filter(|entry| {
                    !entry.notes.trim().is_empty() && is_upgrade(current_version, &entry.version)
                })
                .cloned()
                .collect()
        } else if let Some(notes) = self.notes.as_deref().filter(|text| !text.trim().is_empty()) {
            if is_upgrade(current_version, &self.version) {
                vec![ReleaseNote {
                    version: self.version.clone(),
                    published_at: self.published_at.clone(),
                    notes: notes.to_string(),
                }]
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        entries.sort_by(|a, b| Version::parse(&b.version).cmp(&Version::parse(&a.version)));
        entries
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum PreRelease {
    Numeric(u64),
    Alphanumeric(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Vec<PreRelease>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let release = text.split('+').next().unwrap_or(text);
        let (core, pre) = match release.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (release, None),
        };
        let mut it = core.split('.');
        let major = plain_number(it.next()?)?;
        let minor = plain_number(it.next()?)?;
        let patch = plain_number(it.next()?)?;
        if it.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Vec::new(),
            Some(pre) => pre
                .split('.')
                .map(|id| {
                    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                        return None;
                    }
                    Some(match plain_number(id) {
                        Some(n) => PreRelease::Numeric(n),
                        None if id.chars().all(|c| c.is_ascii_digit()) => return None,
                        None => PreRelease::Alphanumeric(id.to_owned()),
                    })
                })
                .collect::<Option<Vec<_>>>()?,
        };
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }
}

fn plain_number(text: &str) -> Option<u64> {
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if text.len() > 1 && text.starts_with('0') {
        return None;
    }
    text.parse().ok()
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let core =
            (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));
        if core != std::cmp::Ordering::Equal {
            return core;
        }
        match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => std::cmp::Ordering::Equal,
            (true, false) => std::cmp::Ordering::Greater,
            (false, true) => std::cmp::Ordering::Less,
            (false, false) => self.pre.cmp(&other.pre),
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

pub fn is_upgrade(current: &str, candidate: &str) -> bool {
    match (Version::parse(current), Version::parse(candidate)) {
        (Some(current), Some(candidate)) => candidate > current,
        _ => false,
    }
}

pub struct ParsedReleaseNote {
    pub version: String,
    pub published_at: Option<String>,
    pub content: markdown::Content,
}

impl ParsedReleaseNote {
    pub fn from_note(note: &ReleaseNote) -> Self {
        Self {
            version: note.version.clone(),
            published_at: note.published_at.clone(),
            content: markdown::Content::parse(&note.notes),
        }
    }
}

pub fn parse_controller_notes(build: &serde_json::Value) -> Vec<ParsedReleaseNote> {
    build
        .get("updateNotes")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let version = item.get("version")?.as_str()?.trim();
            let notes = item.get("notes")?.as_str()?.trim();
            if version.is_empty() || notes.is_empty() {
                return None;
            }
            let published_at = item
                .get("publishedAt")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            Some(ParsedReleaseNote {
                version: version.to_owned(),
                published_at,
                content: markdown::Content::parse(notes),
            })
        })
        .collect()
}

pub fn format_published_date(iso: Option<&str>) -> Option<String> {
    let iso = iso?.trim();
    if iso.is_empty() {
        return None;
    }
    let dt = chrono::DateTime::parse_from_rfc3339(iso).ok()?;
    Some(dt.format("%b %-d, %Y").to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installability {
    WritableAppBundle { app_path: PathBuf },
    Unavailable { location: String, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum InstallPhase {
    #[default]
    Idle,
    Downloading {
        downloaded: u64,
        total: Option<u64>,
    },
    Verifying,
    Installing,
    ReadyToRelaunch {
        app_path: PathBuf,
        backup_path: Option<PathBuf>,
        version: String,
    },
    Failed(String),
}

impl InstallPhase {
    pub fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Downloading { .. } | Self::Verifying | Self::Installing
        )
    }

    pub fn progress_percent(&self) -> Option<u8> {
        match self {
            Self::Downloading {
                downloaded,
                total: Some(total),
            } if *total > 0 => Some(((*downloaded).min(*total) * 100 / *total) as u8),
            Self::Verifying | Self::Installing | Self::ReadyToRelaunch { .. } => Some(100),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    CheckFinished {
        generation: u64,
        checked_at_unix_ms: i64,
        result: Result<ClientRelease, String>,
    },
    InstallProgress {
        generation: u64,
        downloaded: u64,
        total: Option<u64>,
    },
    InstallVerifying {
        generation: u64,
    },
    InstallSwapping {
        generation: u64,
    },
    InstallReady {
        generation: u64,
        app_path: PathBuf,
        backup_path: Option<PathBuf>,
        version: String,
    },
    InstallFailed {
        generation: u64,
        error: String,
    },
}

pub struct State {
    pub channel: String,
    pub auto_check: bool,
    pub checking: bool,
    pub checked_at_unix_ms: Option<i64>,
    pub last_check_error: Option<String>,
    pub latest: Option<ClientRelease>,
    pub parsed_notes: Vec<ParsedReleaseNote>,
    pub controller_notes: Vec<ParsedReleaseNote>,
    pub installability: Installability,
    pub phase: InstallPhase,
    pub check_generation: u64,
    pub install_generation: u64,
    #[cfg(not(target_arch = "wasm32"))]
    pub cancel_install: Option<tokio::sync::watch::Sender<bool>>,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    pub fn new() -> Self {
        Self {
            channel: load_saved_channel(),
            auto_check: load_auto_check(),
            checking: false,
            checked_at_unix_ms: None,
            last_check_error: None,
            latest: None,
            parsed_notes: Vec::new(),
            controller_notes: Vec::new(),
            installability: detect_installability(),
            phase: InstallPhase::Idle,
            check_generation: 0,
            install_generation: 0,
            #[cfg(not(target_arch = "wasm32"))]
            cancel_install: None,
        }
    }

    pub fn update_available(&self) -> Option<&ClientRelease> {
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let release = self.latest.as_ref()?;
            is_upgrade(client_build_version(), &release.version).then_some(release)
        }
    }

    pub fn sync_controller_notes(&mut self, build: &serde_json::Value) {
        self.controller_notes = parse_controller_notes(build);
    }

    pub fn apply_event(&mut self, event: Event) {
        match event {
            Event::CheckFinished {
                generation,
                checked_at_unix_ms,
                result,
            } => {
                if generation != self.check_generation {
                    return;
                }
                self.checking = false;
                match result {
                    Ok(release) => {
                        self.checked_at_unix_ms = Some(checked_at_unix_ms);
                        self.last_check_error = None;
                        self.parsed_notes = release
                            .notes_since(client_build_version())
                            .iter()
                            .map(ParsedReleaseNote::from_note)
                            .collect();
                        self.latest = Some(release);
                    }
                    Err(error) => {
                        self.last_check_error = Some(error);
                    }
                }
            }
            Event::InstallProgress {
                generation,
                downloaded,
                total,
            } => {
                if generation == self.install_generation {
                    self.phase = InstallPhase::Downloading { downloaded, total };
                }
            }
            Event::InstallVerifying { generation } => {
                if generation == self.install_generation {
                    self.phase = InstallPhase::Verifying;
                }
            }
            Event::InstallSwapping { generation } => {
                if generation == self.install_generation {
                    self.phase = InstallPhase::Installing;
                }
            }
            Event::InstallReady {
                generation,
                app_path,
                backup_path,
                version,
            } => {
                if generation == self.install_generation {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        self.cancel_install = None;
                    }
                    self.phase = InstallPhase::ReadyToRelaunch {
                        app_path,
                        backup_path,
                        version,
                    };
                }
            }
            Event::InstallFailed { generation, error } => {
                if generation == self.install_generation {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        self.cancel_install = None;
                    }
                    self.phase = InstallPhase::Failed(error);
                }
            }
        }
    }

    pub fn cancel(&mut self) {
        self.install_generation += 1;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(cancel) = self.cancel_install.take() {
            let _ = cancel.send(true);
        }
        self.phase = InstallPhase::Idle;
    }

    pub fn set_channel(&mut self, channel: &str) {
        let normalized = normalize_channel(channel);
        if self.channel == normalized {
            return;
        }
        self.channel = normalized.clone();
        save_channel(&normalized);
        self.latest = None;
        self.parsed_notes.clear();
        self.last_check_error = None;
        self.cancel();
    }

    pub fn set_auto_check(&mut self, enabled: bool) {
        if self.auto_check == enabled {
            return;
        }
        self.auto_check = enabled;
        save_auto_check(enabled);
        if !enabled {
            self.check_generation += 1;
            self.checking = false;
            self.latest = None;
            self.parsed_notes.clear();
            self.last_check_error = None;
            self.cancel();
        }
    }
}

pub fn load_auto_check() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::ui::local_preferences::read(AUTO_CHECK_PREF_FILE, "")
            .map(|raw| raw.trim() != "false")
            .unwrap_or(true)
    }
    #[cfg(target_arch = "wasm32")]
    {
        false
    }
}

pub fn save_auto_check(_enabled: bool) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::ui::local_preferences::write(
            AUTO_CHECK_PREF_FILE,
            "",
            if _enabled { "true" } else { "false" },
        );
    }
}

pub fn load_saved_channel() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::ui::local_preferences::read(CHANNEL_PREF_FILE, "")
            .map(|raw| normalize_channel(&raw))
            .unwrap_or_else(|| STABLE_CHANNEL.to_owned())
    }
    #[cfg(target_arch = "wasm32")]
    {
        STABLE_CHANNEL.to_owned()
    }
}

pub fn save_channel(_channel: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::ui::local_preferences::write(CHANNEL_PREF_FILE, "", _channel);
    }
}

pub fn detect_installability() -> Installability {
    #[cfg(target_os = "macos")]
    {
        match std::env::current_exe() {
            Ok(exe) => resolve_app_bundle_installability(&exe),
            Err(error) => Installability::Unavailable {
                location: "unknown".into(),
                reason: format!("Could not locate the running application: {error}"),
            },
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Installability::Unavailable {
            location: std::env::current_exe()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "browser".into()),
            reason: "In-app updates are currently published for the macOS desktop bundle.".into(),
        }
    }
}

/// Evaluates whether `exe` is running inside a writable macOS `.app` bundle
/// that can be replaced in place (rejecting dev builds, mounted DMGs, and
/// App Translocation).
pub fn resolve_app_bundle_installability(exe: &std::path::Path) -> Installability {
    let canonical = std::fs::canonicalize(exe).unwrap_or_else(|_| exe.to_path_buf());
    let location = canonical.display().to_string();

    if location.contains("/AppTranslocation/") {
        return Installability::Unavailable {
            location,
            reason: "This app is running from macOS App Translocation. Move Puppet Master.app to /Applications to update automatically.".into(),
        };
    }

    let Some(macos_dir) = canonical.parent() else {
        return Installability::Unavailable {
            location,
            reason: "Not running from a Puppet Master.app bundle.".into(),
        };
    };
    let Some(contents_dir) = macos_dir.parent() else {
        return Installability::Unavailable {
            location,
            reason: "Not running from a Puppet Master.app bundle.".into(),
        };
    };
    let Some(app_path) = contents_dir.parent() else {
        return Installability::Unavailable {
            location,
            reason: "Not running from a Puppet Master.app bundle.".into(),
        };
    };

    let is_bundle = macos_dir.file_name().and_then(|n| n.to_str()) == Some("MacOS")
        && contents_dir.file_name().and_then(|n| n.to_str()) == Some("Contents")
        && app_path.extension().and_then(|e| e.to_str()) == Some("app");
    if !is_bundle {
        return Installability::Unavailable {
            location,
            reason: "Running from a standalone binary rather than Puppet Master.app.".into(),
        };
    }

    let app_display = app_path.display().to_string();
    if app_display.starts_with("/Volumes/") {
        return Installability::Unavailable {
            location: app_display,
            reason: "Running from a mounted disk image. Move Puppet Master.app to /Applications to update automatically.".into(),
        };
    }

    let Some(parent) = app_path.parent() else {
        return Installability::Unavailable {
            location: app_display,
            reason: "Could not determine the install folder for Puppet Master.app.".into(),
        };
    };

    if !directory_is_writable(parent) {
        return Installability::Unavailable {
            location: app_display,
            reason: format!(
                "{} is not writable by your account. Download the disk image to install manually.",
                parent.display()
            ),
        };
    }

    Installability::WritableAppBundle {
        app_path: app_path.to_path_buf(),
    }
}

fn directory_is_writable(dir: &std::path::Path) -> bool {
    let probe = dir.join(format!(
        ".pm-client-write-probe-{}-{}",
        std::process::id(),
        rand::random::<u32>()
    ));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn verify_with(public_key_base64: &str, payload: &[u8], signature: &str) -> Result<(), String> {
    use base64::Engine as _;
    let key = base64::engine::general_purpose::STANDARD
        .decode(public_key_base64.trim())
        .map_err(|_| "compiled-in release key is not valid base64".to_owned())?;
    let sig = base64::engine::general_purpose::STANDARD
        .decode(signature.trim())
        .map_err(|_| "release signature is not valid base64".to_owned())?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(payload, &sig)
        .map_err(|_| "release signature does not match the release key".to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn verify_signature(payload: &[u8], signature: &str) -> Result<(), String> {
    if RELEASE_PUBLIC_KEY.trim() == KEY_UNSET {
        return Err("this build carries no release key, so updates are disabled".into());
    }
    verify_with(RELEASE_PUBLIC_KEY, payload, signature)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn verify_digest_hex(actual_hex: &str, expected: &str) -> Result<(), String> {
    if !actual_hex.eq_ignore_ascii_case(expected.trim()) {
        return Err(format!(
            "release digest is {actual_hex}, expected {}",
            expected.trim()
        ));
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn updates_enabled() -> bool {
    RELEASE_PUBLIC_KEY.trim() != KEY_UNSET && target_triple() != "unsupported"
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_client_release(channel: String) -> Result<ClientRelease, String> {
    if !updates_enabled() {
        return Err("client updates are not enabled on this build".into());
    }
    let client = reqwest::Client::builder()
        .user_agent(format!("pm-client/{}", client_build_version()))
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| format!("could not initialize HTTP client: {e}"))?;

    let url = manifest_url(&release_base_url(), &channel);
    let manifest = http_get_bytes(&client, &url).await?;
    let sig_bytes = http_get_bytes(&client, &format!("{url}.sig")).await?;
    let sig_text =
        String::from_utf8(sig_bytes).map_err(|_| "manifest signature is not UTF-8".to_owned())?;
    verify_signature(&manifest, &sig_text)?;
    serde_json::from_slice(&manifest).map_err(|e| format!("invalid client release manifest: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
async fn http_get_bytes(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("could not reach {url}: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("{url} returned {status}"));
    }
    resp.bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| format!("could not read {url}: {e}"))
}

/// Atomically replaces `target_app` with `staged_app`, keeping a sibling backup
/// that the relaunch helper deletes once the old process exits.
#[cfg(not(target_arch = "wasm32"))]
pub fn atomic_swap_bundle(
    target_app: &std::path::Path,
    staged_app: &std::path::Path,
    backup_app: &std::path::Path,
) -> Result<(), String> {
    if backup_app.exists() {
        let _ = std::fs::remove_dir_all(backup_app);
    }
    std::fs::rename(target_app, backup_app)
        .map_err(|e| format!("could not move current app aside: {e}"))?;
    if let Err(error) = std::fs::rename(staged_app, target_app) {
        let _ = std::fs::rename(backup_app, target_app);
        return Err(format!("could not move updated app into place: {error}"));
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn start_download_and_install(
    generation: u64,
    release: ClientRelease,
    target_app: PathBuf,
    mut cancel_rx: tokio::sync::watch::Receiver<bool>,
) -> iced::Task<Event> {
    use futures::SinkExt;

    let stream = iced::stream::channel(
        32,
        move |mut sender: futures::channel::mpsc::Sender<Event>| async move {
            let outcome = run_download_and_install(
                generation,
                &release,
                &target_app,
                &mut cancel_rx,
                &mut sender,
            )
            .await;
            if let Err(error) = outcome {
                if !*cancel_rx.borrow() {
                    let _ = sender
                        .send(Event::InstallFailed { generation, error })
                        .await;
                }
            }
        },
    );
    iced::Task::run(stream, std::convert::identity)
}

#[cfg(not(target_arch = "wasm32"))]
async fn run_download_and_install(
    generation: u64,
    release: &ClientRelease,
    target_app: &std::path::Path,
    cancel_rx: &mut tokio::sync::watch::Receiver<bool>,
    sender: &mut futures::channel::mpsc::Sender<Event>,
) -> Result<(), String> {
    use futures::SinkExt;
    use sha2::{Digest, Sha256};

    let artifact = release.artifact_for_this_host().ok_or_else(|| {
        format!(
            "release {} has no build for {}",
            release.version,
            target_triple()
        )
    })?;
    let base = release_base_url();
    let archive_url = format!(
        "{}/{}",
        base.trim_end_matches('/'),
        artifact.path.trim_start_matches('/')
    );
    let sig_url = format!("{archive_url}.sig");

    let parent = target_app
        .parent()
        .ok_or_else(|| "could not locate install directory".to_owned())?;
    let staging_dir = parent.join(format!(
        ".pm-client-update-{}-{generation}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&staging_dir);
    std::fs::create_dir_all(&staging_dir).map_err(|e| {
        format!(
            "could not create staging directory in {}: {e}",
            parent.display()
        )
    })?;

    struct StagingCleanup(PathBuf);
    impl Drop for StagingCleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = StagingCleanup(staging_dir.clone());

    let client = reqwest::Client::builder()
        .user_agent(format!("pm-client/{}", client_build_version()))
        .build()
        .map_err(|e| format!("could not initialize HTTP client: {e}"))?;

    let mut resp = client
        .get(&archive_url)
        .send()
        .await
        .map_err(|e| format!("could not reach {archive_url}: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("{archive_url} returned {status}"));
    }

    let total = resp.content_length().or(artifact.size_bytes);
    let _ = sender
        .send(Event::InstallProgress {
            generation,
            downloaded: 0,
            total,
        })
        .await;

    let mut archive_bytes = Vec::with_capacity(total.unwrap_or(0).min(128 * 1024 * 1024) as usize);
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_reported: u64 = 0;
    const REPORT_STEP_BYTES: u64 = 64 * 1024;

    loop {
        if *cancel_rx.borrow() {
            return Err("cancelled".into());
        }
        let next_chunk = tokio::select! {
            chunk = resp.chunk() => chunk,
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return Err("cancelled".into());
                }
                continue;
            }
        };
        match next_chunk.map_err(|e| format!("download interrupted: {e}"))? {
            Some(chunk) => {
                hasher.update(&chunk);
                archive_bytes.extend_from_slice(&chunk);
                downloaded += chunk.len() as u64;
                if downloaded - last_reported >= REPORT_STEP_BYTES {
                    last_reported = downloaded;
                    let _ = sender
                        .send(Event::InstallProgress {
                            generation,
                            downloaded,
                            total,
                        })
                        .await;
                }
            }
            None => break,
        }
    }

    let _ = sender
        .send(Event::InstallProgress {
            generation,
            downloaded,
            total: total.or(Some(downloaded)),
        })
        .await;

    let _ = sender.send(Event::InstallVerifying { generation }).await;

    let sig_bytes = http_get_bytes(&client, &sig_url).await?;
    let sig_text =
        String::from_utf8(sig_bytes).map_err(|_| "archive signature is not UTF-8".to_owned())?;
    verify_signature(&archive_bytes, &sig_text)?;
    let actual_digest = hex::encode(hasher.finalize());
    verify_digest_hex(&actual_digest, &artifact.sha256)?;

    let zip_path = staging_dir.join("update.zip");
    std::fs::write(&zip_path, &archive_bytes)
        .map_err(|e| format!("could not write downloaded archive: {e}"))?;
    drop(archive_bytes);

    let extract_dir = staging_dir.join("extracted");
    std::fs::create_dir_all(&extract_dir)
        .map_err(|e| format!("could not create extraction directory: {e}"))?;

    let staged_app = extract_and_verify_macos_bundle(&zip_path, &extract_dir, target_app)?;

    if *cancel_rx.borrow() {
        return Err("cancelled".into());
    }

    let _ = sender.send(Event::InstallSwapping { generation }).await;

    let backup_path = parent.join(format!(
        ".Puppet Master.previous-{}-{generation}.app",
        std::process::id()
    ));
    atomic_swap_bundle(target_app, &staged_app, &backup_path)?;

    let _ = sender
        .send(Event::InstallReady {
            generation,
            app_path: target_app.to_path_buf(),
            backup_path: Some(backup_path),
            version: release.version.clone(),
        })
        .await;
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn extract_and_verify_macos_bundle(
    zip_path: &std::path::Path,
    extract_dir: &std::path::Path,
    current_app: &std::path::Path,
) -> Result<PathBuf, String> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (zip_path, extract_dir, current_app);
        Err("macOS bundle installation is only supported on macOS".into())
    }
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;

        let status = Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(zip_path)
            .arg(extract_dir)
            .status()
            .map_err(|e| format!("could not run ditto: {e}"))?;
        if !status.success() {
            return Err("could not extract the downloaded app archive".into());
        }

        let staged_app = find_app_bundle(extract_dir)
            .ok_or_else(|| "downloaded archive did not contain an application bundle".to_owned())?;

        let verify = Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(&staged_app)
            .output()
            .map_err(|e| format!("could not run codesign: {e}"))?;
        if !verify.status.success() {
            let detail = String::from_utf8_lossy(&verify.stderr).trim().to_owned();
            return Err(format!(
                "downloaded app failed macOS signature check: {detail}"
            ));
        }

        let bundle_id = read_bundle_id(&staged_app)?;
        if bundle_id != EXPECTED_BUNDLE_ID {
            return Err(format!(
                "downloaded bundle identifier {bundle_id} does not match {EXPECTED_BUNDLE_ID}"
            ));
        }

        if let Some(current_team) = read_team_identifier(current_app) {
            let staged_team = read_team_identifier(&staged_app);
            if staged_team.as_deref() != Some(current_team.as_str()) {
                return Err(format!(
                    "downloaded app signing team ({}) does not match installed app ({current_team})",
                    staged_team.as_deref().unwrap_or("none")
                ));
            }
        }

        Ok(staged_app)
    }
}

#[cfg(target_os = "macos")]
fn find_app_bundle(dir: &std::path::Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && path.extension().and_then(|e| e.to_str()) == Some("app") {
            return Some(path);
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn read_bundle_id(app: &std::path::Path) -> Result<String, String> {
    let plist = app.join("Contents/Info.plist");
    let output = std::process::Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", "Print :CFBundleIdentifier"])
        .arg(&plist)
        .output()
        .map_err(|e| format!("could not read Info.plist: {e}"))?;
    if !output.status.success() {
        return Err("downloaded app is missing CFBundleIdentifier".into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[cfg(target_os = "macos")]
fn read_team_identifier(app: &std::path::Path) -> Option<String> {
    let output = std::process::Command::new("/usr/bin/codesign")
        .args(["-dvv"])
        .arg(app)
        .output()
        .ok()?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    stderr.lines().find_map(|line| {
        let value = line.strip_prefix("TeamIdentifier=")?.trim();
        (!value.is_empty() && value != "not set").then(|| value.to_owned())
    })
}

/// Spawns a detached helper that waits for this process to exit, cleans up the
/// previous bundle backup, and launches the updated `.app` via LaunchServices.
#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_relaunch_helper(
    app_path: &std::path::Path,
    backup_path: Option<&std::path::Path>,
) -> Result<(), String> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app_path, backup_path);
        Err("relaunch is only supported on macOS".into())
    }
    #[cfg(target_os = "macos")]
    {
        use std::process::{Command, Stdio};
        let pid = std::process::id().to_string();
        let backup = backup_path
            .map(|p| p.as_os_str().to_os_string())
            .unwrap_or_default();
        let script = r#"pid="$1"; app="$2"; backup="$3"
i=0
while kill -0 "$pid" 2>/dev/null && [ "$i" -lt 100 ]; do
  sleep 0.1
  i=$((i + 1))
done
if [ -n "$backup" ] && [ -e "$backup" ]; then
  rm -rf "$backup"
fi
open -n "$app""#;
        Command::new("/bin/sh")
            .args(["-c", script, "pm-relaunch", &pid])
            .arg(app_path)
            .arg(backup)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("could not spawn relaunch helper: {e}"))?;
        Ok(())
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const KIB: f64 = 1024.0;
    if bytes as f64 >= MIB {
        format!("{:.1} MB", bytes as f64 / MIB)
    } else if bytes as f64 >= KIB {
        format!("{:.0} KB", bytes as f64 / KIB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_ordering_matches_daemon_contract() {
        let ascending = [
            "0.1.0",
            "0.2.0-dev.1",
            "0.2.0-dev.2",
            "0.2.0-dev.10",
            "0.2.0",
            "0.2.1",
        ];
        for pair in ascending.windows(2) {
            assert!(is_upgrade(pair[0], pair[1]), "{} < {}", pair[0], pair[1]);
            assert!(!is_upgrade(pair[1], pair[0]), "{} > {}", pair[1], pair[0]);
        }
        assert!(!is_upgrade("0.2.0+abc1234", "0.2.0"));
        assert!(is_upgrade("0.1.0+abc1234", "0.2.0"));
    }

    #[test]
    fn channel_manifest_urls_isolate_client_namespace() {
        assert_eq!(
            manifest_url("https://dl.puppet-master.xyz", "stable"),
            "https://dl.puppet-master.xyz/client/latest.json"
        );
        assert_eq!(
            manifest_url("https://dl.puppet-master.xyz/", "dev"),
            "https://dl.puppet-master.xyz/client/channels/dev.json"
        );
        assert_eq!(normalize_channel("dev"), "dev");
        assert_eq!(normalize_channel("INVALID"), "stable");
    }

    #[test]
    fn notes_since_filters_and_sorts_multi_release_jumps() {
        let release: ClientRelease = serde_json::from_str(
            r#"{
                "version": "0.2.2",
                "publishedAt": "2026-12-14T18:00:00Z",
                "notes": "- Two",
                "recentNotes": [
                    {"version": "0.2.1", "notes": "- One"},
                    {"version": "0.2.2", "publishedAt": "2026-12-14T18:00:00Z", "notes": "- Two"},
                    {"version": "0.1.0", "notes": "- Installed"}
                ],
                "artifacts": {}
            }"#,
        )
        .unwrap();
        let notes = release.notes_since("0.1.0+deadbee");
        let versions: Vec<&str> = notes.iter().map(|n| n.version.as_str()).collect();
        assert_eq!(versions, vec!["0.2.2", "0.2.1"]);
    }

    #[test]
    fn resolve_app_bundle_detects_writable_bundle_dmg_and_translocation() {
        let dir = std::env::temp_dir().join(format!(
            "pm-client-bundle-test-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        let exe = dir.join("Puppet Master.app/Contents/MacOS/pm-client");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"bin").unwrap();

        let result = resolve_app_bundle_installability(&exe);
        assert_eq!(
            result,
            Installability::WritableAppBundle {
                app_path: std::fs::canonicalize(dir.join("Puppet Master.app")).unwrap()
            }
        );
        let _ = std::fs::remove_dir_all(&dir);

        let translocated = PathBuf::from(
            "/private/var/folders/xx/AppTranslocation/UUID/d/Puppet Master.app/Contents/MacOS/pm-client",
        );
        assert!(matches!(
            resolve_app_bundle_installability(&translocated),
            Installability::Unavailable { reason, .. } if reason.contains("App Translocation")
        ));

        let dmg =
            PathBuf::from("/Volumes/Puppet Master/Puppet Master.app/Contents/MacOS/pm-client");
        assert!(matches!(
            resolve_app_bundle_installability(&dmg),
            Installability::Unavailable { reason, .. } if reason.contains("disk image")
        ));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn release_signature_matches_publish_script_vector() {
        const PUBLIC_KEY: &str = "f1gyamoUyD4JqWRdHhWxI7q+DFq/F+GgBAz+SigODwI=";
        const SIGNATURE: &str =
            "WdijG5Gc2w8+Qljs0wFFijJ9soDDRHEt0RhTWcUhY7ikMTP72K+q8jFO5r3u9viKWo3RD1Twvx2eL3TpGtEdCg==";
        assert!(verify_with(PUBLIC_KEY, b"puppet-master release vector", SIGNATURE).is_ok());
        assert!(verify_with(PUBLIC_KEY, b"tampered", SIGNATURE).is_err());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn atomic_swap_replaces_bundle_and_rolls_back_on_error() {
        let dir = std::env::temp_dir().join(format!(
            "pm-client-swap-test-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        let current = dir.join("Puppet Master.app");
        let staged = dir.join("staged.app");
        let backup = dir.join(".backup.app");
        std::fs::create_dir_all(&current).unwrap();
        std::fs::write(current.join("ver"), b"0.1.0").unwrap();
        std::fs::create_dir_all(&staged).unwrap();
        std::fs::write(staged.join("ver"), b"0.2.0").unwrap();

        atomic_swap_bundle(&current, &staged, &backup).unwrap();
        assert_eq!(std::fs::read(current.join("ver")).unwrap(), b"0.2.0");
        assert_eq!(std::fs::read(backup.join("ver")).unwrap(), b"0.1.0");

        let missing = dir.join("does-not-exist.app");
        assert!(atomic_swap_bundle(&current, &missing, &backup).is_err());
        assert_eq!(
            std::fs::read(current.join("ver")).unwrap(),
            b"0.2.0",
            "failed swap must restore the previous app bundle"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
