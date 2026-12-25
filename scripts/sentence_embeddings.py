"""Private, local JSON-lines worker embedded in Sonjoo. No model discovery or network."""
import hashlib
import json
import os
from pathlib import Path
import sys

MODEL = "66fc00f5f29afcaff34092e1bdd20008ca3918265a82fb9695a551e510cc4ebc"
TOKENIZER = "b60b6b43406a48bf3638526314f3d232d97058bc93472ff2de930d43686fa441"
CHUNK = 126
MAX_CHUNKS = 8


def checked_file(name, size, digest):
    with (Path(os.environ["SONJOO_SENTENCE_MODEL"]) / name).open("rb") as file:
        data = file.read(size + 1)
    if len(data) != size or hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(name)
    return data


def load():
    import onnxruntime as ort
    from tokenizers import Tokenizer

    tokenizer = Tokenizer.from_str(checked_file("tokenizer.json", 17082913, TOKENIZER).decode())
    tokenizer.no_truncation()
    tokenizer.no_padding()
    options = ort.SessionOptions()
    options.intra_op_num_threads = 2
    options.inter_op_num_threads = 1
    session = ort.InferenceSession(checked_file("model.onnx", 118308126, MODEL), options,
                                   providers=["CPUExecutionProvider"])
    return tokenizer, session


def embed(tokenizer, session, text):
    import numpy as np

    tokens = tokenizer.encode(text, add_special_tokens=False)
    ids = tokens.ids
    chunks = []
    used = min(len(ids), CHUNK * MAX_CHUNKS)
    for start in range(0, used, CHUNK):
        # The pinned XLM-R tokenizer uses <s> = 0 and </s> = 2.
        batch = np.array([[0, *ids[start:start + CHUNK], 2]], dtype=np.int64)
        states, = session.run(["last_hidden_state"], {
            "input_ids": batch, "attention_mask": np.ones_like(batch),
            "token_type_ids": np.zeros_like(batch),
        })
        chunks.append(states[0, 1:-1].mean(axis=0, dtype=np.float64))
    if not chunks:
        return None
    weights = [min(used - start, CHUNK) for start in range(0, used, CHUNK)]
    vector = np.average(chunks, axis=0, weights=weights)
    best = max(range(len(chunks)), key=lambda i: chunks[i] @ vector / max(np.linalg.norm(chunks[i]), 1e-12))
    offset = tokens.offsets[best * CHUNK][0]
    return dict(vector=vector.tolist(), excerpt=text[offset:offset + 240], used=used, total=len(ids))


def send(result):
    print(json.dumps(result, allow_nan=False), flush=True)


if __name__ == "__main__":
    try:
        model = load()
    except ImportError:
        send({"error": "Install the local Python dependencies for sentence embeddings."})
        sys.exit(1)
    except Exception:
        send({"error": "Cannot load MiniLM. Check model.onnx and tokenizer.json against the documented files."})
        sys.exit(1)
    send({"model": MODEL, "tokenizer": TOKENIZER})
    for line in sys.stdin:
        send(embed(*model, json.loads(line)))
