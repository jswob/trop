"""Seeds a fuzz target's corpus with the texts M0's tests name (R-91, R-92).

    python3 -I -B engine/fuzz/seeds.py TARGET...
    python3 -I -B engine/fuzz/seeds.py TARGET --into DIR   -> the seeds into DIR instead

The seeds are every text `tests/runner/src/m0_texts.rs` and `m0_spec_texts.rs` embed: the
corpus's realities, the format fixtures under `tests/m0/format/`, and the spec's realities
that row 3 of `tests/MILESTONE-M0.md` loads. The `load` target reads its input as up to three
files split at the byte 0xFF, so it also gets each reality of the load vectors
(`tests/m0/load.refcore`, `loadcheck.refcore`): its file table's first three files, joined by
0xFF. The `real` target reads no text of the language: its seeds are EDGES below, the kernel
functions' inputs on and beside a cell's edge (M6's paper check, issue #267), and each row of
T's proven table `tests/m6/real.tsv`, a line each.
The lists are read, never copied, so a text T adds is a seed on the next run. Each seed is written to `fuzz/corpus/TARGET/` under the SHA-1 of its bytes, libFuzzer's own naming, so a
second run writes nothing and a seed the fuzzer already holds isn't doubled. The corpus folder
is local (`fuzz/.gitignore`), and the long fuzz job runs this before each target. `check`'s
fuzz step seeds a fresh folder `--into` target/ instead, on every run, so it fuzzes what CI
fuzzes and a corpus grown by long runs can't change it (issue #78).
"""

import hashlib
import os
import re
import sys

FUZZ = os.path.dirname(os.path.realpath(__file__))
TESTS = os.path.join(os.path.dirname(FUZZ), "tests")
RUNNER_SRC = os.path.join(TESTS, "runner", "src")
LISTS = ["m0_texts.rs", "m0_spec_texts.rs"]
INCLUDE = re.compile(r'include_str!\("([^"]+)"\)')
# the load vectors: seven netstrings each, the fifth its file table (`m0/vectors.py`)
VECTORS = ["load.refcore", "loadcheck.refcore"]
FIELDS, TABLE = 7, 4
SEPARATOR = b"\xff"  # the load target's file separator, a byte UTF-8 never holds
FILES = 3  # the most files the load target splits its input into
# T's table of the kernel's roundings, whose columns after the first seven are the answers
REAL = os.path.join(TESTS, "m6", "real.tsv")
REAL_HEAD = ["case", "fn", "x", "q", "a", "b", "step"]
ZEROS, NINES = "0" * 60, "9" * 60  # for an input 1e-60 off
# The inputs on or beside a cell's edge that M6's paper check worked out by hand (its section 5,
# `exp` to `accrue`), as the `real` target reads them: function, x, q, a, b, step
EDGES = [
    # exp(0) = 1: on the edge to 2, to 0.4 and to 0.08; then just over it and just under
    "exp 0 - 1 0 1", "exp 0 - 1 0 2", "exp 0 - 1 0 0.4", "exp 0 - 1 0 0.08", "exp 0 - 1 0 3",
    f"exp 0.{ZEROS[:59]}1 - 1 0 2", f"exp -0.{ZEROS[:59]}1 - 1 0 2",
    # ln(1) = 0: the middle of a cell for every step
    "ln 1 - 1 0 1", "ln 1 - 1 0 0.3", "ln 1 - 1 0 0.000000001",
    f"ln 1.{ZEROS[:59]}1 - 1 0 0.001", f"ln 0.{NINES} - 1 0 0.001",
    # the perfect squares 1.5, 2.5, 0.15, 1/3 and 0
    "sqrt 2.25 - 1 0 1", "sqrt 6.25 - 1 0 1", "sqrt 0.0225 - 1 0 0.1", "sqrt 1/9 - 1 0 0.1",
    "sqrt 2.25 - 1 0 0.1", "sqrt 0 - 1 0 1",
    f"sqrt 2.25{ZEROS[:57]}1 - 1 0 1", f"sqrt 2.24{NINES[:58]} - 1 0 1",
    f"sqrt 6.25{ZEROS[:57]}1 - 1 0 1", f"sqrt 6.24{NINES[:58]} - 1 0 1",
    # perfect powers by a rational power
    "pow 2.25 0.5 1 0 1", "pow 6.25 0.5 1 0 1", "pow 6.25 0.5 1 0 0.2", "pow 15.625 1/3 1 0 1",
    "pow 15.625 1/3 1 0 0.2", "pow 2.25 -1.5 1 0 0.01", "pow 0 0.5 1 0 1", "pow 1 0.5 1 0 1",
    f"pow 6.25{ZEROS[:57]}1 0.5 1 0 1", f"pow 6.24{NINES[:58]} 0.5 1 0 1",
    # factor: 1.21^0.5 = 1.1, 1.1025^0.5 = 1.05, 1.61051^0.2 = 1.1; refcore never ends on the last
    "pow 1.21 0.5 1 0 0.2", "pow 1.21 0.5 1 0 1", "pow 1.1025 0.5 1 0 0.1", "pow 1.61051 0.2 1 0 0.2",
    "pow 1.61051 0.2 1 0 0.000000001", f"pow 1.21 0.5{ZEROS[:58]}1 1 0 0.2",
    # periodic, E - 1: 1.4641^0.25 - 1 = 1.771561^(1/6) - 1 = 0.1
    "pow 1.4641 0.25 1 -1 0.04", "pow 1.4641 0.25 1 -1 0.2", "pow 1.4641 0.25 1 -1 0.000000001",
    "pow 1.771561 1/6 1 -1 0.04", "pow 1.771561 1/6 1 -1 0.000000001",
    # accrue, p x (E - 1): 10 and 21 on 100
    "pow 1.61051 73/365 100 -100 4", "pow 1.61051 73/365 100 -100 20", "pow 1.61051 73/365 100 -100 0.01",
    "pow 1.21 1 100 -100 2", "pow 1.21 1 100 -100 6",
    # beside the table: an x below 0, each refusal of an argument, a value past the digit cap, and
    # two values e^y + 1/2 on either side of the target's low cap, 2^-1024 from the edge at 1/2
    "pow -1.5 3 1 0 0.25", "pow -2 0.5 1 0 1", "pow 0 -1 1 0 1", "ln 0 - 1 0 1", "sqrt -1 - 1 0 1",
    "exp 99999 - 1 0 1", "exp -709 - 1 0.5 1", "exp -710 - 1 0.5 1",
]


def texts():
    """The paths each list embeds, resolved, each once, sorted."""
    paths = set()
    for name in LISTS:
        with open(os.path.join(RUNNER_SRC, name), encoding="utf-8") as f:
            found = INCLUDE.findall(f.read())
        if not found:
            sys.exit(f"seeds: {name} embeds no text")
        paths.update(os.path.normpath(os.path.join(RUNNER_SRC, p)) for p in found)
    return sorted(paths)


def netstrings(data):
    """A file of netstrings (`<length>:<bytes>,`), newlines between them skipped."""
    fields, i = [], 0
    while i < len(data):
        if data[i:i + 1] == b"\n":
            i += 1
            continue
        colon = data.index(b":", i)
        n = int(data[i:colon])
        end = colon + 1 + n
        if data[end:end + 1] != b",":
            sys.exit("seeds: a load vector file isn't netstrings")
        fields.append(data[colon + 1:end])
        i = end + 1
    return fields


def tables():
    """Each load vector's files, as paths, at most FILES of them, each table once."""
    found = set()
    for name in VECTORS:
        with open(os.path.join(TESTS, "m0", name), "rb") as f:
            fields = netstrings(f.read())
        if not fields or len(fields) % FIELDS:
            sys.exit(f"seeds: m0/{name} doesn't hold {FIELDS} netstrings per vector")
        for k in range(0, len(fields), FIELDS):
            rows = [line.split("\t") for line in fields[k + TABLE].decode("utf-8").splitlines() if line]
            paths = tuple(os.path.normpath(os.path.join(TESTS, row[1])) for row in rows[:FILES] if len(row) == 2)
            if paths:
                found.add(paths)
    return sorted(found)


def reals():
    """The `real` target's seeds: EDGES and T's rows, a line each."""
    with open(REAL, encoding="utf-8") as f:
        rows = [line.rstrip("\n").split("\t") for line in f]
    if not rows or rows[0][:len(REAL_HEAD)] != REAL_HEAD:
        sys.exit(f"seeds: m6/real.tsv doesn't start with the columns {', '.join(REAL_HEAD)}")
    lines = EDGES + [" ".join(row[1:len(REAL_HEAD)]) for row in rows[1:]]
    return [line.encode("ascii") for line in lines]


def read(path):
    with open(path, "rb") as f:
        return f.read()


def seed(corpus, inputs):
    os.makedirs(corpus, exist_ok=True)
    written = 0
    for data in inputs:
        out = os.path.join(corpus, hashlib.sha1(data).hexdigest())
        if not os.path.exists(out):
            with open(out, "wb") as f:
                f.write(data)
            written += 1
    return written


def main(args):
    into = None
    if len(args) == 3 and args[1] == "--into":
        args, into = args[:1], args[2]
    if not args or "--into" in args:
        sys.exit(__doc__)
    paths = texts()
    for target in args:
        if target == "real":
            inputs = reals()
            corpus = into or os.path.join(FUZZ, "corpus", target)
            written = seed(corpus, inputs)
            print(f"seeds: real: {len(EDGES)} inputs at an edge and {len(inputs) - len(EDGES)} rows of m6/real.tsv, "
                  f"{written} new in {corpus}")
            continue
        inputs = [read(p) for p in paths]
        joined = 0
        if target == "load":
            for table in tables():
                inputs.append(SEPARATOR.join(read(p) for p in table))
                joined += 1
        corpus = into or os.path.join(FUZZ, "corpus", target)
        written = seed(corpus, inputs)
        more = f" and {joined} realities of the load vectors" if joined else ""
        print(f"seeds: {target}: {len(paths)} texts{more}, {written} new in {corpus}")


if __name__ == "__main__":
    main(sys.argv[1:])
