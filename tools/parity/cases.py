# SPDX-License-Identifier: GPL-3.0-or-later
"""Function cases: the calls the application's own tests make, plus seeded random word
sequences for phenomena.detect."""

from __future__ import annotations

import os
import random
import subprocess
import sys

from common import HERE, SEED, fresh_dir, legacy_dir, out_dir, plain, require_app, write_json

TESTS = ("test_diff", "test_phenomena", "test_attraction", "test_timit", "test_numerals",
         "test_prosody", "test_metrics", "test_learner_audio", "test_report", "test_variants")
RANDOM_CASES = 900


def from_tests() -> None:
    folder = fresh_dir(out_dir() / "cases")
    legacy = legacy_dir()
    env = {**os.environ, "PARITY_CASES": str(folder), "PYTHONPATH": str(HERE),
           "PYTHONDONTWRITEBYTECODE": "1", "PYTHONUTF8": "1"}
    subprocess.run([sys.executable, "-m", "pytest", "-q", "-p", "capture_plugin",
                    "-p", "no:cacheprovider", "--rootdir", str(legacy),
                    *(str(legacy / "tests" / f"{name}.py") for name in TESTS)],
                   check=True, env=env, cwd=folder)


# Words around which the boundary rules act; the rest of a sentence is common words.
TRIGGERS = (
    "want to", "going to", "got to", "have to", "has to", "got you", "did you", "don't you",
    "let me", "give me", "kind of", "sort of", "out of", "lot of", "should have", "could have",
    "don't know", "bet you", "used to", "supposed to", "trying to", "would you", "what do you",
    "what are you", "get it", "pick it up", "tell him", "is he", "in case", "ten bucks",
    "that boy", "good girl", "miss you", "want it", "twenty", "winter", "center", "water",
    "better", "button", "certain", "little", "the apple", "go on", "far away", "wanna", "gonna",
    "dunno", "of", "them", "would've", "his", "her", "camera", "every", "people", "didn't",
    "going to the", "going to Denver", "I", "a", "that", "at", "just", "next", "old", "hand",
)


def across_boundaries(rng: random.Random, words: list[dict]) -> None:
    """Let the next onset act on some final consonants: ten bucks, did you, get it."""
    from phonotrainer.ipa_maps import LABIAL, PLACE_ASSIMILATION, VELAR, is_vowel

    palatal = {"t": "tʃ", "d": "dʒ", "s": "ʃ", "z": "ʒ"}
    for w, nxt in zip(words, words[1:]):
        if not (w["canonical"] and w["real"] and nxt["canonical"]) or rng.random() < 0.4:
            continue
        final, last = w["canonical"][-1], w["real"][-1]
        if abs(final["start"] - last["start"]) > 0.02:
            continue                               # the final consonant itself was dropped
        onset = nxt["canonical"][0]["phone"]
        place = "labial" if onset in LABIAL else "velar" if onset in VELAR else None
        if (final["phone"], place) in PLACE_ASSIMILATION:
            last["phone"] = rng.choice(sorted(PLACE_ASSIMILATION[final["phone"], place]))
        elif onset == "j" and final["phone"] in palatal:
            last["phone"] = palatal[final["phone"]]
        elif is_vowel(onset) and final["phone"] in "td":
            last["phone"] = rng.choice(["ɾ", "ʔ", "ɾ̃", final["phone"]])


def random_words(rng: random.Random, common: list[str], detect_vocabulary: list[str]) -> dict:
    """A sentence whose canonical is the dictionary's and whose realized phones are the
    canonical with random deletions, insertions and substitutions."""
    from phonotrainer.canonical import dict_pronunciation
    from phonotrainer.phones_timit import arpabet_to_timit, merge_units

    likely = {"t": ["ɾ", "ʔ", "t̚", "tʃ", "ɾ̃", "p̚", "k̚", "d"], "d": ["ɾ", "d̚", "dʒ", "b", "ɡ"],
              "ð": ["d"], "θ": ["t"], "n": ["m", "ŋ", "ɾ̃", "n̩"], "s": ["ʃ"], "z": ["ʒ", "s"],
              "h": ["ʔ"], "v": ["f"], "eɪ": ["ə", "ɪ", "ɛ"], "aɪ": ["æ", "ɑ", "ə"],
              "oʊ": ["ə", "ɔ", "w"], "i": ["ᵻ", "ɪ", "j"], "u": ["ə", "ᵻ", "w"]}
    schwas = ["ə", "ᵻ", "ɪ", "ɚ"]
    texts: list[str] = []
    while len(texts) < rng.randint(1, 7):
        texts += rng.choice(TRIGGERS).split() if rng.random() < 0.8 else [rng.choice(common)]
    words, t = [], round(rng.uniform(0, 20), 3)
    for text in texts:
        shown = text
        roll = rng.random()
        if roll < 0.12:
            shown += rng.choice([".", "?", "!", ",", ".\"", "..."])
        elif roll < 0.18:
            shown = shown.capitalize()
        pronunciation = dict_pronunciation(text)
        labels = arpabet_to_timit(pronunciation["arpabet"]) if rng.random() > 0.03 else []
        units = []
        for label in labels:
            length = round(rng.uniform(0.02, 0.07), 3)
            units.append((label, round(t, 3), round(t + length, 3), 1.0))
            t += length
        canonical = merge_units(units)
        real = []
        loss = rng.choices([0.02, 0.1, 0.25, 0.9], [8, 8, 3, 1])[0]
        for phone in canonical:
            p = dict(phone)
            roll = rng.random()
            # what connected speech drops first: a final stop, a function word's onset
            fragile = p["phone"] in "tdhvð" and phone in (canonical[0], canonical[-1])
            if roll < (max(loss, 0.3) if fragile else loss):
                continue
            if roll < loss + 0.3:
                symbol = p["phone"]
                options = likely.get(symbol) or (
                    schwas if symbol[0] in "ɑæɛɪɔʊʌiu" else detect_vocabulary)
                p["phone"] = rng.choice(options)
            shift = round(rng.uniform(-0.02, 0.02), 3)
            p["start"], p["end"] = round(p["start"] + shift, 3), round(p["end"] + shift, 3)
            real.append(p)
            if rng.random() < 0.06:
                real.append({**p, "phone": rng.choice(detect_vocabulary)})
        start = canonical[0]["start"] if canonical else round(t, 3)
        end = canonical[-1]["end"] if canonical else round(t + 0.1, 3)
        if not canonical:
            t += 0.1
            if rng.random() < 0.5:
                real = [{"phone": rng.choice(detect_vocabulary), "start": start,
                         "end": round(start + 0.03, 3)}]
        words.append({"word": shown, "start": start, "end": end, "canonical": canonical,
                      "real": real, "dict_arpabet": pronunciation["arpabet"],
                      "oov": pronunciation["oov"]})
        t = round(t + rng.choice([0.0, 0.0, 0.01, 0.05, 0.11, 0.3]), 3)
    across_boundaries(rng, words)
    return {"words": words, "first_in_segment": rng.random() < 0.7, "narrow": rng.random() < 0.8}


def randomized() -> None:
    from phonotrainer import phenomena
    from phonotrainer.phones_timit import CLOSURES, TIMIT_TO_IPA
    from tables import word_list

    rng = random.Random(SEED + 1)
    common = word_list("words_common.txt")
    symbols = sorted(set(TIMIT_TO_IPA.values()) | set(CLOSURES.values()))
    rows = []
    for _ in range(RANDOM_CASES):
        arguments = plain(random_words(rng, common, symbols))
        rows.append({"args": arguments, "result": plain(phenomena.detect(**arguments))})
    write_json(out_dir() / "cases" / "random.phenomena.detect.json", rows)
    labels = phenomena.count_phenomena([{"words": row["result"]} for row in rows])
    print(f"random detect cases: {dict(labels.most_common())}")


def main() -> None:
    require_app()
    from_tests()
    randomized()


if __name__ == "__main__":
    main()
