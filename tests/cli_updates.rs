use std::{fs, process::Command};

#[test]
fn doctor_is_read_only_even_when_release_data_is_missing_or_stale() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let run = || {
        let output = Command::new(env!("CARGO_BIN_EXE_sonjoo"))
            .args(["self", "doctor"])
            .env("SONJOO_HOME", &home)
            .env("DO_NOT_TRACK", "1")
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        for local in [
            "Rust engine",
            "SQLite history",
            "Dashboard embedded",
            "Chromium",
            "rules across",
            "Agent skill",
            "sonjoo-audit",
        ] {
            assert!(text.contains(local), "{text}");
        }
        text
    };
    assert!(run().contains("Not checked"));
    assert!(!home.exists());
    fs::create_dir(&home).unwrap();
    let path = home.join("release-check.json");
    let stale = r#"{"release":{"checked":1,"stable":"1.0.0","withdrawn":[]}}"#;
    fs::write(&path, stale).unwrap();
    let result = run();
    assert!(result.contains("expired") && result.contains("1970-01-01"));
    assert!(result.contains("sonjoo self update --check"));
    assert_eq!(fs::read_to_string(&path).unwrap(), stale);
    fs::write(&path, "{").unwrap();
    assert!(run().contains("Not checked"));
    assert_eq!(fs::read_dir(&home).unwrap().count(), 1);
}

#[test]
fn release_check_requires_an_explicit_flag() {
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_sonjoo"))
        .args(["self", "update"])
        .env("SONJOO_HOME", dir.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--check"));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn project_overrides_do_not_change_the_global_preference_or_crawl_settings() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_sonjoo"))
            .arg("config")
            .args(args)
            .current_dir(dir.path())
            .env("SONJOO_HOME", &home)
            .output()
            .unwrap();
        assert!(output.status.success(), "{:?}", output.stderr);
        String::from_utf8(output.stdout).unwrap()
    };
    fs::write(
        dir.path().join("sonjoo.toml"),
        "[updates]\nenabled = false\n",
    )
    .unwrap();
    assert_eq!(run(&["updates.enabled"]).trim(), "true");
    run(&["updates.enabled", "false", "--global"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(home.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
    fs::write(
        dir.path().join("sonjoo.toml"),
        "[updates]\nenabled = true\n",
    )
    .unwrap();
    assert_eq!(run(&["updates.enabled"]).trim(), "false");
    let loaded = sonjoo::config::load_cli_config(dir.path(), &serde_json::json!({}), None).unwrap();
    assert!(loaded.config.get("updates").is_none());
}
