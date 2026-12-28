use super::*;
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::time::Duration;

fn reply(reader: &mut impl BufRead) -> Result<Value> {
    let mut line = String::new();
    reader.take(32768).read_line(&mut line)?;
    ensure!(
        line.ends_with('\n'),
        "Local sentence worker stopped or returned an oversized response."
    );
    let reply: Value = serde_json::from_str(&line)?;
    if let Some(error) = reply["error"].as_str() {
        anyhow::bail!("{error}");
    }
    Ok(reply)
}

// Finish scanning before starting inference. A temporary inventory holds its
// mutex for the duration of a visit, and a saved inventory holds a read snapshot.
pub(super) fn selected_samples(
    source: Source<'_>,
    selection: &InventoryQuery<'_>,
    filters: &Filters<'_>,
) -> Result<(Source<'static>, usize)> {
    let db = crate::resource::scratch()?;
    db.execute_batch("CREATE TABLE pages(data TEXT)")?;
    let mut population = 0;
    let mut members = 0;
    source.visit("rows", |row| {
        ensure!(!(filters.cancelled)(), "Analysis cancelled.");
        population += 1;
        (filters.progress)("reading", population);
        if selection.matches(row) {
            members += 1;
            ensure!(
                members <= 4096,
                "Select up to 4,096 URLs for sentence analysis."
            );
            let sample = &row["analysisText"];
            let body = text(sample, "body");
            ensure!(body.len() <= 16384, "Body sample exceeds 16 KiB.");
            let data = json!({"url":row["url"], "analysisText":{
                "body":body, "lang":sample["lang"], "bodyLimited":sample["bodyLimited"]
            }});
            db.execute("INSERT INTO pages VALUES(?)", [data.to_string()])?;
        }
        Ok(())
    })?;
    Ok((
        Source {
            rows: crate::explorer::SourceRows::Archived(db),
            header: Value::Null,
            run: Value::Null,
        },
        population,
    ))
}

pub(in crate::explorer::insights) fn analyze(
    source: Source<'_>,
    selection: &InventoryQuery<'_>,
    filters: &Filters<'_>,
) -> Result<Insights> {
    let python = std::env::var_os("SONJOO_SENTENCE_PYTHON").map(std::path::PathBuf::from);
    let Some(python) = python.filter(|p| p.is_absolute() && p.is_file()) else {
        anyhow::bail!(
            "Set SONJOO_SENTENCE_PYTHON to the absolute path of your local Python environment and SONJOO_SENTENCE_MODEL to the MiniLM directory."
        );
    };
    ensure!(
        std::env::var_os("SONJOO_SENTENCE_MODEL").is_some(),
        "Set SONJOO_SENTENCE_MODEL to the directory containing model.onnx and tokenizer.json."
    );
    let budget = source.budget();
    let (samples, population) = selected_samples(source, selection, filters)?;
    ensure!(!(filters.cancelled)(), "Analysis cancelled.");
    let mut child = Command::new(python)
        .args([
            "-I",
            "-X",
            "utf8",
            "-c",
            include_str!("../../../../scripts/sentence_embeddings.py"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("Cannot start the local sentence worker.")?;
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    // Terminate even when cancellation arrives inside native model loading or a pipe read.
    std::thread::scope(|scope| {
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let cancelled = filters.cancelled;
        scope.spawn(move || {
            while matches!(
                wait.recv_timeout(Duration::from_millis(100)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ) && !cancelled()
            {}
            let _ = child.kill();
            let _ = child.wait();
        });
        let _done = done;

        let metadata = reply(&mut output)?;
        let id = metadata["model"].as_str().context("Missing model ID")?;
        let tokenizer = metadata["tokenizer"]
            .as_str()
            .context("Missing tokenizer ID")?;
        let model = Model {
            id,
            languages: "en,fa,pt",
            dims: 384,
            space: format!("minilm-v1:{id}:{tokenizer}"),
            preprocessing: "XLM-R, first 8 × 126 tokens, token-weighted mean excluding special tokens, L2",
        };
        let mut analysis = project(
            &samples,
            &InventoryQuery::parse(|_| None)?,
            filters,
            model,
            |body| {
                serde_json::to_writer(&mut input, body)?;
                input.write_all(b"\n")?;
                input.flush()?;
                Ok(serde_json::from_value(reply(&mut output)?)?)
            },
        )?;
        analysis.coverage["population"] = json!(population);
        analysis.budget = budget;
        Ok(analysis)
    })
}

#[test]
fn filter_before_enforcing_the_sentence_limit_and_starting_python() -> Result<()> {
    let data = json!({"rows":(0..4097).map(|id| json!({"url":format!("https://example.test/{id}"),"status":if id==0 {404} else {200}})).collect::<Vec<_>>()});
    let source = || Source::borrowed(&data).unwrap();
    let filters = Filters::parse("semantic", |_| None)?;
    assert!(selected_samples(source(), &InventoryQuery::parse(|_| None)?, &filters).is_err());
    let selected = InventoryQuery::parse(|key| (key == "status").then_some("404"))?;
    let (samples, population) = selected_samples(source(), &selected, &filters)?;
    assert_eq!(population, 4097);
    let mut urls = vec![];
    samples.visit("rows", |row| {
        urls.push(text(row, "url").to_owned());
        Ok(())
    })?;
    assert_eq!(urls, ["https://example.test/0"]);
    Ok(())
}
