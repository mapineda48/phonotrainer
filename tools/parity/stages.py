# SPDX-License-Identifier: GPL-3.0-or-later
"""Run the application's own pipeline on every clip and record each stage.

`pipeline.analyze` runs unmodified. The functions it calls are wrapped for the
duration of the run, and every wrapper hands the original's result back untouched, so
the recorded stages and the final analysis.json come from the same execution.
"""

from __future__ import annotations

import contextlib
import dataclasses
import functools
import sys
from pathlib import Path
from types import SimpleNamespace

import numpy as np

from common import (clips_dir, fresh_dir, out_dir, patched, plain, read_json, require_app,
                    write_json, write_npy)

ENGINE = "timit61"
WHISPER = "small"
# Separation is off for every clip and additionally on for these.
SEPARATED = ("music_mix", "ls_1462-170142-0008")

APP_FILES = {"transcript.json", "canonical.json", "phones_real.json", "analysis.json",
             "report.html", "audio.wav", "audio_dialogue.wav"}
SEGMENT_KEYS = (
    "index", "i0", "i1", "sample_rate", "t0", "frames", "classes", "frame_duration",
    "greedy_units", "greedy_phones", "targets", "spans", "alignment_error", "fallback",
    "canonical_units", "canonical_words", "keep_window", "kept", "cut_after", "realized",
    "buckets", "detect_input", "detect_output", "rhythm")


def runs() -> list[tuple[str, bool]]:
    names = list(read_json(clips_dir() / "index.json"))
    return [(name, False) for name in names] + [(name, True) for name in SEPARATED]


def run_dir(name: str, separated: bool) -> Path:
    return out_dir() / "pipeline" / name / ("sep-on" if separated else "sep-off")


@functools.lru_cache(maxsize=1)
def shared_engine():
    from phonotrainer.phones_real import build_engine

    return build_engine(ENGINE)


def without_metadata_errors(original):
    """faster-whisper 1.2.1 passes `metadata_errors` to av.open(), which PyAV 19 no longer
    takes: with both installed, the application fails on every file. The argument only
    said how to decode broken metadata tags, so dropping it leaves the audio as it was."""
    def open(*args, metadata_errors=None, **kwargs):
        return original(*args, **kwargs)
    return open


class Recorder:
    """What the wrappers saw during one run of pipeline.analyze."""

    def __init__(self, folder: Path):
        self.folder = folder
        self.samples = None
        self.segments: list[dict] = []       # one per Whisper segment, in order
        self.vad = None
        self.asr: dict = {}
        self.separation: dict = {}
        self.prosody: dict = {}
        self.pass2 = -1                      # segment index of the second pass
        self.context: list | None = None     # where merge_units' input is being kept
        self.errors: list[str] = []

    @property
    def current(self) -> dict:
        return self.segments[-1]

    def segment_dir(self, index: int) -> Path:
        return self.folder / "segments" / f"{index:03d}"

    def _next(self, key: str, value) -> dict:
        """Store `value` in the first segment that has no `key` yet."""
        segment = next(s for s in self.segments if key not in s)
        segment[key] = value
        return segment

    # --- ASR ---------------------------------------------------------------------------
    def whisper_transcribe(self, original):
        def transcribe(model, audio, **options):
            segments, info = original(model, audio, **options)
            segments = list(segments)
            self.asr = {
                "options": options,
                "language": info.language,
                "language_probability": info.language_probability,
                "duration": info.duration,
                "duration_after_vad": info.duration_after_vad,
                "vad_options": dataclasses.asdict(info.vad_options),
                "vad_speech_samples": self.vad,
                "segments": [{
                    "id": s.id, "seek": s.seek, "start": s.start, "end": s.end,
                    "text": s.text, "tokens": s.tokens, "temperature": s.temperature,
                    "avg_logprob": s.avg_logprob, "compression_ratio": s.compression_ratio,
                    "no_speech_prob": s.no_speech_prob,
                    "words": [{"word": w.word, "start": w.start, "end": w.end,
                               "probability": w.probability} for w in s.words or []],
                } for s in segments],
            }
            return iter(segments), info
        return transcribe

    def speech_timestamps(self, original):
        def get_speech_timestamps(*args, **kwargs):
            found = original(*args, **kwargs)
            self.vad = plain(found)
            return found
        return get_speech_timestamps

    # --- pass 1: acoustics ---------------------------------------------------------------
    def load_wav(self, original):
        def load_wav(path):
            self.samples, sr = original(path)
            return self.samples, sr
        return load_wav

    def log_probs(self, original):
        def log_probs(audio):
            lp = original(audio)
            # `audio` is a view of the samples: its offset is the segment's i0
            offset = (audio.__array_interface__["data"][0]
                      - self.samples.__array_interface__["data"][0])
            i0, rest = divmod(offset, self.samples.itemsize)
            i1 = i0 + len(audio)
            if rest or not np.array_equal(self.samples[i0:i1], audio):
                self.errors.append("could not locate the segment's window")
            index = len(self.segments)
            write_npy(self.segment_dir(index) / "audio.npy", audio, "<f4")
            write_npy(self.segment_dir(index) / "log_probs.npy", lp.numpy(), "<f4")
            self.segments.append({"index": index, "i0": i0, "i1": i1, "sample_rate": 16000,
                                  "frames": int(lp.shape[0]), "classes": int(lp.shape[1])})
            return lp
        return log_probs

    def feature_extractor(self, original):
        def extract(audio, **kwargs):
            out = original(audio, **kwargs)
            # called from inside log_probs(), which has not added its segment yet
            write_npy(self.segment_dir(len(self.segments)) / "input_values.npy",
                      out.input_values.numpy(), "<f4")
            return out
        return extract

    def for_alignment(self, original):
        def for_alignment(log_probs):
            lp = original(log_probs)
            write_npy(self.segment_dir(self.current["index"]) / "align_blank.npy",
                      lp[:, shared_engine().blank_id].numpy(), "<f4")
            return lp
        return for_alignment

    def align_words(self, original):
        from phonotrainer.canonical import canonical_source

        def align_words(engine, audio, words, t_offset=0.0, log_probs=None):
            segment = self.current
            segment.update(
                t0=t_offset, spans=None, alignment_error=None, canonical_units=[],
                frame_duration=engine.frame_duration(len(audio), log_probs.size(0)),
                targets=[{"word": k, "id": i, "label": engine.id_to_label[i]}
                         for k, w in enumerate(words)
                         for i in engine.word_ids(
                             canonical_source(w["word"], w.get("canonical_text")))])
            self.context = segment["canonical_units"]
            try:
                out = original(engine, audio, words, t_offset=t_offset, log_probs=log_probs)
            finally:
                self.context = None
            segment["canonical_words"] = plain(out)
            segment["fallback"] = any(w["fallback"] for w in out)
            return out
        return align_words

    def forced_align(self, original):
        def forced_align(log_probs, targets, *args, **kwargs):
            try:
                aligned, scores = original(log_probs, targets, *args, **kwargs)
            except Exception as exc:
                self.current["alignment_error"] = f"{type(exc).__name__}: {exc}"
                raise
            folder = self.segment_dir(self.current["index"])
            write_npy(folder / "align_path.npy", aligned[0].numpy(), "<i4")
            write_npy(folder / "align_scores.npy", scores[0].numpy(), "<f4")
            return aligned, scores
        return forced_align

    def merge_tokens(self, original):
        def merge_tokens(tokens, scores, *args, **kwargs):
            spans = original(tokens, scores, *args, **kwargs)
            labels = shared_engine().id_to_label
            self.current["spans"] = [
                {"id": int(s.token), "label": labels[int(s.token)],
                 "start_frame": int(s.start), "end_frame": int(s.end), "score": float(s.score)}
                for s in spans]
            return spans
        return merge_tokens

    def greedy_phones(self, original):
        def greedy_phones(audio, t_offset=0.0, log_probs=None):
            self.current["greedy_units"] = self.context = []
            try:
                out = original(audio, t_offset=t_offset, log_probs=log_probs)
            finally:
                self.context = None
            self.current["greedy_phones"] = plain(out)
            return out
        return greedy_phones

    def merge_units(self, original):
        def merge_units(units):
            if self.context is not None:
                self.context.extend(plain(units))
            return original(units)
        return merge_units

    # --- between the passes ----------------------------------------------------------------
    def keep_window(self, original):
        def _keep_window(seg, canon_words):
            window = original(seg, canon_words)
            self._next("keep_window", plain(window))
            return window
        return _keep_window

    def kept(self, original):
        def _kept(phones, lo, hi):
            out = original(phones, lo, hi)
            self._next("kept", plain(out))
            return out
        return _kept

    def dedupe_overlap(self, original):
        def _dedupe_overlap(prev, nxt, cut, **kwargs):
            out = original(prev, nxt, cut, **kwargs)
            segment = self._next("cut_after", cut)
            segment["realized"] = plain(out[0])
            self.segments[segment["index"] + 1]["realized"] = plain(out[1])
            return out
        return _dedupe_overlap

    # --- pass 2: words, phenomena, prosody ---------------------------------------------------
    def assign_real_to_words(self, original):
        def assign_real_to_words(real_phones, word_spans, *args, **kwargs):
            self.pass2 += 1
            segment = self.segments[self.pass2]
            # a clip of one segment has no neighbor to dedupe against
            segment.setdefault("realized", segment["kept"])
            if segment["realized"] != plain(real_phones):
                self.errors.append(f"segment {self.pass2}: realized phones out of step")
            out = original(real_phones, word_spans, *args, **kwargs)
            segment["buckets"] = plain(out)
            return out
        return assign_real_to_words

    def detect(self, original):
        def detect(words, first_in_segment=True, narrow=False):
            segment = self.segments[self.pass2]
            segment["detect_input"] = {"words": plain(words), "narrow": narrow,
                                       "first_in_segment": first_in_segment}
            out = original(words, first_in_segment=first_in_segment, narrow=narrow)
            segment["detect_output"] = plain(out)
            return out
        return detect

    def rhythm(self, original):
        def rhythm(words):
            out = original(words)
            self.segments[self.pass2]["rhythm"] = plain(out)
            return out
        return rhythm

    def extractor_class(self, original):
        return functools.partial(_recording_extractor(original), self)

    # --- separation ----------------------------------------------------------------------------
    def mono_stats(self, original):
        def _mono_stats(mix, *args, **kwargs):
            mean, std = original(mix, *args, **kwargs)
            self.separation.update(sample_rate=44100, frames=int(mix.shape[-1]),
                                   mean=mean, std=std)
            write_npy(self.folder / "separation" / "decode_44k.npy", np.array(mix), "<f4")
            return mean, std
        return _mono_stats

    def resample(self, original):
        def resample(waveform, orig_freq, new_freq, *args, **kwargs):
            out = original(waveform, orig_freq, new_freq, *args, **kwargs)
            write_npy(self.folder / "separation" / "speech_44k.npy", waveform.numpy(), "<f4")
            write_npy(self.folder / "separation" / "speech_16k.npy", out.numpy(), "<f4")
            return out
        return resample


def _recording_extractor(base):
    """A ProsodyExtractor that keeps every pitch pass and every per-segment result."""

    class RecordingExtractor(base):
        def __init__(self, recorder: Recorder, wav_path, spans=None):
            self._record = recorder
            self._folder = recorder.folder / "prosody"
            self._passes: list[dict] = []
            self._turns: list[dict] = []
            self._slopes: list[dict] = []
            super().__init__(wav_path, spans=spans)
            write_npy(self._folder / "f0_times.npy", self.f0_times, "<f8")
            write_npy(self._folder / "f0_final.npy", self.f0, "<f8")
            write_npy(self._folder / "intensity_times.npy", self.int_times, "<f8")
            write_npy(self._folder / "intensity_db.npy", self.intensity, "<f8")
            recorder.prosody = {
                "sound": {"xmin": self.snd.xmin, "xmax": self.snd.xmax, "nx": self.snd.nx,
                          "dx": self.snd.dx, "x1": self.snd.x1},
                "passes": self._passes, "turns": self._turns,
                "ranges": plain(self.ranges), "segments": []}

        def _segment(self) -> dict:
            return self._record.prosody["segments"][-1]

        def _pitch(self, snd, floor, ceiling):
            times, f0 = base._pitch(snd, floor, ceiling)
            # the application drops the strengths: the same analysis again, to keep them
            pitch = snd.to_pitch(time_step=0.01, pitch_floor=floor, pitch_ceiling=ceiling)
            again = pitch.selected_array["frequency"]
            if not np.array_equal(np.where(again == 0, np.nan, again), f0, equal_nan=True):
                self._record.errors.append("two identical pitch analyses differ")
            k = len(self._passes)
            for kind, values in (("times", times), ("f0", f0),
                                 ("strength", pitch.selected_array["strength"])):
                write_npy(self._folder / f"pass_{k:03d}_{kind}.npy", values, "<f8")
            self._passes.append({
                "index": k, "floor": float(floor), "ceiling": float(ceiling),
                "xmin": snd.xmin, "xmax": snd.xmax, "nx": snd.nx, "x1": snd.x1,
                "frames": len(times)})
            return times, f0

        def _retrack(self, first_pass, t0, t1):
            from phonotrainer import prosody

            before = len(self._passes)
            super()._retrack(first_pass, t0, t1)
            mask = (self.f0_times >= t0) & (self.f0_times <= t1)
            folded = prosody.fold_octave_errors(first_pass[mask], self.f0_times[mask])
            k = len(self._turns)
            write_npy(self._folder / f"turn_{k:03d}_folded_f0.npy", folded, "<f8")
            voiced = folded[~np.isnan(folded)]
            self._turns.append({
                "index": k, "start": t0, "end": t1, "frames": int(mask.sum()),
                "voiced": len(voiced),
                "quartiles": plain(np.percentile(voiced, [25, 75])) if len(voiced) else None,
                "pass": before if len(self._passes) > before else None})

        def final_slope(self, t0, t1, *args, **kwargs):
            slope = super().final_slope(t0, t1, *args, **kwargs)
            self._slopes.append({"t0": t0, "t1": t1, "slope_st": slope})
            return slope

        def segment_stats(self, t0, t1):
            self._slopes = []
            out = super().segment_stats(t0, t1)
            self._record.prosody["segments"].append(
                {"start": t0, "end": t1, "f0_stats": plain(out),
                 "f0_stats_slopes": plain(self._slopes)})
            return out

        def f0_track(self, t0, t1):
            out = super().f0_track(t0, t1)
            self._segment()["f0_track"] = plain(out)
            return out

        def prominence_cues(self, words):
            out = super().prominence_cues(words)
            self._segment()["prominence_cues"] = {
                "f0_st": plain(out[0]), "intensity_db": plain(out[1]),
                "seconds_per_phone": plain(out[2])}
            return out

        def word_prominence(self, words):
            out = super().word_prominence(words)
            self._segment()["prominence"] = plain(out)
            return out

        def intonation_units(self, words, seg_end=None):
            self._slopes = []
            out = super().intonation_units(words, seg_end=seg_end)
            self._segment().update(intonation_units=plain(out),
                                   intonation_unit_slopes=plain(self._slopes))
            return out

    return RecordingExtractor


@contextlib.contextmanager
def recording(recorder: Recorder):
    import av
    import faster_whisper
    import faster_whisper.transcribe
    import torchaudio.functional as F

    from phonotrainer import phones_timit, pipeline, separation

    engine = shared_engine()
    # meta.dialogue_separation.seconds is wall-clock time: frozen, so that a rerun
    # writes the same analysis.json
    clock = SimpleNamespace(monotonic=lambda: 0.0)
    with contextlib.ExitStack() as stack:
        for owner, name, make in (
            (av, "open", without_metadata_errors),
            (faster_whisper.WhisperModel, "transcribe", recorder.whisper_transcribe),
            (faster_whisper.transcribe, "get_speech_timestamps", recorder.speech_timestamps),
            (pipeline, "build_engine", lambda _: lambda *args, **kwargs: engine),
            (pipeline, "load_wav", recorder.load_wav),
            (engine, "log_probs", recorder.log_probs),
            (engine, "feature_extractor", recorder.feature_extractor),
            (engine, "for_alignment", recorder.for_alignment),
            (engine, "greedy_phones", recorder.greedy_phones),
            (phones_timit, "merge_units", recorder.merge_units),
            (pipeline, "align_words", recorder.align_words),
            (F, "forced_align", recorder.forced_align),
            (F, "merge_tokens", recorder.merge_tokens),
            (F, "resample", recorder.resample),
            (pipeline, "_keep_window", recorder.keep_window),
            (pipeline, "_kept", recorder.kept),
            (pipeline, "_dedupe_overlap", recorder.dedupe_overlap),
            (pipeline, "assign_real_to_words", recorder.assign_real_to_words),
            (pipeline.phenomena, "detect", recorder.detect),
            (pipeline, "rhythm", recorder.rhythm),
            (pipeline, "ProsodyExtractor", recorder.extractor_class),
            (separation, "time", lambda _: clock),
            (separation, "_mono_stats", recorder.mono_stats),
        ):
            stack.enter_context(patched(owner, name, make))
        yield


def export(name: str, separated: bool) -> dict:
    from phonotrainer import pipeline

    folder = fresh_dir(run_dir(name, separated))
    app = folder / "app"
    recorder = Recorder(folder)
    with recording(recorder):
        analysis = pipeline.analyze(clips_dir() / f"{name}.wav", app, phone_engine=ENGINE,
                                    whisper_model=WHISPER, separate_dialogue=separated)
    if recorder.errors:
        raise RuntimeError(f"{name}: {recorder.errors}")
    unexpected = {p.name for p in app.iterdir()} - APP_FILES
    if unexpected:
        raise RuntimeError(f"{name}: unexpected output {unexpected}")

    write_json(folder / "asr_raw.json", recorder.asr)
    write_json(folder / "segments_spoken.json", pipeline._with_spoken_numerals(
        read_json(app / "transcript.json")["segments"]))
    for segment in recorder.segments:
        segment.setdefault("cut_after", None)         # the last one hands over to nobody
        if set(segment) != set(SEGMENT_KEYS):
            raise RuntimeError(f"{name}: segment {segment['index']}: "
                               f"{set(segment) ^ set(SEGMENT_KEYS)}")
        write_json(recorder.segment_dir(segment["index"]) / "stages.json",
                   {key: segment[key] for key in SEGMENT_KEYS})
    write_json(folder / "prosody" / "prosody.json", recorder.prosody)
    if separated:
        dialogue = analysis["meta"]["dialogue_separation"]
        if not dialogue["applied"]:
            raise RuntimeError(f"{name}: separation was not applied: {dialogue}")
        write_json(folder / "separation" / "separation.json", recorder.separation)
    return {"segments": len(recorder.segments),
            "words": sum(len(s["words"]) for s in analysis["segments"]),
            "fallbacks": sum(s["fallback"] for s in recorder.segments),
            "temperatures": sorted({s["temperature"] for s in recorder.asr["segments"]})}


def main(only: list[str]) -> None:
    require_app()
    if not only:
        fresh_dir(out_dir() / "pipeline")
    engine = shared_engine()
    write_json(out_dir() / "pipeline" / "vocabulary.json", {
        "labels": [engine.id_to_label[i] for i in range(len(engine.id_to_label))],
        "blank_id": engine.blank_id, "silence_ids": engine._silence_ids})
    for name, separated in runs():
        if only and name not in only:
            continue
        info = export(name, separated)
        print(f"{name} separation={'on' if separated else 'off'}: {info}", flush=True)


if __name__ == "__main__":
    main(sys.argv[1:])
