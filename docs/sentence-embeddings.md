# Local sentence embeddings

Word vectors remain the default. To use the optional CPU model, save these two files in a directory called `model`. Sonjoo verifies their sizes and SHA-256 digests before inference. No model or Python packages are bundled or fetched by Sonjoo.

- [Quantized multilingual MiniLM L12 v2 ONNX](https://huggingface.co/Xenova/paraphrase-multilingual-MiniLM-L12-v2/resolve/2c4055b12046f11709e9df2c122e59ffbdc2f900/onnx/model_quantized.onnx) as `model.onnx`
- [Matching XLM-R tokenizer](https://huggingface.co/Xenova/paraphrase-multilingual-MiniLM-L12-v2/resolve/2c4055b12046f11709e9df2c122e59ffbdc2f900/tokenizer.json) as `tokenizer.json`

Allow 130 MiB for these files plus the Python environment. Allow at least 1 GiB of free RAM for analysis in addition to the crawl. Larger reports can require more. The following example uses Python 3.12 on Linux or macOS. On Windows set the same environment variables with the full paths to the virtual environment’s `Scripts/python.exe` and the model directory.

```sh
python3 -m venv .venv
.venv/bin/python -m pip install onnxruntime==1.23.2 tokenizers==0.22.1 numpy==2.3.5
export SONJOO_SENTENCE_PYTHON="$PWD/.venv/bin/python"
export SONJOO_SENTENCE_MODEL="$PWD/model"
sonjoo serve
```

Enable **Save text for content analysis** before crawling. In **Pages**, filter to at most 4,096 URLs. Open **Content, links and segment findings**, choose **Semantic similarity** then **Sentence embeddings · MiniLM**. Choose **Analyze selection**. Use **Cancel analysis** to stop the worker. Progress shows pages read, samples processed and pages grouped. A request times out after 15 minutes. Narrow the selection if needed.

## How to interpret the results

- The primary HTML language must be English, Persian or Portuguese (`en`, `fa`, `pt`). Missing body samples and unsupported or unknown languages are excluded and counted. The model cannot verify that text matches the declaration.
- Each saved body sample is at most 16 KiB. The tokenizer processes it in order. Only the first eight non-overlapping chunks of 126 subword tokens are used. Each chunk runs separately with two boundary tokens. Coverage separates capture clipping from truncation beyond 1,008 tokens.
- Average the 384-dimensional token states in a chunk excluding the boundary tokens, then average the chunks weighted by content token count. Normalize the page vector to unit length. The excerpt starts in the chunk closest to the page vector.
- Reference cosine compares against a selected URL. Focus compares against the normalized mean of the selection. Topics use the nearest qualifying seed in URL order. One local worker processes one sample at a time. The disk-backed selection shares a single center and reference. Each page is compared with all existing seeds in batches of 64, up to 4,096 topics. Scores depend on the model, sample and threshold. A low focus score alone does not establish a defect. These diagnostics never affect audit scoring.
- **Model and coverage** identifies the preprocessing version and file hashes. Each request uses a single vector space. Do not compare raw scores across models.

## Compare the two methods locally

From the repository root with the environment above, stop the dashboard and run the following commands. The harness uses temporary local storage, a loopback fixture and the real dashboard API.

```sh
cargo build --locked --bin sonjoo
.venv/bin/python -m pip install psutil==7.1.3
.venv/bin/python -B scripts/benchmark_embeddings.py
```

The [fixture](../scripts/benchmark_embeddings.py) has four anchor sentences, each paired with a paraphrase and an unrelated sentence. The word index uses the same encoder on isolated vocabulary words to exercise the default word-vector algorithm without introducing a second pretrained model. This small, controlled sample cannot predict results for other dictionaries or sites.

Check examples from your own site before choosing a similarity threshold.

## Verify larger selections

Run `cargo test --lib large_selection_keeps_cross_batch_topics_and_order` for the deterministic 320-page fixture. It checks all 80 topic assignments with seed batches of 1, 17, 64 and 128 using synthetic vectors. The Linux debug test took 0.83 s with 32.1 MiB peak RSS.

A separate local CPU check used the pinned MiniLM model on 321 saved English pages (an index and four repetitions of 80 distinct samples). At a cosine threshold of 0.99 the dashboard returned 81 topics in 6.06 s. Peak sampled RSS for Sonjoo and the local worker together was 712.4 MiB at 150 ms intervals. In a separate cancellation attempt the worker was gone at the first check 750 ms after cancellation. These are fixture observations, not capacity requirements.
