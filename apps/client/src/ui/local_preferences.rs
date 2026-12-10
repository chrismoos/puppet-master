#[cfg(not(target_arch = "wasm32"))]
pub(super) fn path(name: &str) -> Option<std::path::PathBuf> {
    use std::{env, path::PathBuf};
    let base = if cfg!(test) {
        env::temp_dir().join(format!("pm-client-test-{}", std::process::id()))
    } else if cfg!(target_os = "macos") {
        PathBuf::from(env::var_os("HOME")?).join("Library/Application Support")
    } else if cfg!(target_os = "windows") {
        PathBuf::from(env::var_os("APPDATA")?)
    } else if let Some(config) = env::var_os("XDG_CONFIG_HOME").filter(|path| !path.is_empty()) {
        PathBuf::from(config)
    } else {
        PathBuf::from(env::var_os("HOME")?).join(".config")
    };
    Some(base.join("puppet-master").join(name))
}

#[cfg(not(target_arch = "wasm32"))]
mod disk {
    use std::{
        collections::HashMap,
        path::PathBuf,
        sync::{mpsc, Mutex, MutexGuard, OnceLock},
    };

    enum Job {
        Write(PathBuf, String),
        Flush(mpsc::SyncSender<()>),
    }

    struct Writer {
        /// The value each file holds once queued writes finish, so a read
        /// never sees an older one and an unchanged value is not queued.
        latest: HashMap<PathBuf, String>,
        jobs: mpsc::Sender<Job>,
    }

    fn writer() -> MutexGuard<'static, Writer> {
        static WRITER: OnceLock<Mutex<Writer>> = OnceLock::new();
        WRITER
            .get_or_init(|| {
                let (jobs, queue) = mpsc::channel();
                std::thread::Builder::new()
                    .name("preferences-writer".into())
                    .spawn(move || run(queue))
                    .expect("spawn the preferences writer");
                Mutex::new(Writer {
                    latest: HashMap::new(),
                    jobs,
                })
            })
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Opening a file on macOS can block for seconds, so writes run here
    /// rather than on the thread that draws the window.
    fn run(queue: mpsc::Receiver<Job>) {
        for job in queue {
            match job {
                Job::Write(path, value) => {
                    let stored = path
                        .parent()
                        .is_some_and(|parent| std::fs::create_dir_all(parent).is_ok())
                        && std::fs::write(&path, &value).is_ok();
                    if !stored {
                        let mut writer = writer();
                        if writer.latest.get(&path) == Some(&value) {
                            writer.latest.remove(&path);
                        }
                    }
                }
                Job::Flush(done) => {
                    let _ = done.send(());
                }
            }
        }
    }

    pub fn write(path: PathBuf, value: &str) {
        let mut writer = writer();
        if writer.latest.get(&path).is_some_and(|last| last == value) {
            return;
        }
        writer.latest.insert(path.clone(), value.to_owned());
        let _ = writer.jobs.send(Job::Write(path, value.to_owned()));
    }

    pub fn read(path: PathBuf) -> Option<String> {
        if let Some(value) = writer().latest.get(&path) {
            return Some(value.clone());
        }
        std::fs::read_to_string(path).ok()
    }

    pub fn flush() {
        let (done, finished) = mpsc::sync_channel(1);
        let sent = writer().jobs.send(Job::Flush(done)).is_ok();
        if sent {
            let _ = finished.recv();
        }
    }

    #[cfg(test)]
    pub fn queued(path: &std::path::Path) -> Option<String> {
        writer().latest.get(path).cloned()
    }
}

/// Waits for queued writes to reach the disk, which the app does before it exits.
pub fn flush() {
    #[cfg(not(target_arch = "wasm32"))]
    disk::flush();
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

pub fn read(_file: &str, _key: &str) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    return disk::read(path(_file)?);
    #[cfg(target_arch = "wasm32")]
    storage()?.get_item(_key).ok().flatten()
}

pub fn write(_file: &str, _key: &str, value: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = path(_file) {
        disk::write(path, value);
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(storage) = storage() {
        let _ = storage.set_item(_key, value);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::{disk, flush};

    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "pm-local-preferences-{name}-{}",
            std::process::id()
        ))
    }

    #[test]
    fn an_unchanged_value_skips_the_disk_and_a_changed_one_writes() {
        let dir = scratch("dir");
        let path = dir.join("value.json");
        disk::write(path.clone(), "dark");
        flush();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "dark");

        std::fs::write(&path, "edited elsewhere").unwrap();
        disk::write(path.clone(), "dark");
        flush();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "edited elsewhere");

        disk::write(path.clone(), "light");
        flush();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "light");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_read_sees_a_write_still_queued() {
        let dir = scratch("queued");
        let path = dir.join("value.json");
        disk::write(path.clone(), "first");
        disk::write(path.clone(), "second");
        assert_eq!(disk::read(path.clone()).as_deref(), Some("second"));
        flush();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_write_is_retried() {
        let blocker = scratch("file");
        std::fs::write(&blocker, "").unwrap();
        let path = blocker.join("value.json");
        disk::write(path.clone(), "dark");
        flush();
        assert!(disk::queued(&path).is_none());
        std::fs::remove_file(blocker).unwrap();
    }
}
