use super::*;
use flate2::{Compression, write::GzEncoder};
use std::io::Write;

const COMMON: &str =
    "192.0.2.1 - user [10/Oct/2000:13:55:36 -0700] \"GET /item?token=SECRET HTTP/1.1\" 200 1024\n";
const COMBINED: &str = "example.org 2001:db8::1 - - [10/Oct/2000:22:30:00 +0200] \"HEAD /a HTTP/2.0\" 301 - \"https://example.org/private\" \"Test Bot\"\r\n";

fn gzip(data: &str) -> Vec<u8> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(data.as_bytes()).unwrap();
    enc.finish().unwrap()
}

fn run(project: &Project, files: &[PathBuf], opt: &Options) -> Result<Value> {
    project.import(files, opt, &AtomicBool::new(false), &|_| {})
}

#[test]
fn rotations_preserve_repeated_requests_and_skip_only_whole_files() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let p = Project::acquire(temp.path(), "test")?;
    let files = ["access.2.gz", "access.1", "access"].map(|n| temp.path().join(n));
    fs::write(&files[0], [gzip(COMMON), gzip(COMMON)].concat())?;
    fs::write(&files[1], COMMON.repeat(2))?;
    fs::write(&files[2], format!("{COMMON}{COMBINED}broken\n"))?;
    let opts = Options {
        max_events: 4,
        ..Default::default()
    };
    let result = run(&p, &files, &opts)?;
    assert_eq!(result["state"], "complete", "{result}");
    assert_eq!(result["events"], 4, "{result}");
    assert_eq!(result["sources"], 2);
    assert_eq!(result["malformed"], 1);
    assert_eq!(result["duplicateFiles"], 1);
    assert_eq!(result["possibleOverlaps"], 1);
    assert_eq!(result["missing"]["agent"], 3);
    assert_eq!(result["missing"]["bytes"], 1);
    assert_eq!(result["first"], "2000-10-10T20:30:00Z");
    assert_eq!(result["last"], "2000-10-10T20:55:36Z");
    assert_eq!(run(&p, &files, &opts)?["duplicateFiles"], 3);
    for secret in ["SECRET", "192.0.2.1", "Test Bot", "access.2", "/item"] {
        assert!(!result.to_string().contains(secret));
    }
    let db = Connection::open(&p.path)?;
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM events WHERE target='/item' AND zone='-0700' AND ip='192.0.2.1'",
            [],
            |r| r.get::<_, usize>(0)
        )?,
        3
    );
    assert_eq!(db.query_row("SELECT count(*) FROM events WHERE host='example.org' AND agent='Test Bot' AND status=301",[],|r|r.get::<_,usize>(0))?,1);
    drop(db);
    assert!(!fs::read(&p.path)?.windows(6).any(|s| s == b"SECRET"));
    let path = p.path.clone();
    p.delete()?;
    assert!(!path.exists() && files[0].exists());
    Ok(())
}

#[test]
fn custom_fields_time_units_and_escaped_quotes() {
    let format = parse::Format::new(
        "time,ip,target,status,seconds,bytes,agent",
        Some("site.org"),
    )
    .unwrap();
    let row = format
        .parse(r#"2026-01-02T03:04:05.321+03:30 ::1 /x?a=b 404 0.012345 0 "Test \"Agent\"""#)
        .unwrap();
    assert_eq!(
        (row.target, row.zone, row.micros, row.bytes, row.host),
        ("/x", "+03:30", Some(12345), Some(0), Some("site.org"))
    );
    assert_eq!(row.agent, Some(r#"Test \"Agent\""#));
    let format = parse::Format::new("time,request,micros", None).unwrap();
    let row=format.parse(r#"[10/Oct/2000:13:55:36 -0700] "GET https://example.org/item?key=secret HTTP/1.1" 991"#).unwrap();
    assert_eq!(
        (row.host, row.target, row.micros),
        (Some("example.org"), "/item", Some(991))
    );
    assert!(parse::Format::new("time,target,seconds,micros", None).is_err());
    assert!(parse::Format::new("time,target,ip,ip", None).is_err());
    assert!(format.parse("2026-01-02T00:00:00Z \"broken 10").is_none());
}

#[test]
fn file_boundary_recovery_after_limits_cancellation_and_damaged_gzip() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let files = ["first", "second"].map(|v| temp.path().join(v));
    fs::write(&files[0], COMMON)?;
    fs::write(&files[1], COMMON.repeat(2))?;
    let p = Project::acquire(temp.path(), "test")?;
    assert!(Project::acquire(temp.path(), "test").is_err());
    let opts = Options {
        max_events: 2,
        ..Default::default()
    };
    let report = run(&p, &files, &opts)?;
    assert_eq!(report["state"], "incomplete");
    assert_eq!(report["events"], 1);
    assert_eq!(report["stoppedAtFile"], 2);
    drop(p);
    let p = Project::acquire(temp.path(), "test")?;
    let opts = Options::default();
    let cancel = AtomicBool::new(false);
    let report = p.import(&files, &opts, &cancel, &|progress| {
        cancel.store(progress.file == 2, Ordering::Relaxed)
    })?;
    assert_eq!(report["state"], "cancelled");
    assert_eq!(p.status()?["events"], 1);
    let mut bytes = gzip(COMMON);
    bytes.pop();
    fs::write(&files[1], bytes)?;
    assert_eq!(run(&p, &files, &opts)?["state"], "incomplete");
    fs::write(&files[1], COMMON.repeat(2))?;
    let report = run(&p, &files, &opts)?;
    assert_eq!(report["state"], "complete");
    assert_eq!(report["duplicateFiles"], 1);
    assert_eq!(report["events"], 3);
    Ok(())
}

#[test]
fn bounds_decoding_database_and_malformed_lines() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let p = Project::acquire(temp.path(), "test")?;
    let file = temp.path().join("input");
    let paths = std::slice::from_ref(&file);
    fs::write(&file, gzip(&COMMON.repeat(20000)))?;
    let report = run(
        &p,
        paths,
        &Options {
            input_mib: 1,
            ..Default::default()
        },
    )?;
    assert_eq!(report["state"], "incomplete");
    assert_eq!(report["events"], 0);
    let report = run(
        &p,
        paths,
        &Options {
            storage_mib: 1,
            ..Default::default()
        },
    )?;
    assert_eq!(report["state"], "incomplete");
    assert_eq!(report["events"], 0);
    assert!(report["storageBytes"].as_u64().unwrap() <= MIB);
    fs::write(
        &file,
        [
            vec![b'a'; MAX_LINE * 3],
            b"\n\xff\n".to_vec(),
            COMMON.trim_end().as_bytes().to_vec(),
        ]
        .concat(),
    )?;
    let report = run(&p, paths, &Options::default())?;
    assert_eq!(report["malformed"], 2);
    assert_eq!(report["events"], 1);
    assert!(Project::acquire(temp.path(), "../x").is_err());
    Ok(())
}

#[test]
fn retry_wrong_mapping_and_explicitly_distinguish_identical_streams() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let p = Project::acquire(temp.path(), "test")?;
    let files = [temp.path().join("input")];
    fs::write(&files[0], "2026-03-01T04:05:06Z /home 000\n")?;
    let report = run(&p, &files, &Options::default())?;
    assert_eq!(report["state"], "incomplete");
    assert_eq!(p.status()?["uncommittedMalformed"], 1);
    let mut options = Options {
        fields: "time,target,status".into(),
        ..Default::default()
    };
    assert_eq!(run(&p, &files, &options)?["missing"]["status"], 1);
    options.host = Some("other.example".into());
    assert_eq!(run(&p, &files, &options)?["state"], "incomplete");
    options.stream = "second".into();
    assert_eq!(run(&p, &files, &options)?["events"], 2);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        assert_eq!(p.path.metadata()?.permissions().mode() & 0o777, 0o600);
        let link = temp.path().join("link");
        symlink(&files[0], &link)?;
        assert_eq!(run(&p, &[link], &options)?["state"], "incomplete");
    }
    Ok(())
}

fn report(project: &Project, query: Value) -> Result<Value> {
    project.crawlers(&serde_json::from_value(query)?, &AtomicBool::new(false))
}

#[test]
fn forwarded_addresses_require_a_trusted_peer_and_right_to_left_chain() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let p = Project::acquire(temp.path(), "test")?;
    let files = [temp.path().join("access.log")];
    fs::write(
        &files[0],
        concat!(
            "10.0.0.1 \"1.1.1.1, 66.249.64.5, 10.1.2.3\" 2026-01-02T12:00:00Z /a?secret=token 200 Googlebot/2.1\n",
            "8.8.8.8 66.249.64.5 2026-01-02T10:00:00Z /a 404 Googlebot/2.1\n",
            "10.0.0.1 \"1.1.1.1, invalid\" 2026-01-02T09:00:00Z /b 500 Googlebot/2.1\n",
            "10.0.0.1 - 2026-01-02T11:00:00Z /b - ClaudeBot\n"
        ),
    )?;
    let mut options = Options {
        fields: "ip,forwarded,time,target,status,agent".into(),
        trusted_proxies: vec!["10.0.0.0/8".parse()?],
        ..Default::default()
    };
    assert_eq!(run(&p, &files, &options)?["missing"]["ip"], 2);
    let summary = report(&p, json!({"bot":"googlebot"}))?;
    assert_eq!(summary["matched"], 3);
    let google = &summary["rows"][0];
    assert_eq!(google["first"], "2026-01-02T09:00:00Z");
    assert_eq!(google["last"], "2026-01-02T12:00:00Z");
    assert_eq!(google["outcomes"], json!({"200":1,"404":1,"500":1}));
    assert_eq!(
        google["addressSources"],
        json!({"peer":1,"trustedProxy":1,"unresolvedProxy":1})
    );
    assert_eq!(google["identities"]["unknown"], 3);
    let ips = report(&p, json!({"group":"ip"}))?;
    let detail = report(&p, json!({"group":"ip","reveal":true}))?;
    assert_eq!(detail["rows"].as_array().unwrap().len(), 3);
    for addr in ["66.249.64.5", "8.8.8.8"] {
        assert!(!ips.to_string().contains(addr));
        assert!(detail.to_string().contains(addr));
    }
    assert!(!detail.to_string().contains("1.1.1.1"));
    let client = detail["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["detail"] == "66.249.64.5")
        .unwrap()["key"]
        .clone();
    let urls = report(
        &p,
        json!({"client":client,"group":"url","identity":"unknown","status":200,"reveal":true}),
    )?;
    assert_eq!(urls["rows"][0]["detail"], "/a");
    assert_eq!(urls["matched"], 1);
    assert!(!urls.to_string().contains("secret"));
    options.trusted_proxies.clear();
    assert_eq!(run(&p, &files, &options)?["state"], "incomplete");
    options.trusted_proxies.push("0.0.0.0/0".parse()?);
    assert!(options.validate().is_err());
    Ok(())
}

#[test]
fn activity_paging_preserves_counts_and_keeps_paths_private() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let p = Project::acquire(temp.path(), "test")?;
    let files = [temp.path().join("input")];
    let lines = (0..63)
        .map(|i| COMMON.replace("/item", &format!("/secret-{i}")))
        .collect::<String>();
    fs::write(&files[0], lines.repeat(2))?;
    run(&p, &files, &Options::default())?;
    let a = report(&p, json!({"group":"url"}))?;
    let b = report(&p, json!({"group":"url","after":a["next"]}))?;
    assert_eq!(a["matched"], 126);
    assert_eq!(a["rows"].as_array().unwrap().len(), 50);
    assert_eq!(b["rows"].as_array().unwrap().len(), 13);
    assert!(b["next"].is_null());
    assert!(b["rows"][0]["key"].as_str() > a["next"].as_str());
    for page in [a, b] {
        assert!(!page.to_string().contains("/secret"));
        assert!(
            page["rows"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| r["events"] == 2)
        );
    }
    Ok(())
}
