# SPDX-License-Identifier: GPL-3.0-or-later
"""pytest plugin: record what the application's test suite passes to its functions.

cases.py loads it with `-p capture_plugin`, before any test module is imported, so
that `from phonotrainer.x import f` in the tests already finds the recording version.
Arguments are copied before the call (some functions change what they are given), and
equal calls are kept once.
"""

from __future__ import annotations

import functools
import importlib
import inspect
import json
import os
from pathlib import Path

from common import plain, write_json

FUNCTIONS = {
    "phonotrainer.diff": ("align_word", "assign_real_to_words"),
    "phonotrainer.phones_timit": ("merge_units", "arpabet_to_timit"),
    "phonotrainer.numerals": ("expand_tokens",),
    "phonotrainer.phenomena": ("detect",),
    "phonotrainer.prosody": ("fold_octave_errors", "contour_label", "split_units", "unit_type",
                             "rhythm", "rhythm_summary", "peak_index"),
    "phonotrainer.metrics": ("compute", "aggregate", "nucleus_counts", "dict_tokens",
                             "flapping_context", "syllabic_n_context", "final_t_after_vowel"),
    "phonotrainer.learner_audio": ("compare", "speech_span"),
    "phonotrainer.pipeline": ("_keep_window", "_segment_boundary", "_dedupe_overlap"),
}
METHODS = ("segment_stats", "f0_track", "final_slope", "intonation_units", "prominence_cues",
           "word_prominence")

_cases: dict[str, list[dict]] = {}
_seen: set[str] = set()
_skipped: dict[str, int] = {}


def _test() -> str:
    return os.environ.get("PYTEST_CURRENT_TEST", "").rsplit(" ", 1)[0].replace("\\", "/")


def _record(name: str, arguments, run):
    """Run `run()`; keep the case when its arguments are data and not seen before."""
    try:
        case = {"test": _test(), "args": plain(arguments)}
        key = name + json.dumps(case["args"], sort_keys=True, ensure_ascii=False)
    except TypeError:                     # a function, an engine… : not a data case
        _skipped[name] = _skipped.get(name, 0) + 1
        return run()
    try:
        result = run()
    except Exception as exc:
        case["raises"] = type(exc).__name__
        raise
    else:
        case["result"] = plain(result)
        return result
    finally:
        if key not in _seen and ("raises" in case or "result" in case):
            _seen.add(key)
            _cases.setdefault(name, []).append(case)


def _recording(name: str, function):
    signature = inspect.signature(function)

    @functools.wraps(function)
    def wrapper(*args, **kwargs):
        try:
            bound = signature.bind(*args, **kwargs)
        except TypeError:
            return function(*args, **kwargs)
        bound.apply_defaults()
        return _record(name, bound.arguments, lambda: function(*args, **kwargs))

    return wrapper


def _state(extractor) -> dict:
    """All that the methods of a ProsodyExtractor read."""
    return {"f0_times": extractor.f0_times, "f0": extractor.f0,
            "intensity_times": extractor.int_times, "intensity": extractor.intensity,
            "ranges": extractor.ranges}


def _recording_method(name: str, function):
    signature = inspect.signature(function)

    @functools.wraps(function)
    def wrapper(self, *args, **kwargs):
        bound = signature.bind(self, *args, **kwargs)
        bound.apply_defaults()
        arguments = {k: v for k, v in bound.arguments.items() if k != "self"}
        return _record(name, {"extractor": _state(self), **arguments},
                       lambda: function(self, *args, **kwargs))

    return wrapper


def pytest_configure(config):
    # modules in dependency order: a later one imports the earlier one's functions by name
    for module_name, names in FUNCTIONS.items():
        module = importlib.import_module(module_name)
        for name in names:
            original = getattr(module, name)
            setattr(module, name, _recording(f"{module_name.split('.')[1]}.{name.lstrip('_')}",
                                             original))
    from phonotrainer import learner_audio
    from phonotrainer.prosody import ProsodyExtractor

    for name in METHODS:
        setattr(ProsodyExtractor, name,
                _recording_method(f"prosody_extractor.{name}", getattr(ProsodyExtractor, name)))
    measure = learner_audio.measure

    def recorded_measure(extractor, start, end):
        return _record("learner_audio.measure",
                       {"extractor": _state(extractor), "start": start, "end": end},
                       lambda: measure(extractor, start, end))

    learner_audio.measure = recorded_measure


def pytest_sessionfinish(session, exitstatus):
    folder = Path(os.environ["PARITY_CASES"])
    for name, cases in sorted(_cases.items()):
        write_json(folder / f"{name}.json", cases)
    write_json(folder / "summary.json", {
        "exit_status": int(exitstatus),
        "tests_failed": session.testsfailed,
        "cases": {name: len(cases) for name, cases in sorted(_cases.items())},
        "skipped_calls_with_non_data_arguments": dict(sorted(_skipped.items()))})
