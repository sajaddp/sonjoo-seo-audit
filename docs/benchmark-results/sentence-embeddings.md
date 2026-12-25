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

Enable **Save text for content analysis** before crawling. In **Pages**, filter to at most 250 URLs. Open **Content, links and segment findings**, choose **Semantic similarity** then **Sentence embeddings · MiniLM**. Choose **Analyze selection**. Use **Cancel analysis** to stop the worker. A request times out after three minutes. Narrow the selection if needed.

## How to interpret the results

- The primary HTML language must be English, Persian or Portuguese (`en`, `fa`, `pt`). Missing body samples and unsupported or unknown languages are excluded and counted. The model cannot verify that text matches the declaration.
- Each saved body sample is at most 16 KiB. The tokenizer processes it in order. Only the first eight non-overlapping chunks of 126 subword tokens are used. Each chunk runs separately with two boundary tokens. Coverage separates capture clipping from truncation beyond 1,008 tokens.
- Average the 384-dimensional token states in a chunk excluding the boundary tokens, then average the chunks weighted by content token count. Normalize the page vector to unit length. The excerpt starts in the chunk closest to the page vector.
- Reference cosine compares against a selected URL. Focus compares against the normalized mean of the selection. Topics use the nearest qualifying seed in URL order. Scores depend on the model, sample and threshold. A low focus score alone does not establish a defect. These diagnostics never affect audit scoring.
- **Model and coverage** identifies the preprocessing version and file hashes. Each request uses a single vector space. Do not compare raw scores across models.

## Reproduce the comparison

From the repository root with the environment above, stop the dashboard and run the following commands. The harness uses temporary local storage, a loopback fixture and the real dashboard API.

```sh
cargo build --locked --bin sonjoo
.venv/bin/python -m pip install psutil==7.1.3
.venv/bin/python -B scripts/benchmark_embeddings.py
```

The [fixture](../../scripts/benchmark_embeddings.py) has four anchor sentences, each paired with a paraphrase and an unrelated sentence. The word index uses the same encoder on isolated vocabulary words to exercise the default word-vector algorithm without introducing a second pretrained model. This small, controlled sample cannot predict results for other dictionaries or sites.

| Pair | Word paraphrase | Word unrelated | Word ms | Sentence paraphrase | Sentence unrelated | Sentence ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| English train | 0.84156 | 0.51339 | 64.8 | 0.64988 | 0.03458 | 2302.1 |
| English reader | 0.90570 | 0.70027 | 67.1 | 0.63796 | -0.01125 | 2709.3 |
| Persian housing | 0.73372 | 0.46869 | 40.2 | 0.91417 | 0.03580 | 2822.4 |
| Persian weather | 0.92734 | 0.74455 | 33.6 | 0.66562 | 0.05739 | 1928.0 |

Both methods ranked the paraphrase higher in 4 of 4 cases. At the default 0.7 threshold, sentence vectors missed three paraphrases and word vectors accepted two unrelated sentences. Check examples from your own site before choosing a threshold.

Each timing covers one request over all 12 pages, including worker startup for the sentence method. It excludes crawling and index creation. Peak sampled total RSS of the server and its children was 60.7 MiB for words and 735.9 MiB for sentences. Sampling every 5 ms can miss short spikes and count shared memory more than once. One development build on Linux x86-64, AMD EPYC 9V74, 4 CPUs, 16 GiB RAM, Rust 1.100.1, Python 3.12.14. Timings vary with available resources.
