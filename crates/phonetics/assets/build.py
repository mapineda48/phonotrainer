"""Build the data files that pt-phonetics embeds. Run it once, by hand:

    python crates/phonetics/assets/build.py

It needs g2p_en 2.1.0, NLTK 3.10 and their data (cmudict, averaged_perceptron_tagger_eng):
the environment of the `legacy-python` branch. Nothing in the Rust build runs it. README.md,
next to this file, says where each source comes from and under which license.
"""

import re
import struct
from pathlib import Path

import numpy as np
from g2p_en import G2p
from nltk import pos_tag
from nltk.corpus import cmudict

HERE = Path(__file__).parent
WORDS_PER_BLOCK = 16
LAST = 0x80
MAX_SHARED = 31  # five bits
MAX_QUOTES = 3   # the tokenizer of g2p_en shortens longer runs of apostrophes to three

# The order of the matrices in g2p.bin.
MATRICES = ["enc_emb", "enc_w_ih", "enc_w_hh", "enc_b_ih", "enc_b_hh",
            "dec_emb", "dec_w_ih", "dec_w_hh", "dec_b_ih", "dec_b_hh", "fc_w", "fc_b"]


def shared_prefix(a: bytes, b: bytes) -> int:
    n = 0
    while n < min(len(a), len(b), MAX_SHARED) and a[n] == b[n]:
        n += 1
    return n


def build_dictionary(codes: dict[str, int]) -> bytes:
    """Sorted words in blocks, front-coded. See `dictionary.rs` for the layout."""
    # A word reaches the dictionary lowercased and stripped to letters and apostrophes:
    # the keys that hold anything else (A., ABLE-BODIED, A42128) can never be asked for.
    entries = {w: prons for w, prons in cmudict.dict().items() if re.fullmatch(r"[a-z']+", w)}
    body, offsets, previous = bytearray(), [], b""
    for k, word in enumerate(sorted(entries)):
        key = word.encode("ascii")
        if k % WORDS_PER_BLOCK == 0:
            offsets.append(len(body))
            previous = b""
        shared = shared_prefix(previous, key)
        suffix = key[shared:]
        prons = entries[word]
        assert suffix and 1 <= len(prons) <= 8 and all(prons)
        body.append((len(prons) - 1) << 5 | shared)
        body += suffix[:-1] + bytes([suffix[-1] | LAST])
        for pron in prons:
            phones = [codes[p] for p in pron]
            body += bytes(phones[:-1] + [phones[-1] | LAST])
        previous = key
    header = b"ptdict01" + struct.pack("<I", len(entries))
    return header + b"".join(struct.pack("<I", o) for o in offsets) + bytes(body)


def build_model(g2p: G2p) -> bytes:
    arrays = [np.ascontiguousarray(g2p.variables[name], dtype="<f4") for name in MATRICES]
    return b"ptg2p001" + b"".join(a.tobytes() for a in arrays)


def build_homographs(g2p: G2p) -> str:
    """word|mask|reading 1|reading 2.

    g2p_en gives a homograph its first reading when NLTK's tagger finds the part of speech
    the list names. All the tagger ever sees here is one word with zero to three apostrophes
    on each side, so its answer is tabulated: bit 4 * before + after of the mask says that
    the first reading applies.
    """
    lines = []
    for word, (first, second, tag) in sorted(g2p.homograph2features.items()):
        mask = 0
        for before in range(MAX_QUOTES + 1):
            for after in range(MAX_QUOTES + 1):
                tokens = ["'"] * before + [word] + ["'"] * after
                if pos_tag(tokens)[before][1].startswith(tag):
                    mask |= 1 << (4 * before + after)
        lines.append(f"{word}|{mask:04x}|{' '.join(first)}|{' '.join(second)}\n")
    return "".join(lines)


def main() -> None:
    g2p = G2p()
    # Both files number the phones as the model does, without its four control symbols.
    codes = {phone: k for k, phone in enumerate(g2p.phonemes[4:])}
    (HERE / "cmudict.bin").write_bytes(build_dictionary(codes))
    (HERE / "g2p.bin").write_bytes(build_model(g2p))
    (HERE / "homographs.txt").write_text(build_homographs(g2p), encoding="ascii", newline="\n")


if __name__ == "__main__":
    main()
