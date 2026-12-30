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
fn update_and_check_fail_closed_with_one_json_result_if_refresh_is_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    // An unusable cache prevents the request before any network access.
    let home = dir.path().join("file");
    fs::write(&home, "untouched").unwrap();
    for check in [true, false] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_sonjoo"));
        cmd.args(["self", "update", "--json"]);
        if check {
            cmd.arg("--check");
        }
        let output = cmd
            .env("SONJOO_HOME", &home)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["installedVersion"], env!("CARGO_PKG_VERSION"));
        assert_eq!(result["status"], "unavailable");
        assert_eq!(result["action"], "check");
        assert_eq!(fs::read_to_string(&home).unwrap(), "untouched");
    }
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
