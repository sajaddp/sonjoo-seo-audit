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
    let ranked = report(&p, json!({"group":"url","sort":"most"}))?;
    let rest = report(
        &p,
        json!({"group":"url","sort":"most","after":ranked["next"]}),
    )?;
    assert_eq!(ranked["rows"], a["rows"]);
    assert_eq!(rest["rows"], b["rows"]);
    let typo = report(&p, json!({"client":"192.0.2.1","url":"/secret"}))?;
    assert_eq!(typo["matched"], 0);
    assert!(!typo.to_string().contains("192.0.2.1") && !typo.to_string().contains("/secret"));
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

#[test]
fn log_analytics_keep_time_sources_and_request_evidence_separate() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = Project::acquire(dir.path(), "events")?;
    let files = ["a.log", "b.gz"].map(|s| dir.path().join(s));
    fs::write(
        &files[0],
        concat!(
            "2026-03-01T02:30:00+03:30 /news/a?x=SECRET Googlebot 301 /new?token=SECRET 0 0\n",
            "invalid\n",
            "2026-03-01T01:00:00Z /news/a?x=SECRET Googlebot 307 https://site.test/path#SECRET 1048576 1.5\n",
            "2026-03-01T01:10:00Z /news/a?x=2 Googlebot 404 /not-a-redirect - -\n",
        ),
    )?;
    fs::write(
        &files[1],
        gzip(concat!(
            "2026-03-03T00:00:00Z /news/b GPTBot 503 - 12 0.000123\n",
            "2026-03-03T01:00:00Z /other/c - 304 - - -\n",
            "2026-03-04T00:00:00Z /other/c Googlebot - - 0 -\n",
        )),
    )?;
    let options = Options {
        fields: "time,target,agent,status,location,bytes,seconds".into(),
        ..Default::default()
    };
    assert_eq!(run(&p, &files, &options)?["events"], 6);
    let r = report(
        &p,
        json!({"group":"day","from":"2026-02-28T00:00:00Z","until":"2026-03-04T00:00:00Z"}),
    )?;
    let summary = &r["overview"];
    assert_eq!(summary["events"], 5);
    assert_eq!(summary["botEvents"], 4);
    assert_eq!(summary["distinctPaths"], 3);
    assert_eq!(summary["distinctUrls"], 4);
    assert_eq!(summary["sources"], 2);
    assert_eq!(summary["crawlers"]["Googlebot"], 3);
    assert_eq!(summary["daysWithoutObservations"], 1);
    assert_eq!(
        summary["firstMissingRanges"],
        json!([{"first":"2026-03-02","last":"2026-03-02"}])
    );
    assert_eq!(r["rows"][0]["key"], "2026-02-28");
    assert_eq!(r["rows"][1]["distinctUrls"], 2);
    assert_eq!(r["rows"][1]["distinctPaths"], 1);
    assert_eq!(r["rows"][2]["clientErrors"], 0);
    assert_eq!(r["rows"][2]["serverErrors"], 1);
    assert_eq!(r["rows"][2]["temporaryRedirects"], 0);
    let ranked = report(
        &p,
        json!({"group":"directory","sort":"most","botsOnly":true,"reveal":true}),
    )?;
    assert_eq!(ranked["rows"][0]["detail"], "/news/");
    assert_eq!(ranked["rows"][0]["events"], 4);
    let urls = report(&p, json!({"group":"url","sort":"bytes","source":1}))?;
    let a = &urls["rows"][0];
    assert_eq!(a["repeatedRequests"], 1);
    assert_eq!(a["parameterVariants"], 2);
    assert_eq!(a["permanentRedirects"], 1);
    assert_eq!(a["temporaryRedirects"], 1);
    assert_eq!(a["clientErrors"], 1);
    assert_eq!(
        a["bytes"],
        json!({"samples":2,"min":0,"max":1048576,"average":524288.0,"atOrAbove":1})
    );
    assert_eq!(a["durationUs"]["average"], 750000.0);
    assert_eq!(a["durationUs"]["atOrAbove"], 1);
    let events = report(&p, json!({"group":"url","requestsFor":a["key"]}))?;
    assert_eq!(events["matched"], 3);
    let rows = &events["rows"];
    assert_eq!(rows[1]["source"], 1);
    assert_eq!(rows[1]["line"], 3);
    assert_eq!(rows[0]["offset"], "+03:30");
    assert_eq!(rows[0]["variant"], rows[1]["variant"]);
    assert_ne!(rows[0]["variant"], rows[2]["variant"]);
    assert!(rows[0]["destination"].is_string());
    assert!(rows[2].get("destination").is_none());
    assert_eq!(rows[2]["bytes"]["samples"], 0);
    assert!(rows[2]["durationUs"]["average"].is_null());
    for v in ["SECRET", "/news", "/new", "site.test", "a.log"] {
        assert!(!events.to_string().contains(v));
    }
    let redirect = report(
        &p,
        json!({"group":"event","outcome":"temporary","reveal":true}),
    )?;
    assert_eq!(
        redirect["rows"][0]["destinationDetail"],
        "https://site.test/path"
    );
    assert!(!redirect.to_string().contains("SECRET"));
    let compared = report(
        &p,
        json!({"url":a["key"],"variant":rows[0]["variant"],"observation":"audit",
        "observedAt":"2026-04-04T01:00:00+01:00","observedStatus":200,"noindex":true}),
    )?;
    assert_eq!(compared["matched"], 2);
    assert_eq!(compared["observation"]["differentStatus"], 2);
    assert_eq!(compared["observation"]["sameStatus"], 0);
    assert_eq!(compared["observation"]["at"], "2026-04-04T00:00:00Z");
    assert_eq!(compared["overview"]["last"], "2026-03-01T01:00:00Z");
    assert_eq!(
        report(&p, json!({"group":"source","source":2}))?["rows"][0]["timeField"],
        "seconds"
    );
    assert_eq!(
        report(&p, json!({"group":"hour","outcome":"missing"}))?["rows"][0]["key"],
        "2026-03-04T00:00Z"
    );
    assert_eq!(
        report(&p, json!({"group":"status","sort":"least","status":503}))?["rows"][0]["key"],
        "503"
    );
    assert!(!fs::read(&p.path)?.windows(6).any(|s| s == b"SECRET"));
    for invalid in [
        json!({"from":"2026-03-04"}),
        json!({"from":"2026-03-02T00:00:00Z","until":"2026-03-01T00:00:00Z"}),
        json!({"observation":"browser"}),
        json!({"variant":"plain"}),
        json!({"source":0}),
    ] {
        assert!(report(&p, invalid).is_err());
    }
    Ok(())
}

#[test]
fn log_analytics_preserve_unknown_coverage_and_cancel_scans() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = Project::acquire(dir.path(), "site")?;
    let files = [dir.path().join("input")];
    fs::write(&files[0], COMMON)?;
    run(&p, &files, &Options::default())?;
    Connection::open(&p.path)?.execute_batch(
        "ALTER TABLE events DROP COLUMN location; ALTER TABLE events DROP COLUMN variant;",
    )?;
    let r = report(&p, json!({}))?;
    assert_eq!(r["overview"]["unknownVariants"], 1);
    assert!(r["overview"]["distinctUrls"].is_null());
    let empty = report(
        &p,
        json!({"botsOnly":true,"from":"2026-01-01T00:00:00Z","until":"2026-01-03T00:00:00Z"}),
    )?;
    assert_eq!(empty["overview"]["daysWithoutObservations"], 2);
    assert!(empty["rows"].as_array().unwrap().is_empty());
    assert!(
        p.crawlers(&Default::default(), &AtomicBool::new(true))
            .is_err()
    );
    Ok(())
}

fn coverage(p: &Project, query: Value) -> Result<Value> {
    p.coverage(&serde_json::from_value(query)?, &AtomicBool::new(false))
}

#[test]
fn log_coverage_preserves_audits_and_counts_only_unambiguous_variants() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = crate::storage::Store::at(dir.path().join("audits.db"))?;
    let saved=store.save(&json!({
        "url":"https://example.test/","timestamp":crate::engine::now(),"overallScore":65,
        "crawledPages":3,"categoryResults":[],"run":{},
        "extras":{"crawlIndex":{"scope":{"mode":"linked","entry":"https://example.test/"},"links":[],"rows":[
            {"url":"https://example.test/a?token=SECRET","status":200,"inlinkCount":0,
                "indexability":"indexable","sources":["sitemap"],"orphanCandidate":true},
            {"url":"https://example.test/other","status":200,"inlinkCount":2,"indexability":"noindex"},
            {"url":"https://example.test/b","status":200,"inlinkCount":2,"indexability":"indexable"}
        ]}}
    }),"cli")?;
    let original = store.raw(&saved)?;
    let p = Project::acquire(&dir.path().join("logs"), "site")?;
    let paths = [dir.path().join("access.log")];
    fs::write(
        &paths[0],
        concat!(
            "2026-03-01T10:00:00Z /other Googlebot\n",
            "2026-03-02T10:00:00Z /a?token=SECRET Googlebot\n",
            "2026-03-02T12:00:00Z /a?token=SECRET Googlebot\n",
            "2026-03-02T14:00:00Z /a?token=different Googlebot\n",
            "2026-03-02T16:00:00Z /b Googlebot\n",
            "2026-03-02T18:00:00Z /other bingbot\n"
        ),
    )?;
    run(
        &p,
        &paths,
        &Options {
            fields: "time,target,agent".into(),
            host: Some("example.test".into()),
            ..Default::default()
        },
    )?;
    let add = |value| p.dataset(serde_json::from_value(value)?, &AtomicBool::new(false));
    add(json!({"name":"crawl","audit":saved}))?;
    let csv = dir.path().join("links.csv");
    fs::write(
        &csv,
        concat!(
            "links,URL,note\n",
            "7,https://EXAMPLE.test:443/a?token=SECRET#part,private\n",
            "7,https://example.test/a?token=SECRET,private\n",
            "1,http://example.test/b,x\n",
            "2,https://other.test/x,y\n",
            "4,bad,z\n"
        ),
    )?;
    let data = json!({"name":"links","date":"2026-03-01","file":csv,"csv":true});
    let meta = add(data.clone())?;
    assert_eq!(meta["dataset"]["invalid"], 1);
    assert_eq!(meta["dataset"]["duplicates"], 1);
    assert!(add(data).is_err());
    let mut query = json!({"dataset":"crawl","compare":"links","bot":"Googlebot",
        "from":"2026-03-02T00:00:00Z","until":"2026-03-03T00:00:00Z",
        "previousFrom":"2026-03-01T00:00:00Z","previousUntil":"2026-03-02T00:00:00Z"});
    let report = coverage(&p, query.clone())?;
    assert_eq!(
        report["counts"],
        json!({"observed":1,"unobserved":2,"log-only":1,"ambiguous":1})
    );
    for raw in ["example.test", "SECRET", "private", "other.test"] {
        assert!(!report.to_string().contains(raw));
    }
    query["filter"] = json!("orphan");
    query["reveal"] = json!(true);
    let joined = coverage(&p, query.clone())?;
    assert_eq!(joined["rows"].as_array().unwrap().len(), 1);
    let row = &joined["rows"][0];
    assert_eq!(row["events"], 2);
    assert_eq!(row["primary"]["audit"]["inlinks"], 0);
    assert_eq!(row["detail"]["comparison"]["links"], "7");
    assert!(!joined.to_string().contains("SECRET"));
    query["filter"] = json!("removed");
    let previous = coverage(&p, query.clone())?;
    assert_eq!(previous["rows"][0]["previous"], 1);
    assert_eq!(
        previous["rows"][0]["primary"]["audit"]["indexability"],
        "noindex"
    );
    query["filter"] = json!("log-only");
    assert_eq!(coverage(&p, query)?["rows"][0]["orphanCandidate"], false);
    assert_eq!(store.raw(&saved)?, original);
    p.remove_dataset("links")?;
    assert_eq!(p.status()?["datasets"].as_array().unwrap().len(), 1);
    p.delete()?;
    assert_eq!(store.raw(&saved)?, original);
    Ok(())
}

#[test]
fn coverage_paging_unresolved_hosts_and_atomic_dataset_errors() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = Project::acquire(dir.path(), "site")?;
    let paths = [dir.path().join("access")];
    fs::write(&paths[0], COMMON)?;
    run(&p, &paths, &Options::default())?;
    let path = dir.path().join("list");
    let input =
        || serde_json::from_value(json!({"name":"list","file":path,"date":"2026-02-28"})).unwrap();
    fs::write(&path, "bad\n")?;
    assert!(p.dataset(input(), &AtomicBool::new(false)).is_err());
    fs::write(
        &path,
        (0..56)
            .map(|i| format!("https://example.test/{i}\n"))
            .collect::<String>(),
    )?;
    assert!(p.dataset(input(), &AtomicBool::new(true)).is_err());
    assert_eq!(p.status()?["datasets"], json!([]));
    p.dataset(input(), &AtomicBool::new(false))?;
    let first = coverage(&p, json!({"dataset":"list"}))?;
    assert_eq!(first["counts"]["unresolved"], 1);
    assert_eq!(first["rows"].as_array().unwrap().len(), 50);
    let last = coverage(&p, json!({"dataset":"list","after":first["next"]}))?;
    assert_eq!(last["rows"].as_array().unwrap().len(), 7);
    assert!(last["next"].is_null());
    assert!(
        coverage(
            &p,
            json!({"dataset":"list","previousUntil":"2026-02-28T00:00Z"})
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn log_subcommands_have_distinct_arguments() {
    use clap::Subcommand;
    Command::augment_subcommands(clap::Command::new("logs")).debug_assert();
}

#[test]
fn dataset_writes_respect_the_import_budget_and_rollback_on_full() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = Project::acquire(dir.path(), "site")?;
    let files = [dir.path().join("input")];
    fs::write(&files[0], COMMON)?;
    let mut options = Options {
        storage_mib: 1,
        ..Default::default()
    };
    run(&p, &files, &options)?;
    let file = dir.path().join("list");
    let prefix = "a".repeat(1050);
    fs::write(
        &file,
        (0..900)
            .map(|i| format!("https://example.test/{prefix}/{i}\n"))
            .collect::<String>(),
    )?;
    let add = || {
        p.dataset(
            serde_json::from_value(json!({"name":"urls","file":file,"date":"2026-03-01"}))?,
            &AtomicBool::new(false),
        )
    };
    let err = add().unwrap_err();
    assert_eq!(
        err.downcast_ref::<rusqlite::Error>()
            .and_then(|e| e.sqlite_error_code()),
        Some(rusqlite::ErrorCode::DiskFull)
    );
    let status = p.status()?;
    assert_eq!(status["datasets"], json!([]));
    assert_eq!(status["events"], 1);
    assert!(p.path.metadata()?.len() <= MIB);
    options.storage_mib = 8;
    assert_eq!(run(&p, &files, &options)?["duplicateFiles"], 1);
    assert_eq!(add()?["dataset"]["urls"], 900);
    Ok(())
}

#[test]
fn matching_normalizes_hosts_and_rejects_misleading_filters_and_offsets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = Project::acquire(dir.path(), "site")?;
    let files = [dir.path().join("input")];
    fs::write(
        &files[0],
        concat!(
            "2026-03-01T10:00:00Z EXAMPLE.test /A?k=X Googlebot\n",
            "2026-03-01T10:00:00Z example.test /A?k=X Googlebot\n",
            "2026-03-01T10:00:00Z example.test /a?k=x Googlebot\n",
            "2026-03-01T10:00:00Z[private=SECRET] example.test /A?k=X Googlebot\n",
        ),
    )?;
    let options = Options {
        fields: "time,host,target,agent".into(),
        ..Default::default()
    };
    assert_eq!(run(&p, &files, &options)?["malformed"], 1);
    let list = dir.path().join("urls");
    fs::write(&list, "https://Example.test/A?k=X\n")?;
    p.dataset(
        serde_json::from_value(json!({"name":"urls","file":list,"date":"2026-03-01"}))?,
        &AtomicBool::new(false),
    )?;
    let result = coverage(
        &p,
        json!({"dataset":"urls","bot":"googlebot","filter":"observed"}),
    )?;
    assert_eq!(result["scope"]["bot"], "Googlebot");
    assert_eq!(result["counts"], json!({"observed":1,"log-only":1}));
    assert_eq!(result["rows"][0]["events"], 2);
    assert_eq!(report(&p, json!({}))?["overview"]["distinctUrls"], 2);
    for mut filter in [
        json!({"bot":"Googlebot/2.1"}),
        json!({"bot":"Unknown","botsOnly":true}),
        json!({"source":2}),
        json!({"from":"2026-03-01T01:00Z[private=SECRET]"}),
    ] {
        assert!(report(&p, filter.clone()).is_err());
        filter["dataset"] = json!("urls");
        assert!(coverage(&p, filter).is_err());
    }
    Connection::open(&p.path)?.execute(
        "UPDATE events SET zone='Z[private=SECRET]' WHERE line=1",
        [],
    )?;
    let events = report(&p, json!({"group":"event"}))?;
    assert!(!events.to_string().contains("SECRET"));
    assert_eq!(events["rows"][1]["offset"], "Z");
    Ok(())
}

#[test]
fn coverage_checks_trusted_clients_before_either_period() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = Project::acquire(dir.path(), "identity")?;
    let file = dir.path().join("requests");
    fs::write(
        &file,
        "2026-03-01T10:00Z /a Googlebot 10.1.1.1 66.249.64.5\n2026-02-01T10:00Z /b Googlebot 10.1.1.1 8.8.8.8\n",
    )?;
    run(
        &p,
        &[file],
        &Options {
            fields: "time,target,agent,ip,forwarded".into(),
            trusted_proxies: vec!["10.0.0.0/8".parse()?],
            host: Some("example.test".into()),
            ..Default::default()
        },
    )?;
    let list = dir.path().join("urls");
    fs::write(&list, "https://example.test/a\nhttps://example.test/b")?;
    p.dataset(
        serde_json::from_value(json!({"file":list,"name":"list","date":"2026-03-02"}))?,
        &AtomicBool::new(false),
    )?;
    let mut q = json!({"dataset":"list","identity":"verified","from":"2026-03-01T00:00Z","until":"2026-04-01T00:00Z","previousFrom":"2026-02-01T00:00Z","previousUntil":"2026-03-01T00:00Z"});
    assert_eq!(coverage(&p, q.clone())?["counts"]["unobserved"], 2);
    fs::write(dir.path().join("common-crawlers.json"),json!({"source":"https://developers.google.com/static/crawling/ipranges/common-crawlers.json","published":"2026-01-01","fetched":jiff::Timestamp::now().as_second(),"ranges":["66.249.64.0/27"]}).to_string())?;
    for (state, n) in [("verified", 1), ("contradicted", 0)] {
        q["identity"] = json!(state);
        let r = coverage(&p, q.clone())?;
        assert_eq!(r["verification"]["feeds"][0]["state"], "cached");
        let sum = |k: &str| {
            r["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row[k].as_u64().unwrap())
                .sum::<u64>()
        };
        assert_eq!(sum("events"), n);
        assert_eq!(
            sum("events") + sum("previous"),
            report(&p, json!({"identity":state}))?["matched"]
        );
    }
    Ok(())
}

#[test]
fn ordered_overlap_is_reversible_and_stream_local() -> Result<()> {
    let d = tempfile::tempdir()?;
    let p = Project::acquire(d.path(), "boundary")?;
    let a = d.path().join("first");
    let b = d.path().join("second");
    fs::write(&a, format!("{COMMON}{COMMON}{COMBINED}"))?;
    fs::write(&b, gzip(&format!("{COMMON}{COMBINED}{COMMON}{COMMON}")))?;
    let o = Options::default();
    let r = run(&p, &[a, b.clone()], &o)?;
    assert_eq!(r["counting"]["rotations"][0]["boundary"], 2);
    for _ in 0..2 {
        assert_eq!(p.overlap(2, true)?["counting"]["adjusted"], 5);
    }
    assert_eq!(run(&p, std::slice::from_ref(&b), &o)?["duplicateFiles"], 1);
    assert_eq!(report(&p, json!({}))?["matched"], 5);
    assert_eq!(p.overlap(2, false)?["counting"]["adjusted"], 7);
    assert_eq!(
        run(
            &p,
            &[b],
            &Options {
                stream: "other".into(),
                ..o
            }
        )?["counting"]["adjusted"],
        11
    );
    assert!(p.overlap(3, true).is_err());
    Ok(())
}

#[test]
fn status_history_uses_exact_variants_and_recorded_observations() -> Result<()> {
    let d = tempfile::tempdir()?;
    let p = Project::acquire(d.path(), "responses")?;
    let f = d.path().join("log");
    fs::write(
        &f,
        "2026-03-02T00:00Z /p?k=1 403 0\n2026-03-01T00:00Z /p?k=1 200 11\n2026-03-02T00:00Z /p?k=1 200 -\n2026-03-03T00:00Z /p?k=1 - -\n2026-03-01T00:00Z /p?k=2 404 -\n",
    )?;
    run(
        &p,
        &[f],
        &Options {
            fields: "time,target,status,bytes".into(),
            ..Default::default()
        },
    )?;
    let r = report(
        &p,
        json!({"group":"variant","sort":"most","until":"2026-03-06T00:00Z"}),
    )?;
    let a = &r["rows"][0];
    assert_eq!(a["latestStatus"], 200);
    assert_eq!(a["latestStatusAt"], "2026-03-02T00:00:00Z");
    assert_eq!(a["daysSinceLastCrawl"], 2);
    assert_eq!(a["inconsistent"], true);
    assert_eq!(a["totalBytes"], 11);
    assert_eq!(a["bytes"]["samples"], 2);
    assert!(r["rows"][1]["totalBytes"].is_null());
    assert_eq!(r["rows"][1]["inconsistent"], false);
    assert_eq!(
        report(&p, json!({"group":"variant","requestsFor":a["key"]}))?["matched"],
        4
    );
    Ok(())
}
