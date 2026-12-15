use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=PM_GIT_REV");
    println!("cargo:rerun-if-env-changed=PM_RELEASE_PUBKEY");
    let rev = std::env::var("PM_GIT_REV")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            let output = Command::new("git")
                .args(["rev-parse", "--short", "HEAD"])
                .output()
                .ok()?;
            output
                .status
                .success()
                .then(|| String::from_utf8(output.stdout).ok())
                .flatten()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=PM_GIT_REV={rev}");
}
