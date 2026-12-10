//! Keeps the controller's login session between launches, so reopening the
//! app resumes it instead of asking for the password again. macOS stores it
//! in the login Keychain. Elsewhere, and in tests, it is a file only the user
//! can read.

const COOKIE: &str = "pm_session";
#[cfg(all(target_os = "macos", not(test)))]
const SERVICE: &str = "Puppet Master";
#[cfg(any(not(target_os = "macos"), test))]
const FILE: &str = "client-sessions.json";
#[cfg(all(unix, any(not(target_os = "macos"), test)))]
const PRIVATE_FILE_MODE: u32 = 0o600;

/// The key a session is stored under: one per controller and account.
pub fn account(address: &str, username: &str) -> String {
    let origin = crate::backend::controller_origin(address)
        .map(|url| url.as_str().trim_end_matches('/').to_owned())
        .unwrap_or_else(|_| address.trim().to_owned());
    format!("{}@{origin}", username.trim())
}

/// The session token in a `Cookie` header value, if it carries one.
pub fn token_from_cookies(header: &str) -> Option<String> {
    header.split(';').find_map(|pair| {
        let (name, value) = pair.trim().split_once('=')?;
        (name == COOKIE && !value.is_empty()).then(|| value.to_owned())
    })
}

/// The `Set-Cookie` string that puts a stored token back in a cookie jar.
pub fn cookie(token: &str) -> String {
    format!("{COOKIE}={token}; Path=/")
}

#[cfg(all(target_os = "macos", not(test)))]
pub fn load(address: &str, username: &str) -> Option<String> {
    let bytes =
        security_framework::passwords::get_generic_password(SERVICE, &account(address, username))
            .ok()?;
    String::from_utf8(bytes)
        .ok()
        .filter(|token| !token.is_empty())
}

#[cfg(all(target_os = "macos", not(test)))]
pub fn save(address: &str, username: &str, token: &str) {
    let _ = security_framework::passwords::set_generic_password(
        SERVICE,
        &account(address, username),
        token.as_bytes(),
    );
}

#[cfg(all(target_os = "macos", not(test)))]
pub fn clear(address: &str, username: &str) {
    let _ = security_framework::passwords::delete_generic_password(
        SERVICE,
        &account(address, username),
    );
}

#[cfg(any(not(target_os = "macos"), test))]
fn read_all() -> std::collections::BTreeMap<String, String> {
    super::local_preferences::path(FILE)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

#[cfg(any(not(target_os = "macos"), test))]
fn write_all(sessions: &std::collections::BTreeMap<String, String>) {
    use std::io::Write;
    let Some(path) = super::local_preferences::path(FILE) else {
        return;
    };
    let Some(parent) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let Ok(text) = serde_json::to_string(sessions) else {
        return;
    };
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(PRIVATE_FILE_MODE);
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(PRIVATE_FILE_MODE));
    }
    if let Ok(mut file) = options.open(&path) {
        let _ = file.write_all(text.as_bytes());
    }
}

#[cfg(any(not(target_os = "macos"), test))]
pub fn load(address: &str, username: &str) -> Option<String> {
    read_all()
        .remove(&account(address, username))
        .filter(|token| !token.is_empty())
}

#[cfg(any(not(target_os = "macos"), test))]
pub fn save(address: &str, username: &str, token: &str) {
    let mut sessions = read_all();
    sessions.insert(account(address, username), token.to_owned());
    write_all(&sessions);
}

#[cfg(any(not(target_os = "macos"), test))]
pub fn clear(address: &str, username: &str) {
    let mut sessions = read_all();
    if sessions.remove(&account(address, username)).is_some() {
        write_all(&sessions);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn tests_keep_sessions_out_of_the_users_keychain_and_profile() {
        let file = super::super::local_preferences::path(super::FILE).unwrap();
        assert!(file.starts_with(std::env::temp_dir()));
        let address = "http://127.0.0.1:47712";
        super::save(address, "isolated", "abc123");
        assert_eq!(super::load(address, "isolated").as_deref(), Some("abc123"));
        super::clear(address, "isolated");
        assert_eq!(super::load(address, "isolated"), None);
    }

    #[test]
    fn the_session_token_is_read_from_a_cookie_header() {
        assert_eq!(
            super::token_from_cookies("theme=dark; pm_session=abc123; other=1").as_deref(),
            Some("abc123")
        );
        assert_eq!(super::token_from_cookies("pm_session="), None);
        assert_eq!(super::token_from_cookies("theme=dark"), None);
        assert_eq!(super::cookie("abc123"), "pm_session=abc123; Path=/");
    }

    #[test]
    fn sessions_are_keyed_by_account_and_controller_origin() {
        assert_eq!(
            super::account("http://127.0.0.1:47710/", " parity "),
            super::account("http://127.0.0.1:47710", "parity")
        );
        assert_ne!(
            super::account("http://127.0.0.1:47710", "parity"),
            super::account("http://127.0.0.1:47711", "parity")
        );
    }
}
