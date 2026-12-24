# SPDX-License-Identifier: GPL-3.0-or-later
"""Tables of the application's pure functions: phone costs, phone classes, dictionary
pronunciations, numerals, and forced alignment over synthetic emissions."""

from __future__ import annotations

import random

import numpy as np

from common import HERE, SEED, fresh_dir, out_dir, plain, require_app, write_json, write_npy
from numeral_cases import token_lists

DICTIONARY_WORDS = 3000
PSEUDO_WORDS = 130

# Raw words as Whisper writes them, and inputs whose cleaning is easy to get wrong.
RAW_WORDS = (
    "Water,", "\"Hello\"", "don't.", "Don’t", "'Em", "(the)", "O'Clock", "A", "I'm", "U.S.",
    "e.g.", "Mr.", "naïve", "café", "résumé", "Beyoncé", "twenty-one", "ninety-nine",
    "up-to-date", "x-ray", "'", "''", "-", "...", "%", "9", "9.30.", "$5", "", " ", "rock'n'roll",
    "'cause", "’cause", "cause", "ma'am", "AT&T", "R&B", "mp3", "COVID-19", "ÉCOLE", "don''t",
    "the.", "THE", "read", "lead", "live", "wind", "object", "ok", "OK", "okay",
    # sources of several words: a numeral's spoken form after canonical_source()
    "nine thirty", "twenty one", "nine o'clock", "five dollars", "fifty percent",
    "nineteen ninety nine", "one hundred twenty five", "covid nineteen", "f sixteen", "to a",
    "o'clock", "nine  thirty", " nine", "' nine", "can not",
)


def word_list(name: str) -> list[str]:
    lines = (HERE / name).read_text(encoding="utf-8").splitlines()
    return [w for line in lines if not line.startswith("#") for w in line.split()]


# --- phones ----------------------------------------------------------------------------
def symbols() -> list[str]:
    """Every phone symbol the rules can compare: the closed inventory, what the TIMIT
    engine emits, the dictionary's IPA, the first elements of diphthongs (the rules
    price "a", "o" and "e", which are outside the inventory) and the keys of the cost
    tables."""
    from phonotrainer import diff, ipa_maps, phones_timit

    found = set(ipa_maps.ENGLISH_INVENTORY)
    found |= set(phones_timit.TIMIT_TO_IPA.values()) | set(phones_timit.CLOSURES.values())
    found |= set(ipa_maps.ARPABET_TO_IPA.values()) | set(ipa_maps.FIRST_ELEMENT.values())
    found |= set(ipa_maps.UNRELEASED) | set(ipa_maps.SYLLABIC) | ipa_maps.SCHWA_LIKE
    found |= {p for pair in diff.NATIVE_SHIFTS for p in pair}
    return sorted(found)


def phone_tables() -> None:
    from phonotrainer import diff, ipa_maps, metrics, prosody

    folder = out_dir() / "tables"
    names = symbols()
    distance = diff._panphon_distance()
    write_json(folder / "phones.json", [{
        "phone": p,
        "in_inventory": p in ipa_maps.ENGLISH_INVENTORY,
        "panphon": ipa_maps.normalize_for_panphon(p),
        "panphon_segments": distance.fm.ipa_segs(ipa_maps.normalize_for_panphon(p)),
        "is_vowel": ipa_maps.is_vowel(p),
        "is_schwa_like": ipa_maps.is_schwa_like(p),
        "is_full_vowel": ipa_maps.is_full_vowel(p),
        "is_consonant": ipa_maps.is_consonant(p),
        "is_nucleus": prosody._is_nucleus(p),
        "is_syllabic": metrics._is_syllabic(p),
        "is_reduced_nucleus": metrics.is_reduced_nucleus(p),
    } for p in names])
    normalized = [ipa_maps.normalize_for_panphon(p) for p in names]
    write_json(folder / "phone_cost.json", {
        "phones": names,
        "gap_cost": diff.GAP_COST,
        "cost": [[diff.phone_cost(a, b) for b in names] for a in names],
        "is_native_shift": [[int(diff.is_native_shift(a, b)) for b in names] for a in names],
        "panphon_distance": [[distance.weighted_feature_edit_distance(a, b)
                              for b in normalized] for a in normalized],
    })
    write_json(folder / "reduces_vowel.json", {
        "phones": names,
        "plain": [[int(ipa_maps.reduces_vowel(a, b, False)) for b in names] for a in names],
        "weak_form_word": [[int(ipa_maps.reduces_vowel(a, b, True)) for b in names]
                           for a in names],
        "none_arguments": [
            {"full": a, "real": b, "weak_form_word": w,
             "result": ipa_maps.reduces_vowel(a, b, w)}
            for a, b in ((None, "ə"), ("æ", None), (None, None), ("", "ə"), ("æ", ""))
            for w in (False, True)],
    })


# --- dictionary ---------------------------------------------------------------------------
def pseudo_words(rng: random.Random, known) -> list[str]:
    onsets = ["b", "bl", "br", "ch", "cl", "d", "dr", "f", "fl", "g", "gr", "h", "j", "k", "l",
              "m", "n", "p", "pl", "pr", "qu", "r", "s", "sh", "sk", "sl", "sn", "sp", "st",
              "str", "t", "th", "tr", "v", "w", "wh", "y", "z", "kn", "ph", ""]
    vowels = ["a", "e", "i", "o", "u", "ee", "oo", "ai", "ea", "ou", "ow", "igh", "y", "au", "oa"]
    codas = ["", "b", "ck", "d", "ft", "g", "l", "ll", "m", "mp", "n", "nd", "ng", "nt", "p", "r",
             "rk", "rt", "s", "sh", "st", "t", "tch", "th", "x", "ve", "ze", "tion", "ness", "ing",
             "ed", "er", "ly"]
    out: list[str] = []
    while len(out) < PSEUDO_WORDS:
        syllables = rng.choice((1, 2, 2, 3, 3, 4, 6))
        word = "".join(rng.choice(onsets) + rng.choice(vowels) for _ in range(syllables))
        word += rng.choice(codas)
        if word not in known and word not in out:
            out.append(word)
    return out


def dictionary_tables() -> None:
    from phonotrainer import canonical, lexicon, numerals, phenomena
    from phonotrainer.phones_timit import arpabet_to_timit

    rng = random.Random(SEED)
    cmudict = canonical._cmudict()
    g2p = canonical._g2p()
    chosen: dict[str, str] = {}          # word → why it is here (the first reason wins)

    def add(words, why: str) -> None:
        for word in words:
            chosen.setdefault(word, why)

    add(sorted(lexicon.FUNCTION_WORDS | canonical.STRONG_CITATION), "function")
    add(sorted(phenomena.CONTRACTIONS), "contraction")
    add((w for text in phenomena.CONTRACTIONS.values() for w in text.split()), "contraction")
    add((w for pair in (*phenomena.EXPANSIONS_2, *phenomena.EXPANSIONS_3) for w in pair),
        "contraction")
    add(word_list("words_common.txt"), "common")
    add(RAW_WORDS, "raw")
    add((canonical.canonical_source("", text) for tokens in token_lists()
         for text in _expanded(numerals, tokens) if text), "numeral")
    candidates = [canonical.clean_word(w) for w in word_list("words_oov.txt")]
    add((w for w in candidates if w not in cmudict), "oov")
    add(pseudo_words(rng, cmudict), "pseudo")
    plain_keys = sorted(k for k in cmudict if canonical.clean_word(k) == k and k not in chosen)
    add(rng.sample(plain_keys, max(0, DICTIONARY_WORDS - len(chosen))), "cmudict_sample")

    rows, predictions, seen = [], [], set()
    for word, why in chosen.items():
        found = canonical.dict_pronunciation(word)
        tokens = canonical.lookup_tokens(word)
        rows.append({"word": word, "group": why, "clean_word": canonical.clean_word(word),
                     "lookup_tokens": tokens, "arpabet": found["arpabet"], "ipa": found["ipa"],
                     "oov": found["oov"], "timit": arpabet_to_timit(found["arpabet"])})
        for token in tokens:
            if token in cmudict or token in seen:
                continue
            seen.add(token)
            predictions.append({"word": token, "predict": g2p.predict(token), "g2p": g2p(token)})
    write_json(out_dir() / "tables" / "dict_pronunciation.json", rows)
    write_json(out_dir() / "tables" / "g2p_predict.json", predictions)


# --- numerals ---------------------------------------------------------------------------------
def _expanded(numerals, tokens: list[str]) -> list:
    try:
        return numerals.expand_tokens(tokens)
    except Exception:                                        # recorded by numeral_table()
        return []


def numeral_table() -> None:
    from phonotrainer import numerals

    rows = []
    for tokens in token_lists():
        row = {"tokens": tokens}
        try:
            row["result"] = numerals.expand_tokens(list(tokens))
        except Exception as exc:
            row["raises"] = type(exc).__name__
        rows.append(row)
    write_json(out_dir() / "tables" / "numerals.json", rows)


# --- forced alignment over synthetic emissions ---------------------------------------------------
def alignment_table() -> None:
    """align_words() and greedy_phones() over small seeded emissions, for the paths real
    speech seldom takes: fallbacks, repeated labels, ties, words without a canonical."""
    import torchaudio.functional as F

    from common import patched, read_json
    from phonotrainer import align_canonical, phones_timit

    vocabulary = read_json(out_dir() / "pipeline" / "vocabulary.json")
    labels = vocabulary["labels"]
    engine = object.__new__(phones_timit.TimitPhoneEngine)
    import torch

    engine.torch = torch
    engine._init_vocab({label: i for i, label in enumerate(labels)})

    def words(*texts, spoken=None) -> list[dict]:
        spoken = spoken or {}
        return [{"word": w, "start": round(1.0 + 0.4 * k, 3), "end": round(1.3 + 0.4 * k, 3),
                 **({"canonical_text": spoken[w]} if w in spoken else {})}
                for k, w in enumerate(texts)]

    def target_ids(ws) -> list[int]:
        return [i for w in ws for i in engine.word_ids(
            align_canonical.canonical_source(w["word"], w.get("canonical_text")))]

    # (name, words, frames as a function of the number of targets, how clearly the
    # planted path stands out; None = all log-probs equal)
    cases = [
        ("clear", words("the", "water", "is", "cold."), lambda n: 4 * n, 6.0),
        ("noisy", words("the", "water", "is", "cold."), lambda n: 4 * n, 1.0),
        ("random", words("tell", "him", "I", "left."), lambda n: 3 * n, 0.0),
        ("ties", words("bus", "stop"), lambda n: 3 * n, None),
        ("repeated_label", words("bus", "stop", "this", "son"), lambda n: 3 * n, 5.0),
        ("exact_length", words("me", "too"), lambda n: n, 3.0),
        ("one_frame_short", words("me", "too"), lambda n: n - 1, 3.0),
        ("exact_length_with_repeat", words("bus", "stop"), lambda n: n, 3.0),
        ("far_too_short", words("the", "water", "is", "cold."), lambda n: 3, 3.0),
        ("no_words", words(), lambda n: 20, 3.0),
        ("no_canonical", words("%%", "--"), lambda n: 20, 3.0),
        ("one_without_canonical", words("the", "--", "water"), lambda n: 4 * n, 5.0),
        ("fallback_without_canonical", words("the", "--", "water"), lambda n: 2, 5.0),
        ("numeral", words("9.30.", "sharp", spoken={"9.30.": "nine thirty"}), lambda n: 4 * n, 5.0),
        ("out_of_vocabulary", words("skibidi", "selfie"), lambda n: 4 * n, 5.0),
    ]
    folder = fresh_dir(out_dir() / "tables" / "alignment")
    rows = []
    for k, (name, ws, length, contrast) in enumerate(cases):
        rng = np.random.default_rng([SEED, 10, k])
        ids = target_ids(ws)
        frames = length(len(ids))
        if contrast is None:
            logits = np.zeros((frames, len(labels)), dtype=np.float32)
        else:
            logits = rng.normal(0.0, 1.0, (frames, len(labels))).astype(np.float32)
            path = [t for i in ids for t in (i, engine.blank_id)] or [engine.blank_id]
            for t in range(frames):
                logits[t, path[t * len(path) // frames]] += contrast
        lp = torch.log_softmax(torch.from_numpy(logits), dim=-1)
        spans, error = [], []

        def keep_spans(original):
            def merge_tokens(*args, **kwargs):
                out = original(*args, **kwargs)
                spans.extend({"id": int(s.token), "start_frame": int(s.start),
                              "end_frame": int(s.end), "score": float(s.score)} for s in out)
                return out
            return merge_tokens

        def keep_error(original):
            def forced_align(*args, **kwargs):
                try:
                    return original(*args, **kwargs)
                except Exception as exc:
                    error.append(type(exc).__name__)
                    raise
            return forced_align

        audio = np.zeros(frames * 320, dtype=np.float32)
        with patched(F, "merge_tokens", keep_spans), patched(F, "forced_align", keep_error):
            result = align_canonical.align_words(engine, audio, ws, t_offset=0.85, log_probs=lp)
        write_npy(folder / f"{name}.npy", lp.numpy(), "<f4")
        rows.append({
            "name": name, "log_probs": f"alignment/{name}.npy", "samples": len(audio),
            "t_offset": 0.85, "words": ws, "targets": ids, "spans": spans,
            "forced_align_raises": error[0] if error else None, "result": plain(result),
            # the argmax of equal values is not something a port should reproduce
            "greedy_phones": None if contrast is None else plain(
                engine.greedy_phones(audio, t_offset=0.85, log_probs=lp))})
    write_json(out_dir() / "tables" / "align_words.json", rows)


def main() -> None:
    require_app()
    fresh_dir(out_dir() / "tables")
    phone_tables()
    dictionary_tables()
    numeral_table()
    alignment_table()


if __name__ == "__main__":
    main()
