# SPDX-License-Identifier: GPL-3.0-or-later
"""Check the exported data: files against the manifest, shapes, and the application's
functions run again on the recorded inputs.

Everything recorded for a pure function is recomputed. What needs a neural model is
not: the checks start from the recorded log-probs and transcripts.
"""

from __future__ import annotations

import sys
from collections import Counter

import numpy as np

import manifest
import stages
from common import (clips_dir, out_dir, plain, read_json, read_npy, require_app, sha256)

checks: Counter = Counter()
problems: list[str] = []


def check(kind: str, ok, detail: str = "") -> None:
    checks[kind] += 1
    if not ok:
        problems.append(f"{kind}: {detail}")


def same(kind: str, got, want, detail: str = "") -> None:
    check(kind, plain(got) == want, detail)


def equal(kind: str, got, want, detail: str = "") -> None:
    check(kind, np.array_equal(np.asarray(got), np.asarray(want), equal_nan=True), detail)


def nan_array(values) -> np.ndarray:
    return np.array([np.nan if v is None else v for v in values], dtype=float)


# --- files -----------------------------------------------------------------------------
def files() -> None:
    root = out_dir()
    recorded = read_json(root / "manifest.json")
    found = {p.relative_to(root).as_posix(): p for p in manifest.files()}
    check("manifest lists every file", set(found) == set(recorded["files"]),
          str(sorted(set(found) ^ set(recorded["files"]))[:5]))
    for name, path in found.items():
        check("sha-256", sha256(path) == recorded["files"].get(name, {}).get("sha256"), name)
        if path.suffix == ".npy":
            array = read_npy(path)
            check("npy dtype and order", array.dtype.str in ("<f4", "<f8", "<i4")
                  and (array.flags.c_contiguous or array.size == 0), name)
        elif path.suffix == ".json":
            check("json parses", read_json(path) is not None, name)
    for name, digest in recorded["clips"].items():
        check("clip sha-256", sha256(clips_dir() / name) == digest, name)


# --- the pipeline -------------------------------------------------------------------------
def pipeline() -> None:
    import torch

    from phonotrainer import align_canonical, audio, metrics, numerals, phenomena, prosody
    from phonotrainer import phones_timit, separation
    from phonotrainer import pipeline as app
    from phonotrainer.diff import assign_real_to_words
    from phonotrainer.report import render_html

    vocabulary = read_json(out_dir() / "pipeline" / "vocabulary.json")
    engine = object.__new__(phones_timit.TimitPhoneEngine)
    engine.torch = torch
    engine._init_vocab({label: i for i, label in enumerate(vocabulary["labels"])})
    check("vocabulary", engine.blank_id == vocabulary["blank_id"])

    runs = stages.runs()
    folders = {p for p in (out_dir() / "pipeline").glob("*/*") if p.is_dir()}
    check("every run is there", folders == {stages.run_dir(*run) for run in runs})
    for name, separated in runs:
        folder = stages.run_dir(name, separated)
        where = f"{name}/{folder.name}"
        analysis = read_json(folder / "app" / "analysis.json")
        transcript = read_json(folder / "app" / "transcript.json")
        spoken = read_json(folder / "segments_spoken.json")
        same("numerals of the transcript", app._with_spoken_numerals(transcript["segments"]),
             spoken, where)
        for seg in transcript["segments"]:
            same("numerals of the transcript",
                 numerals.expand_tokens([w["word"] for w in seg["words"]]),
                 [w.get("canonical_text") for w in spoken[transcript["segments"].index(seg)]["words"]],
                 where)
        same("metrics", metrics.compute(analysis), analysis["summary"]["metrics"], where)
        # in the application the segments' times are NumPy floats, and they round differently
        in_memory = {**analysis, "segments": [
            {**s, "start": np.float64(s["start"]), "end": np.float64(s["end"])}
            for s in analysis["segments"]]}
        check("report.html", render_html(in_memory)
              == (folder / "app" / "report.html").read_text(encoding="utf-8"), where)
        raw = read_json(folder / "asr_raw.json")["segments"]
        check("transcript from raw", len(raw) == len(transcript["segments"]), where)
        for made, seg in zip(raw, transcript["segments"]):
            for a, b in ((made, seg), *zip(made["words"], seg["words"])):
                check("transcript from raw", all(round(np.float64(a[k]), 3) == b[k] for k in (
                    "start", "end", *(["probability"] if "word" in a else []))), where)

        wav = folder / "app" / ("audio_dialogue.wav" if separated else "audio.wav")
        samples, sr = audio.load_wav(wav)
        segment_dirs = sorted((folder / "segments").iterdir())
        check("one directory per segment", len(segment_dirs) == len(spoken), where)
        rows = [read_json(d / "stages.json") for d in segment_dirs]
        for path, row, seg, out in zip(segment_dirs, rows, spoken, analysis["segments"]):
            at = f"{where}/{path.name}"
            chunk = read_npy(path / "audio.npy")
            check("window", (row["i0"], row["i1"], row["t0"]) == (
                max(0, int((seg["start"] - app.SEG_PAD) * sr)),
                min(len(samples), int((seg["end"] + app.SEG_PAD) * sr)), row["i0"] / sr), at)
            equal("window audio", chunk, samples[row["i0"]:row["i1"]], at)
            values = read_npy(path / "input_values.npy")
            check("input_values shape", values.shape == (1, len(chunk)), at)
            check("input_values standardized",
                  abs(values.mean()) < 1e-3 and abs(values.std() - 1) < 1e-2, at)
            log_probs = read_npy(path / "log_probs.npy")
            check("log_probs shape", log_probs.shape == (row["frames"], row["classes"]), at)
            check("log_probs normalized",
                  np.abs(np.exp(log_probs.astype(float)).sum(axis=1) - 1).max() < 1e-4, at)
            lp = torch.from_numpy(log_probs)
            equal("align_blank", engine.for_alignment(lp)[:, engine.blank_id].numpy(),
                  read_npy(path / "align_blank.npy"), at)
            same("greedy phones", engine.greedy_phones(chunk, t_offset=row["t0"], log_probs=lp),
                 row["greedy_phones"], at)
            same("greedy phones", phones_timit.merge_units(row["greedy_units"]),
                 row["greedy_phones"], at)
            same("forced alignment", align_canonical.align_words(
                engine, chunk, seg["words"], t_offset=row["t0"], log_probs=lp),
                row["canonical_words"], at)
            check("spans match targets", row["fallback"] or
                  [s["id"] for s in row["spans"]] == [t["id"] for t in row["targets"]], at)
            same("keep window", app._keep_window(seg, row["canonical_words"]),
                 row["keep_window"], at)
            same("kept", app._kept(row["greedy_phones"], *row["keep_window"]), row["kept"], at)
            same("buckets", assign_real_to_words(row["realized"], row["detect_input"]["words"]),
                 row["buckets"], at)
            same("detect", phenomena.detect(**row["detect_input"]), row["detect_output"], at)
            same("rhythm", prosody.rhythm(row["detect_output"]), row["rhythm"], at)
            same("analysis.json agrees", [w["phenomena"] for w in row["detect_output"]],
                 [w["phenomena"] for w in out["words"]], at)
            same("analysis.json agrees", row["rhythm"], out["rhythm"], at)
        realized = [row["kept"] for row in rows]
        for i in range(len(rows) - 1):
            cut = app._segment_boundary(spoken[i], rows[i]["canonical_words"], spoken[i + 1],
                                        rows[i + 1]["canonical_words"])
            check("cut", cut == rows[i]["cut_after"], f"{where} {i}")
            realized[i], realized[i + 1] = app._dedupe_overlap(realized[i], realized[i + 1], cut)
        same("deduplicated phones", realized, [row["realized"] for row in rows], where)

        track = folder / "prosody"
        recorded = read_json(track / "prosody.json")
        extractor = prosody.ProsodyExtractor(
            wav, spans=[(s["start"], s["end"]) for s in transcript["segments"]])
        equal("F0 track", extractor.f0, read_npy(track / "f0_final.npy"), where)
        equal("F0 track", extractor.f0_times, read_npy(track / "f0_times.npy"), where)
        equal("intensity", extractor.intensity, read_npy(track / "intensity_db.npy"), where)
        same("F0 ranges", extractor.ranges, recorded["ranges"], where)
        for i, (row, kept, out) in enumerate(zip(rows, recorded["segments"],
                                                 analysis["segments"])):
            words = row["detect_output"]
            same("f0_stats", extractor.segment_stats(kept["start"], kept["end"]),
                 kept["f0_stats"], f"{where} {i}")
            same("prominence", extractor.word_prominence(words), kept["prominence"],
                 f"{where} {i}")
            same("intonation units", extractor.intonation_units(words, seg_end=kept["end"]),
                 kept["intonation_units"], f"{where} {i}")
            for key in ("f0_stats", "f0_track", "prominence", "intonation_units"):
                check("analysis.json agrees", kept[key] == out[key], f"{where} {i} {key}")

        if separated:
            stem = folder / "separation"
            info = read_json(stem / "separation.json")
            mix = read_npy(stem / "decode_44k.npy")
            check("separation shapes", mix.shape == (2, info["frames"])
                  and read_npy(stem / "speech_44k.npy").shape == (info["frames"],), where)
            check("separation statistics",
                  separation._mono_stats(mix) == (info["mean"], info["std"]), where)
            written = np.clip(read_npy(stem / "speech_16k.npy"), -1, 1)
            check("audio_dialogue.wav", written.shape == samples.shape
                  and np.abs(written - samples).max() <= 1 / 32768, where)


# --- function cases ----------------------------------------------------------------------------
def cases() -> None:
    from phonotrainer import (diff, learner_audio, metrics, numerals, phenomena, phones_timit,
                              prosody)
    from phonotrainer import pipeline as app

    modules = {"diff": diff, "learner_audio": learner_audio, "metrics": metrics,
               "numerals": numerals, "phenomena": phenomena, "phones_timit": phones_timit,
               "prosody": prosody, "pipeline": app}

    def extractor(state: dict):
        out = object.__new__(prosody.ProsodyExtractor)
        out.f0_times, out.f0 = nan_array(state["f0_times"]), nan_array(state["f0"])
        out.int_times = nan_array(state["intensity_times"])
        out.intensity = nan_array(state["intensity"])
        out.ranges = state["ranges"]
        return out

    summary = read_json(out_dir() / "cases" / "summary.json")
    check("the test suite passed", summary["exit_status"] == 0)
    for path in sorted((out_dir() / "cases").glob("*.json")):
        if path.name == "summary.json":
            continue
        owner, name = path.stem.removeprefix("random.").split(".")
        recorded = read_json(path)
        check("case counts", path.name.startswith("random.")
              or summary["cases"][path.stem] == len(recorded), path.name)
        for k, case in enumerate(recorded):
            args = dict(case["args"])
            if "extractor" in args:
                subject = extractor(args.pop("extractor"))
                call = (getattr(subject, name) if owner == "prosody_extractor"
                        else lambda subject=subject, **kw: learner_audio.measure(subject, **kw))
            else:
                function = getattr(modules[owner], name, None) or getattr(modules[owner], f"_{name}")
                for key in ("f0", "times", "hz"):
                    if name in ("fold_octave_errors", "speech_span") and key in args:
                        args[key] = nan_array(args[key])
                if name == "speech_span":
                    args["sounding"] = np.array(args["sounding"], dtype=bool)
                call = function
            try:
                got = plain(call(**args))
            except Exception as exc:
                check(f"cases/{path.stem}", case.get("raises") == type(exc).__name__,
                      f"{k}: {type(exc).__name__}: {exc}")
            else:
                check(f"cases/{path.stem}", "result" in case and got == case["result"], str(k))


# --- tables ---------------------------------------------------------------------------------------
def tables() -> None:
    from phonotrainer import canonical, diff, ipa_maps, numerals, phones_timit

    folder = out_dir() / "tables"
    costs = read_json(folder / "phone_cost.json")
    reduces = read_json(folder / "reduces_vowel.json")
    names = costs["phones"]
    check("inventory covered", ipa_maps.ENGLISH_INVENTORY <= set(names))
    for i, a in enumerate(names):
        for j, b in enumerate(names):
            check("phone_cost", costs["cost"][i][j] == diff.phone_cost(a, b)
                  and costs["is_native_shift"][i][j] == diff.is_native_shift(a, b), f"{a} {b}")
            check("reduces_vowel", (reduces["plain"][i][j], reduces["weak_form_word"][i][j])
                  == (ipa_maps.reduces_vowel(a, b), ipa_maps.reduces_vowel(a, b, True)), f"{a} {b}")
    # every symbol the recorded words hold has to be priced in the table
    seen = {p["phone"] for path in (out_dir() / "cases").glob("*phenomena.detect.json")
            for case in read_json(path) for w in case["args"]["words"]
            for p in (*w["canonical"], *w["real"])}
    check("symbols of the cases covered", seen <= set(names), str(seen - set(names)))
    words = read_json(folder / "dict_pronunciation.json")
    check("dictionary size", len(words) >= 3000 and sum(r["oov"] for r in words) >= 300)
    for row in words:
        found = canonical.dict_pronunciation(row["word"])
        check("dict_pronunciation", all(found[k] == row[k] for k in ("arpabet", "ipa", "oov"))
              and phones_timit.arpabet_to_timit(row["arpabet"]) == row["timit"], row["word"])
    for row in read_json(folder / "g2p_predict.json"):
        same("g2p predict", canonical._g2p().predict(row["word"]), row["predict"], row["word"])
    rows = read_json(folder / "numerals.json")
    check("numeral lists", len(rows) >= 150)
    for row in rows:
        try:
            got = numerals.expand_tokens(list(row["tokens"]))
        except Exception as exc:
            check("numerals", row.get("raises") == type(exc).__name__, str(row["tokens"]))
        else:
            check("numerals", row.get("result", ...) == got, str(row["tokens"]))


# --- Praat and the learner module --------------------------------------------------------------------
def praat() -> None:
    import parselmouth

    folder = out_dir() / "praat" / "synthetic"
    for row in read_json(out_dir() / "praat" / "synthetic.json"):
        samples = read_npy(folder / f"{row['name']}_samples.npy")
        sound = parselmouth.Sound(samples, sampling_frequency=row["sample_rate"],
                                  start_time=row["xmin"])
        for made in row["pitch"]:
            at = f"{row['name']} {made['floor']}-{made['ceiling']}"
            try:
                pitch = sound.to_pitch(time_step=0.01, pitch_floor=made["floor"],
                                       pitch_ceiling=made["ceiling"])
            except parselmouth.PraatError:
                check("praat pitch", "raises" in made, at)
                continue
            base = made["files"]
            equal("praat pitch", pitch.xs(), read_npy(folder / f"{base}_times.npy"), at)
            for key in ("frequency", "strength"):
                equal("praat pitch", pitch.selected_array[key],
                      read_npy(folder / f"{base}_{key}.npy"), at)
            shape = read_npy(folder / f"{base}_candidates.npy").shape
            check("praat candidates", shape[1:] == (made["frames"], 2), at)
        if "raises" in row["intensity"]:
            continue
        intensity = sound.to_intensity(time_step=0.01, minimum_pitch=65.0)
        equal("praat intensity", intensity.values[0],
              read_npy(folder / f"{row['name']}_intensity_db.npy"), row["name"])


def learner() -> None:
    from phonotrainer import learner_audio

    takes = read_json(out_dir() / "learner" / "takes.json")
    for row in read_json(out_dir() / "learner" / "pairs.json"):
        wav = stages.run_dir(row["native_clip"], False) / "app" / "audio.wav"
        at = f"{row['native_clip']} {row['take']}"
        same("learner native", learner_audio.measure_native(
            wav, row["start"], row["end"], turn=tuple(row["turn"])), row["native"], at)
        if row["compare"] is None:
            check("learner refusals", row["take_error"] == takes[row["take"]]["error"], at)
            continue
        same("learner compare", learner_audio.compare(row["native"], takes[row["take"]]["measure"]),
             row["compare"], at)


def main() -> None:
    require_app()
    for step in (files, tables, cases, praat, learner, pipeline):
        before = len(problems)
        step()
        print(f"{step.__name__}: {len(problems) - before} problems", flush=True)
    for kind, count in checks.items():
        print(f"  {count:6d}  {kind}")
    if problems:
        print("\n".join(problems[:40]))
        sys.exit(f"{len(problems)} of {sum(checks.values())} checks failed")
    print(f"all {sum(checks.values())} checks passed")


if __name__ == "__main__":
    main()
