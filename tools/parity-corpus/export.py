"""Export what the Python application answers about a corpus, its reviews and the comparison of a
learner's take, for crates/app/tests/library to compare with.

    cd <checkout of the legacy-python branch>
    PYTHONUTF8=1 <its python> -B <this repository>/tools/parity-corpus/export.py [<main checkout>/.local]

It asks the application's own HTTP endpoints, over the analyses of `.local/parity` (which it only
reads) and altered copies of them, and writes `.local/parity-corpus`:

- `corpus.json`: which document each job has, in the order they were indexed, and the answers.
- `reviews.json`: samples, and reviews with the `review.json` the application wrote for them.
- `practice.json`: contours of spans, and takes compared with them.
- `documents/`: the altered copies.

The first two also over a few made-up documents, in `crates/app/tests/library/fixtures`: those are
committed, so nothing recorded and no local path may go there. Without an argument it writes only
those.
"""

import json
import random
import shutil
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path.cwd()))

from fastapi.testclient import TestClient  # noqa: E402

from phonotrainer import db, metrics, report  # noqa: E402
from phonotrainer.db import Corpus, word_key  # noqa: E402
from phonotrainer.jobs import JobStore  # noqa: E402
from phonotrainer.server import create_app  # noqa: E402

SEED = 20261224
LOCAL = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else None
TESTS = Path(__file__).resolve().parents[2] / "crates/app/tests"
SYNTHETIC = TESTS / "library/fixtures"
PHENOMENA = sorted(report.PHENOMENON_LABEL)

rng = random.Random(SEED)


def write(path: Path, data) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8", newline="\n")


def altered(analysis: dict) -> dict:
    """The analysis with what recorded ones have little of: words without a canonical, too short,
    just as divergent as others, labeled at random, and metrics missing or old."""
    analysis = json.loads(json.dumps(analysis))
    for segment in analysis["segments"]:
        for word in segment["words"]:
            if rng.random() < 0.08:
                word.update(canonical_ipa="", canonical_aligned=[])
            if rng.random() < 0.08:
                word["end"] = round(word["start"] + rng.choice([0.0, 0.02, 0.05, 0.06]), 3)
            if rng.random() < 0.5:
                word["diff_cost"] = rng.choice([0.0, 0.5, 1.0, 1.25])
            if rng.random() < 0.5:
                word["phenomena"] = sorted(rng.sample(PHENOMENA, rng.choice([0, 1, 1, 2, 3])))
            if rng.random() < 0.1:
                word["low_confidence"] = True
            if rng.random() < 0.1:
                word["attracted_count"] = rng.randint(1, 3)
    kind = rng.random()
    if kind < 0.3:                                       # older than the metrics
        analysis["summary"].pop("metrics", None)
        analysis["meta"].pop("rules_version", None)
    elif kind < 0.6:
        analysis["summary"]["metrics"]["version"] = metrics.METRICS_VERSION - 1
    else:                                                # current: kept as they are
        analysis["summary"]["metrics"] = metrics.compute(analysis)
    if rng.random() < 0.3:                               # the other engine
        analysis["meta"].update(phone_engine="espeak", attraction=True)
        analysis["meta"]["models"]["phones"] = "facebook/wav2vec2-lv-60-espeak-cv-ft"
        if kind >= 0.6:
            analysis["summary"]["metrics"]["engine"] = "espeak"
    if rng.random() < 0.4:                               # another recording
        analysis["segments"][0]["words"][0]["start"] += rng.choice([0.05, 0.1, 5.0])
    return analysis


def read(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def corpus_answers(client, corpus: Corpus, documents: list[Path], root: Path) -> dict:
    small = root == SYNTHETIC
    clock = iter(range(10_000_000))
    db._now = lambda: f"{next(clock):08}"                # in seconds two would be tied
    jobs = [f"20261224-120000-{i:04x}" for i in range(len(documents))]
    rng.shuffle(jobs)                                    # indexed in another order than theirs
    for job, path in zip(jobs, documents):
        corpus.index_analysis(job, read(path), result_dir=str(path.parent), job_id=job)
    corpus.index_analysis(jobs[3], read(documents[3]), job_id=jobs[3])           # once more

    def get(path: str, **params):
        answer = client.get(f"/api/corpus/{path}", params=params)
        answer.raise_for_status()
        return answer.json()

    analyses = get("analyses")
    for item in analyses["items"]:
        del item["result_dir"]                           # a path of this computer
    counts: dict[str, int] = {}
    for path in documents:
        for segment in read(path)["segments"]:
            for word in segment["words"]:
                counts[word["word"]] = counts.get(word["word"], 0) + 1
    written = sorted(counts)
    frequent = sorted({word_key(w) for w in sorted(counts, key=lambda w: -counts[w])[:60]})
    odd = ["DON'T", "dont", "don’t", " the ", "THE", "The,", "zebra", "%", "...", "'", "a b", "_",
           "' OR 1=1 --", "", "ñ", "9.30"]
    queries = [{"limit": limit, "phenomenon": p} for p in PHENOMENA
               for limit in ((3,) if small else (1, 7, 100, 1000))]
    queries += [{"limit": limit} for limit in (1, 50, 100, 1000)] + [{}]
    queries += [{"word": word, "limit": 200} for word in written + odd]
    queries += [{"word": word, "phenomenon": p, "limit": 2 if small else 200}
                for word in (frequent if small else frequent + odd) for p in PHENOMENA]
    return {
        "jobs": [[job, path.relative_to(root).as_posix()] for job, path in zip(jobs, documents)],
        "again": jobs[3],
        "stats": get("stats"), "metrics": get("metrics"), "analyses": analyses,
        "occurrences": [[query, get("occurrences", **query)] for query in queries],
        "variants": [get("variants", word=word) for word in written + odd],
    }


def reviews(client, folder: Path, documents: list[Path], root: Path) -> dict:
    samples, saved = [], []
    for i, path in enumerate(documents):
        copy = folder / f"review-{i}"
        copy.mkdir()
        shutil.copy(path, copy / "analysis.json")
        job = client.post("/api/jobs/import", json={"path": str(copy)}).json()["id"]
        name = path.relative_to(root).as_posix()
        samples_of = [(7, 48), (3, 0), (3, -7), (3, 2**32), (3, 2**40 + 12345), (500, 48),
                      (20, 48), (1, 48), (20, 0), (20, 7), (20, -7), (13, 2**32 - 1), (30, 99)]
        for n, seed in samples_of[:5] if root == SYNTHETIC else samples_of:
            answer = client.get(f"/api/jobs/{job}/review/sample", params={"n": n, "seed": seed})
            answer.raise_for_status()
            samples.append({"document": name, "n": n, "seed": seed, "answer": answer.json()})
        seed = rng.choice([48, 48, 7, 99])
        n = rng.choice([5, 20, 40])
        sample = client.get(f"/api/jobs/{job}/review/sample", params={"n": n, "seed": seed}).json()
        verdicts = [
            {"segment": item["segment"], "word_idx": item["word_idx"],
             "verdict": rng.choice(["ok", "ok", "ok", "wrong", "unsure"]),
             "note": rng.choice(["", "", "it is a pause", "«ʔ», not [t]"])}
            for item in sample["items"] if rng.random() < 0.7]
        put = client.put(f"/api/jobs/{job}/review", json={"seed": seed, "verdicts": verdicts})
        put.raise_for_status()
        saved.append({"document": name, "n": n, "seed": seed, "verdicts": verdicts,
                      "file": (copy / "review.json").read_text(encoding="utf-8").replace(
                          json.dumps(str(copy / "analysis.json")), '"analysis.json"'),
                      "answer": client.get(f"/api/jobs/{job}/review").json()})
    return {"samples": samples, "reviews": saved}


def practice(client, folders: list[Path]) -> dict:
    contours, comparisons = [], []
    takes = [LOCAL / f"parity/learner/takes/{name}.wav" for name in
             ("with_a_pause", "two_pauses", "late_start", "quiet", "monotone", "beginning_only",
              "noise", "too_short")]
    takes += sorted((LOCAL / "clips").glob("ls_*.wav"))
    for folder in folders:
        analysis = read(folder / "analysis.json")
        job = client.post("/api/jobs/import", json={"path": str(folder)}).json()["id"]
        words = [w for s in analysis["segments"] for w in s["words"]]
        end = analysis["meta"]["duration"]
        spans = [(s["start"], s["end"]) for s in rng.sample(analysis["segments"],
                                                            min(4, len(analysis["segments"])))]
        for _ in range(6):
            first = rng.randrange(len(words))
            last = min(first + rng.choice([0, 0, 1, 3, 8]), len(words) - 1)
            spans.append((max(0, words[first]["start"] - rng.choice([0, 0.08])),
                          words[last]["end"] + rng.choice([0, 0.08])))
        spans += [(0, 0.3), (max(0, end - 0.4), end + 3), (end + 0.2, end + 1), (end + 5, end + 6),
                  (1, 1), (2, 1), (-1, 1), (0, 31), (0.5, 0.52)]
        name = folder.relative_to(LOCAL).as_posix()
        spans = [(float(f"{a:.3f}"), float(f"{b:.3f}")) for a, b in spans]
        for start, stop in spans:
            answer = client.get(f"/api/jobs/{job}/contour", params={"start": start, "end": stop})
            contours.append({"folder": name, "span": [start, stop], "status": answer.status_code,
                             "answer": answer.json()})
        for take in rng.sample(takes, 4):
            start, stop = rng.choice(spans[:11])
            answer = client.post(f"/api/jobs/{job}/compare",
                                 files={"file": ("take.wav", take.read_bytes(), "audio/wav")},
                                 data={"start": str(start), "end": str(stop)})
            comparisons.append({"folder": name, "span": [start, stop],
                                "take": take.relative_to(LOCAL).as_posix(),
                                "status": answer.status_code, "answer": answer.json()})
    return {"contours": contours, "comparisons": comparisons}


def sentences(words: list[dict]) -> dict:
    """A made-up analysis: phrases of a few of the made-up words, one after another."""
    analysis = read(TESTS / "pipeline/fixtures/espeak.json")
    template, at, segments = analysis["segments"][0], 0.0, []
    for _ in range(6):
        phrase = []
        for word in rng.choices(words, k=rng.randint(2, 7)):
            word = json.loads(json.dumps(word))
            shift = at - word["start"]
            for field in ("canonical_aligned", "realized_aligned"):
                word[field] = [[p, round(a + shift, 3), round(b + shift, 3)]
                               for p, a, b in word.get(field, [])]
            word.update(start=round(at, 3), end=round(word["end"] + shift, 3))
            at = word["end"] + 0.02
            phrase.append(word)
        text = " ".join(word["word"] for word in phrase)
        segments.append({**template, "start": phrase[0]["start"], "end": phrase[-1]["end"],
                         "text": text, "words": phrase})
        at += 0.5
    analysis["segments"] = segments
    analysis["meta"]["duration"] = round(at, 3)
    return analysis


def export(out: Path, root: Path, recorded: list[Path], sources: list[dict], copies: int) -> None:
    rng.seed(SEED)
    documents = list(recorded)
    shutil.rmtree(out, ignore_errors=True)
    for i in range(copies):
        path = out / "documents" / f"{i:02}" / "analysis.json"
        write(path, altered(sources[i % len(sources)]))
        documents.append(path)
    with tempfile.TemporaryDirectory(prefix="phonotrainer-parity-") as tmp:
        folder = Path(tmp).resolve()
        corpus = Corpus(folder / "corpus.db")
        store = JobStore(folder / "workspace", corpus=corpus, download_dir=folder / "downloads")
        app = create_app(store=store, web_dist=folder, allowed_roots=[folder, root])
        with TestClient(app) as client:
            write(out / "corpus.json", corpus_answers(client, corpus, documents, root))
            write(out / "reviews.json", reviews(client, folder, documents, root))
            if recorded:
                write(out / "practice.json", practice(client, [path.parent for path in recorded]))
        store.shutdown(wait=True)
        corpus.close()
    for path in sorted(out.glob("*.json")):
        print(f"{path}: {path.stat().st_size / 1e6:.2f} MB")


def main() -> None:
    made_up = [read(TESTS / "pipeline/fixtures" / name) for name in ("oldest.json", "espeak.json")]
    words = [word for analysis in made_up for s in analysis["segments"] for word in s["words"]]
    rng.seed(SEED)
    phrases = [sentences(words) for _ in range(3)]
    export(SYNTHETIC, SYNTHETIC, [], made_up + phrases, 6)
    if LOCAL:
        recorded = sorted((LOCAL / "parity/pipeline").glob("*/*/app/analysis.json"))
        sources = [read(path) for path in recorded] + made_up
        export(LOCAL / "parity-corpus", LOCAL, recorded, sources, 60)


main()
