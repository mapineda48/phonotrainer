"""Export what the Python application makes of random input, for
crates/phonetics/tests/parity/random.rs to compare with.

    cd <checkout of the legacy-python branch>
    PYTHONUTF8=1 <its python> -B <this repository>/tools/parity-rules/export.py <repository>/.local/parity-rules

The input is random but fixed by SEED: words spelled in full or reduced, citation forms and
sequences straight from the inventory, heard with every kind of change the rules look for.
"""

import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path.cwd()))

from phonotrainer import diff, ipa_maps, lexicon, metrics, phenomena, server  # noqa: E402
from phonotrainer import variants  # noqa: E402
from phonotrainer.canonical import dict_pronunciation  # noqa: E402

SEED = 20260926                                # another one: pass it as the second argument
SEQUENCES = 6000
BOUNDARIES = 12000
ANALYSES = 400

INVENTORY = sorted(ipa_maps.ENGLISH_INVENTORY)
# a, e and o start the diphthongs; no phone of the inventory, but older documents may hold them.
FIRST_ELEMENTS = ["a", "e", "o"]

PAIRS = [" ".join(pair) for pair in phenomena.EXPANSIONS_2]
TRIPLES = [" ".join(triple) for triple in phenomena.EXPANSIONS_3]
AFTER_GOING_TO = ["the", "Denver", "be", "I'm", "I", "them", "\"Go", "my", "‘Another", "-the"]
CONTENT = """water city party button mountain winter twenty plenty family camera probably different
    that think next day old man got it get ten bucks in case boy far away go on apple door over
    she sees science idea fire people didn't used business his hat only other better little
    atomic certain sudden contest wanted sent end want wand under counter internet center
    seven eleven kitten important sentence student order forty thirty""".split()
# A final alveolar and what it runs into: the boundary rules need both.
ALVEOLAR = """ten in that get got want need did does this and can on bad not last find went land
    train it its has one point""".split()
ONSETS = """you your use boy bucks my put case good keep it on I apple other is over and to the day
    him them""".split()
FUNCTION = sorted(w for w in lexicon.FUNCTION_WORDS if w not in phenomena.CONTRACTIONS)
REDUCED = sorted(phenomena.CONTRACTIONS)
ENDINGS = [""] * 14 + [",", ".", "?", "!", ".\"", "?)", ";", "…", ".’", " ", ". "]

# Forms that depend on one another: a word that reduces, and what it is heard as.
REDUCTIONS = {
    "t": ["ɾ", "ʔ", "t̚", "ɾ̃", "tʃ", "d", "p", "k", "p̚", "k̚"], "d": ["ɾ", "d̚", "ʔ", "dʒ", "b", "ɡ", "t"],
    "n": ["m", "ŋ", "ɾ̃", "n̩"], "ð": ["d"], "θ": ["t"], "h": ["ʔ"], "v": ["f"], "z": ["s", "ʒ"],
    "s": ["ʃ"], "aɪ": ["ɑ", "æ", "ə", "ɪ"], "oʊ": ["ɔ", "ə", "ʌ"], "eɪ": ["ɛ", "ɪ", "ə"],
    "aʊ": ["æ", "ɑ"], "ɔɪ": ["ɔ", "i"], "ɝ": ["ɚ"], "ʊɹ": ["ɔːɹ", "ɚ"], "ŋ": ["n", "ŋ̍"], "l": ["l̩"],
}
VOWEL_REDUCTIONS = ["ə", "ᵻ", "ɪ", "ɐ", "ɚ"]
ASSIMILATED = {"n": ["m", "ŋ", "ɾ̃"], "t": ["p", "k", "p̚", "k̚", "tʃ", "ɾ", "t̚", "ʔ"],
               "d": ["b", "ɡ", "b̚", "ɡ̚", "dʒ", "ɾ", "d̚"], "s": ["ʃ"], "z": ["ʒ"]}
BOUNDARY_PHONES = """t d n s z p b k ɡ m ŋ v ð h w j ɹ ɾ ɾ̃ ʔ t̚ d̚ p̚ k̚ b̚ ɡ̚ tʃ dʒ ʃ ʒ i iː ɪ u uː ʊ oʊ aʊ aɪ
    eɪ ɔɪ ə ɚ ɝ ɑ æ ɔːɹ ɛɹ aɪɚ l n̩""".split()
RESYLLABIFIED = ["ʔ", "w", "j", "ɹ", "ɾ", "t", "n", "v", "m"]


def heard(rng: random.Random, phones: list[str]) -> list[str]:
    """A realization of `phones`, more or less reduced."""
    if rng.random() < 0.05:
        return []
    care = rng.choice([0.95, 0.8, 0.6])
    out: list[str] = []
    after_n = False
    for k, phone in enumerate(phones):
        if after_n:
            after_n = False                    # the stop of an /nt/ that was already reduced
            continue
        if phone == "n" and phones[k + 1:k + 2] in (["t"], ["d"]) and rng.random() < 0.3:
            out += rng.choice([["n"], ["ɾ̃"], ["n", "ɾ"], ["n", "ɾ̃"], ["ɾ"]])
            after_n = True
        elif rng.random() < care:
            out.append(phone)
        else:
            kind = rng.random()
            if kind < 0.35:
                continue
            if kind < 0.75 and phone in REDUCTIONS:
                out.append(rng.choice(REDUCTIONS[phone]))
            elif kind < 0.9 and ipa_maps.is_vowel(phone):
                out.append(rng.choice(VOWEL_REDUCTIONS))
            else:
                out.append(rng.choice(INVENTORY))
        if rng.random() < 0.02:
            out.append(rng.choice(INVENTORY))
    return out


def timed(rng: random.Random, phones: list[str], start: float, end: float) -> list[dict]:
    """`phones` in order between `start` and `end`, never two of them at the same time."""
    step = (end - start) / max(len(phones), 1)
    out = []
    for k, phone in enumerate(phones):
        at = start + k * step
        out.append({"phone": phone, "start": round(at, 3),
                    "end": round(at + step * rng.uniform(0.3, 1.0), 3), "score": 1.0})
    return out


def texts(rng: random.Random) -> list[str]:
    out: list[str] = []
    while len(out) < rng.randint(1, 7):
        kind = rng.random()
        if kind < 0.35:
            spoken = rng.choice(PAIRS).split()
            out += spoken + ([rng.choice(AFTER_GOING_TO)] if spoken[0] == "going" else [])
        elif kind < 0.42:
            out += rng.choice(TRIPLES).split()
        elif kind < 0.6:
            out += [rng.choice(ALVEOLAR), rng.choice(ONSETS)]
        elif kind < 0.75:
            out.append(rng.choice(FUNCTION))
        elif kind < 0.8:
            out.append(rng.choice(REDUCED))
        else:
            out.append(rng.choice(CONTENT))
    return [(t.capitalize() if rng.random() < 0.1 else t) + rng.choice(ENDINGS) for t in out]


def word_entry(rng: random.Random, text: str, start: float) -> dict:
    dictionary = None if "…" in text else dict_pronunciation(text)
    kind = rng.random()
    if kind < 0.03:
        canonical = []
    elif kind < 0.75 and dictionary:
        canonical = ipa_maps.arpabet_to_ipa(dictionary["arpabet"])
    else:
        canonical = [rng.choice(INVENTORY) for _ in range(rng.randint(1, 7))]
    end = round(start + max(len(canonical), 1) * rng.uniform(0.03, 0.12), 3)
    entry = {"word": text, "start": start, "end": end,
             "canonical": timed(rng, canonical, start, end), "real": heard(rng, canonical)}
    if dictionary and rng.random() < 0.85:
        entry["dict_arpabet"] = dictionary["arpabet"]
        entry["dict_ipa"] = dictionary["ipa"]
        entry["oov"] = rng.random() < 0.05
    return entry


def sequence(rng: random.Random) -> list[dict]:
    words, start = [], round(rng.uniform(0, 5), 3)
    for text in texts(rng):
        words.append(word_entry(rng, text, start))
        start = round(words[-1]["end"] + rng.choice([0, 0, 0.02, 0.05, 0.1, 0.13, 0.4]), 3)
    # Phones at a boundary end up on either side of it.
    for a, b in zip(words, words[1:]):
        if a["real"] and a["real"][-1] in ASSIMILATED and rng.random() < 0.3:
            a["real"][-1] = rng.choice(ASSIMILATED[a["real"][-1]])
        kind = rng.random()
        if kind < 0.1 and a["real"]:
            b["real"].insert(0, a["real"].pop())
        elif kind < 0.17 and b["real"]:
            a["real"].append(b["real"].pop(0))
        elif kind < 0.25:
            b["real"].insert(0, rng.choice(RESYLLABIFIED))
        elif kind < 0.3:
            a["real"].append(rng.choice(["tʃ", "dʒ", "ʃ", "w", "j", "ɹ"]))
    for word in words:
        cover = rng.choice([1] * 10 + [0.7, 0.28])
        late = rng.uniform(0, 0.05)
        length = (word["end"] - word["start"]) * cover
        word["real"] = timed(rng, word["real"], word["start"] + late,
                             word["start"] + late + length)
    return words


def rows(phones: list[dict]) -> list[list]:
    return [[p["phone"], p["start"], p["end"]] for p in phones]


def position(phone: dict | None, phones: list[dict]) -> int | None:
    return next((k for k, p in enumerate(phones) if p is phone), None)


def exported_ops(word: dict) -> list[list]:
    return [[op["op"], position(op["canonical"], word["canonical"]),
             position(op["real"], word["real"]), op["cost"]] for op in word["ops"]]


def divergence(word: dict) -> float:
    """`diff_cost`, as pipeline.analyze writes it."""
    return round(sum(op["cost"] for op in word["ops"]) / max(len(word["canonical"]), 1), 3)


def boundary(rng: random.Random) -> list[dict]:
    """Two short words, with the phones the boundary rules read at the end of one and at the
    start of the other."""
    def edge() -> str:
        return rng.choice(BOUNDARY_PHONES if rng.random() < 0.85 else INVENTORY)

    before, after = [rng.choice("aɛn")] if rng.random() < 0.6 else [], rng.sample(INVENTORY, 1)
    before = [{"a": "æ"}.get(p, p) for p in before]
    end, start = edge(), edge()
    realized_end = rng.choice([[end], [end], [], [edge()], [end, edge()]])
    realized_start = rng.choice([[start], [start], [], [edge()], [edge(), start]])
    dog = rng.choice(["dog", "dog", "the", "of", "would", "them", "his", "dog.", "got"])
    cat = rng.choice(["cat", "cat", "you", "him", "them", "of"])
    gap = rng.choice([0, 0.02, 0.09, 0.1, 0.11])
    canonical = [[*before, end], [start, *after]]
    words = [{"word": dog, "start": 0.0, "end": 0.2,
              "canonical": timed(rng, canonical[0], 0.0, 0.2),
              "real": timed(rng, before + realized_end, 0.0, 0.2)},
             {"word": cat, "start": 0.2 + gap, "end": 0.4 + gap,
              "canonical": timed(rng, canonical[1], 0.2 + gap, 0.4 + gap),
              "real": timed(rng, realized_start + after, 0.2 + gap, 0.4 + gap)}]
    return words


def substitutions(expected: str, text: str) -> list[dict]:
    """`expected` heard as every phone, at the end of a word."""
    words = []
    for k, phone in enumerate(INVENTORY):
        def at(phones, start=float(k)):
            return [{"phone": p, "start": start + i / 10, "end": start + i / 10 + 0.1, "score": 1.0}
                    for i, p in enumerate(phones)]
        words.append({"word": text, "start": float(k), "end": k + 0.2,
                      "canonical": at(["l", expected]), "real": at(["l", phone])})
    return words


def detected(words: list[dict], first: bool, narrow: bool) -> tuple[dict, list[dict]]:
    out = phenomena.detect(words, first_in_segment=first, narrow=narrow)
    case = {"first_in_segment": first, "narrow": narrow, "words": []}
    for w in out:
        case["words"].append({
            "word": w["word"], "start": w["start"], "end": w["end"],
            "canonical": rows(w["canonical"]), "real": rows(w["real"]),
            "dict_syllables": phenomena._dict_syllables(w),
            "dict_has_td": phenomena._dict_has_td(w),
            "ops": exported_ops(w), "diff_cost": divergence(w), "phenomena": w["phenomena"],
            "low_confidence": w["low_confidence"], "link": w["boundary_link_type"],
            "link_next": w["boundary_link_next"], "lexical_form": w["lexical_form"],
            "lexical_expansion": w.get("lexical_expansion"),
        })
    return case, out


def assigned(rng: random.Random) -> dict:
    spans, at = [], 0.0
    for _ in range(rng.randint(0, 6)):
        at += rng.choice([-0.05, 0, 0.05, 0.12, 0.24, 0.3])
        end = at + rng.choice([0, 0.06, 0.2, 0.5])
        spans.append({"start": round(at, 3), "end": round(end, 3)})
        at = end
    phones, start = [], -0.2
    while start < at + 0.3:
        end = start + rng.choice([0.02, 0.04, 0.06])
        phones.append({"phone": rng.choice(INVENTORY), "start": round(start, 3),
                       "end": round(end, 3), "score": 1.0})
        start = end + rng.choice([0, 0.02, 0.05])
    buckets = diff.assign_real_to_words(phones, spans)
    return {"words": [[s["start"], s["end"]] for s in spans], "phones": rows(phones),
            "assigned": [[position(p, phones) for p in bucket] for bucket in buckets]}


def form(rng: random.Random, text: str) -> dict | None:
    key = metrics.clean_word(text)
    if key not in variants.VARIANTS:
        return None

    def margin(limit):
        return rng.choice([None, limit, -limit, round(rng.uniform(-8, 8), 2)])

    out = {"ipa": "ə", "strong_ipa": "æ", "weak": True, "scores": {"ə": 0.0, "æ": -1.5},
           "weak_margin": margin(variants.WEAK_MARGIN)}
    if key in variants.H_WORDS:
        out["h_dropped"], out["h_drop_margin"] = True, margin(variants.H_DROP_MARGIN)
    return out


def rhythm(rng: random.Random) -> dict | None:
    if rng.random() < 0.3:
        return None
    pairs = rng.randint(1, 30)
    return {"npvi": round(rng.uniform(10, 90), 1), "varco": round(rng.uniform(10, 90), 1),
            "n_intervals": pairs + rng.randint(1, 5), "n_pairs": pairs,
            "mean_ms": round(rng.uniform(90, 400), 1), "sd_ms": round(rng.uniform(10, 200), 1),
            "approximate": True, "method": "inter-nucleus intervals (CTC peaks)"}


def analysis(rng: random.Random) -> dict:
    meta = {
        "source": "clip.wav", "duration": 60.0, "language": "en", "phonotrainer_version": "0.1.0",
        "models": {"asr": "asr", "alignment": "alignment",
                   "phones": rng.choice(["some/wav2vec2-espeak", "some/timit-model"])},
        "attraction": False, "phone_cleanup": {"normalized_phones": 0, "attracted_phones": 0},
    }
    if rng.random() < 0.7:
        meta["phone_engine"] = rng.choice(["timit61", "espeak", "wav2vec2", ""])
    if rng.random() < 0.7:
        meta["rules_version"] = rng.choice([2, 3])
    scored = rng.random() < 0.5
    if scored and rng.random() < 0.7:
        meta["form_scoring"] = {"weak_margin": rng.choice([1.0, 2.0]), "h_drop_margin": 4.5}
    segments = []
    for _ in range(rng.randint(0, 12)):
        words = []
        for w in detected(sequence(rng), True, True)[1]:
            real = rows(w["real"])
            if rng.random() < 0.05 and real:
                real[rng.randrange(len(real))][0] = rng.choice(FIRST_ELEMENTS)
            words.append({
                "word": w["word"], "start": w["start"], "end": w["end"],
                "canonical_ipa": "", "canonical_aligned": rows(w["canonical"]),
                "realized_ipa": "", "realized_aligned": real, "diff_cost": 0.0,
                "dict_ipa": w.get("dict_ipa", ""), "oov": w.get("oov", False),
                "phenomena": w["phenomena"], "low_confidence": w["low_confidence"],
            })
            if rng.random() < 0.8:
                words[-1]["no_canonical"] = not w["canonical"]
            if scored:
                words[-1]["form"] = form(rng, w["word"])
        segments.append({
            "start": 0.0, "end": 1.0, "text": "", "words": words, "rhythm": rhythm(rng),
            "f0_stats": {"mean": None, "range": None, "final_contour": "flat"},
            "f0_track": [], "emphasis_word_idx": None})
    return {"meta": meta, "segments": segments, "summary": {"phenomena_counts": dict(
        phenomena.count_phenomena(segments))}}


def phone_facts() -> dict:
    symbols = INVENTORY + FIRST_ELEMENTS
    return {
        "symbols": [{
            "symbol": s, "vowel": ipa_maps.is_vowel(s), "schwa_like": ipa_maps.is_schwa_like(s),
            "full_vowel": ipa_maps.is_full_vowel(s), "diphthong": s in ipa_maps.DIPHTHONGS,
            "syllabic": s in ipa_maps.SYLLABIC,
        } for s in INVENTORY],
        "cost_symbols": symbols,
        # As text: every digit counts.
        "costs": [[repr(diff.phone_cost(a, b)) for b in symbols] for a in symbols],
    }


def main() -> None:
    out_dir = Path(sys.argv[1])
    out_dir.mkdir(parents=True, exist_ok=True)

    def dump(name: str, value) -> None:
        text = json.dumps(value, ensure_ascii=False, separators=(",", ":"))
        (out_dir / name).write_text(text, encoding="utf-8")
        print(f"{name}: {len(value)} entries, {len(text) // 1024} KiB")

    dump("phones.json", phone_facts())
    rng = random.Random(int(sys.argv[2]) if len(sys.argv) > 2 else SEED)
    cases = [detected(sequence(rng), rng.random() < 0.7, rng.random() < 0.6)[0]
             for _ in range(SEQUENCES)]
    cases += [detected(boundary(rng), False, rng.random() < 0.6)[0] for _ in range(BOUNDARIES)]
    cases += [detected(substitutions(expected, text), False, narrow)[0] for expected in INVENTORY
              for text in ("dog", "a") for narrow in (True, False)]
    dump("detect.json", cases)
    counts: dict[str, int] = {}
    for word in (w for case in cases for w in case["words"]):
        for label in [*word["phenomena"], *filter(None, [word["link"], word["lexical_form"]])]:
            counts[label] = counts.get(label, 0) + 1
    print(sum(len(c["words"]) for c in cases), "words;", dict(sorted(counts.items())))
    dump("assign.json", [assigned(rng) for _ in range(SEQUENCES)])
    documents = [analysis(rng) for _ in range(ANALYSES)]
    computed = [metrics.compute(a) for a in documents]
    dump("metrics.json", [{"analysis": a, "metrics": m} for a, m in zip(documents, computed)])
    pools = [sorted(rng.sample(range(ANALYSES), rng.randint(0, 12))) for _ in range(200)]
    dump("corpus.json", [{"analyses": pool, "by_engine": list(metrics.aggregate_by_engine(
        [computed[i] for i in pool]).items())} for pool in pools])
    dump("reference.json", server.build_reference())
    dump("lexicon.json", {
        "function_words": sorted(lexicon.FUNCTION_WORDS),
        "content_words": [w for w in [*CONTENT, *REDUCED, "can't", "Why?", "just", "9.30"]
                          if not lexicon.is_function_word(w)]})


if __name__ == "__main__":
    main()
