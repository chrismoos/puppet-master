#[cfg(target_arch = "wasm32")]
pub use super::web_notifications::{chime, set_sound, sound_enabled};

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};

    const FILE: &str = "client-alert-sound";
    const KEY: &str = "pm.notify.sound";
    static PLAYING: AtomicBool = AtomicBool::new(false);

    fn enabled(value: Option<&str>) -> bool {
        value == Some("1")
    }

    pub fn sound_enabled() -> bool {
        enabled(super::super::local_preferences::read(FILE, KEY).as_deref())
    }

    pub fn set_sound(value: bool) {
        super::super::local_preferences::write(FILE, KEY, if value { "1" } else { "0" });
    }

    #[cfg(target_os = "macos")]
    fn player() -> Command {
        let mut command = Command::new("/usr/bin/afplay");
        command.arg("/System/Library/Sounds/Ping.aiff");
        command
    }

    #[cfg(target_os = "linux")]
    fn player() -> Command {
        let mut command = Command::new("canberra-gtk-play");
        command.args(["--id", "message-new-instant"]);
        command
    }

    pub fn chime() {
        if !sound_enabled() || PLAYING.swap(true, Ordering::AcqRel) {
            return;
        }
        if std::thread::Builder::new()
            .name("alert-sound".into())
            .spawn(|| {
                let _ = player()
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                PLAYING.store(false, Ordering::Release);
            })
            .is_err()
        {
            PLAYING.store(false, Ordering::Release);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn native_sound_is_opt_in() {
            assert!(!enabled(None));
            assert!(!enabled(Some("0")));
            assert!(!enabled(Some("invalid")));
            assert!(enabled(Some("1")));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::{chime, set_sound, sound_enabled};
