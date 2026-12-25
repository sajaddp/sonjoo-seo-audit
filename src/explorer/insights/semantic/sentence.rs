use super::*;
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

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

pub(in crate::explorer::insights) fn analyze(
    source: &Source<'_>,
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
        let start = Instant::now();
        scope.spawn(move || {
            while matches!(
                wait.recv_timeout(Duration::from_millis(100)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ) && !cancelled()
                && start.elapsed() < Duration::from_secs(180)
            {}
            let _ = child.kill();
            let _ = child.wait();
        });
        let _done = done;
        let result = (|| {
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
            project(source, selection, filters, model, |body| {
                serde_json::to_writer(&mut input, body)?;
                input.write_all(b"\n")?;
                input.flush()?;
                Ok(serde_json::from_value(reply(&mut output)?)?)
            })
        })();
        ensure!(
            start.elapsed() < Duration::from_secs(180),
            "Sentence analysis exceeded three minutes. Narrow the selection."
        );
        result
    })
}
