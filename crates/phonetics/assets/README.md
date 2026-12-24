# Data built into pt-phonetics

`build.py` made the three data files from their sources; nothing in the Rust build runs it.
Both licenses require their text to travel with the data, inside the program too: that is what
`src/notices.rs` is for.

| File | Source | License |
|---|---|---|
| `cmudict.bin` | CMU Pronouncing Dictionary 0.7a, as NLTK distributes it (package `cmudict`) | BSD-2-Clause, with "the contents of this file are deemed to be source code": `LICENSE-cmudict.txt`, the README of the package in full |
| `g2p.bin` | `checkpoint20.npz` of [g2p_en](https://github.com/Kyubyong/g2p) 2.1.0, by Kyubyong Park & Jongseok Kim | Apache-2.0: `LICENSE-g2p_en.txt` |
| `homographs.txt` | `homographs.en` of g2p_en 2.1.0, based on the list of minpairs.talktalk.net | Apache-2.0: `LICENSE-g2p_en.txt` |

Changes to the originals:

- `cmudict.bin` holds 122,787 of the 123,455 words. The others have a key with characters that
  no lookup produces (`A.`, `ABLE-BODIED`, `A42128`). The layout is described in
  `src/dictionary.rs`.
- `g2p.bin` holds the twelve weight arrays, unchanged, one after another.
- `homographs.txt` replaces the part of speech of each entry with the answers that NLTK's
  `averaged_perceptron_tagger_eng` gives in the only contexts this program can produce. The
  tagger itself is not included.
