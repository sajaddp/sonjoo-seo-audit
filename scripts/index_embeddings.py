"""Index a trusted UTF-8 word2vec text model once, offline."""
import argparse
import hashlib
import math
from pathlib import Path
import re
import sqlite3
import struct


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--languages", required=True, help="Aligned primary language tags, e.g. en,fa")
    args = parser.parse_args()
    languages = args.languages.lower()
    if not re.fullmatch(r"[a-z]{2,3}(,[a-z]{2,3})*", languages):
        parser.error("Provide comma-separated primary language tags")
    digest = hashlib.sha256()
    with args.model.open("rb") as source:
        header = source.readline(128)
        digest.update(header)
        count, dims = map(int, header.split())
        if not (0 < dims <= 512 and count > 0):
            parser.error("Expected a positive vocabulary size and 1–512 dimensions")
        pack = struct.Struct(f"<{dims}f")
        args.output.touch(exist_ok=False, mode=0o600)
        try:
            with sqlite3.connect(args.output) as db:
                db.execute("BEGIN")
                db.execute("CREATE TABLE vectors(word TEXT PRIMARY KEY, vec BLOB) WITHOUT ROWID")
                db.execute("CREATE TABLE model(sha256 TEXT, languages TEXT, dims INTEGER)")
                for i in range(count):
                    line = source.readline(65536)
                    digest.update(line)
                    word, *values = line.decode().split()
                    vector = list(map(float, values))
                    if len(vector) != dims or not all(math.isfinite(x) for x in vector):
                        raise ValueError(f"Invalid vector at line {i + 2}")
                    db.execute("INSERT INTO vectors VALUES (?,?)", (word, pack.pack(*vector)))
                if source.read(1):
                    raise ValueError("Unexpected data after the declared vocabulary")
                db.execute("INSERT INTO model VALUES (?,?,?)", (digest.hexdigest(), languages, dims))
        except BaseException:
            args.output.unlink()
            raise


if __name__ == "__main__":
    main()
