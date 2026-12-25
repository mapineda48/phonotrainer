# Parity kit

Reference data for the Rust port, produced by the Python application (the oracle). The
scripts run the application's own functions on real and synthetic input and write what
goes in and out of every stage, so that each Rust crate can be tested alone.

The data is large and holds audio: it lives in `.local/`, never in git.

## Regenerate

From the repository root, with the application's own interpreter (the virtual environment
in which `phonotrainer` is installed from the `legacy-python` worktree):

```powershell
$env:PYTHONUTF8 = 1
.venv\Scripts\python.exe tools\parity\export.py
```

Every step runs in order: `clips`, `stages`, `tables`, `cases`, `praat`, `learner`,
`manifest`, `verify`. Name one or more to run only those (`export.py praat manifest`).
`tables` needs the vocabulary written by `stages`, and `learner` its analyses; run
`manifest` after any other step, or `verify` reports stale hashes.

- Needed: the models in the Hugging Face cache (nothing is looked up online), ffmpeg on
  PATH, eSpeak NG, `uv` (it runs the archive reader in a throwaway environment).
- Paths default to `.local/clips`, `.local/parity` and `.claude/worktrees/legacy-python` of
  the main checkout. `PARITY_CLIPS`, `PARITY_OUT` and `PARITY_LEGACY` override them.
- Seeds are fixed. On one machine two runs give the same bytes. On another CPU or thread
  count the neural outputs may differ in their last bits, and so may what is rounded from
  them.
- `verify.py` reloads everything, checks shapes and hashes, and runs the application's
  functions again on the recorded inputs.

Three things differ from a plain run of the application; `manifest.json` lists them too:

1. `av.open()` ignores the `metadata_errors` argument. faster-whisper 1.2.1 passes it and
   PyAV 19 no longer takes it, so without this the application fails on every file. The
   argument does not affect the samples.
2. The separation stage reads a frozen clock: `meta.dialogue_separation.seconds` is `0.0`.
3. One phone engine instance serves all the clips instead of one per analysis.

`edges.py` is apart from the rest: its input is made up, so its output is committed, as
`crates/app/tests/pipeline/fixtures/edges.json`, and CI compares with it. It holds what no clip
does: words with no citation form, phrases that do not align, silence. Run it by hand, from the
same folder and with the same interpreter as `export.py`, after adding a case.

`report.py` is apart for the same reason: it writes the page of the made-up document in
`crates/app/tests/parity/report`, next to it. Run it after changing that document.

## Compare the whole application

`compare.py` runs the Rust command line over the recorded clips and says which share of the words
gets the same labels and the same phones as in the Python application. It needs no more than the
standard library, a release build and the components in one folder:

```bash
cargo build --release -p pt-cli
target/release/phonotrainer --components .local/components install
python tools/parity/compare.py
```

What it said on 2026-12-25:

| Rust against Python | Words | Same labels | Same phones |
|---|---|---|---|
| The recorded clips | 727 | 93.5 % | 85.4 % |
| A film of 12 minutes | 291 | 86.3 % | 64.6 % |
| The film, when Python is given the phrases Rust found | 328 | 100 % | 100 % |

All of the difference comes from Whisper. The two implementations close some phrases a few
hundredths of a second apart, or somewhere else, and the phone recognizer hears a phrase
differently when its edges move. It does so with Python alone too: with 50 ms of silence in front of
the clips, Python agrees with itself on 92.0 % of the labels and 78.7 % of the phones; with the
phrases of the film moved by 20 ms, on 93.0 % and 85.0 %.

## Conventions

- JSON is UTF-8 with LF. Floats keep their full precision unless the application itself
  rounds them. `NaN` is written as `null`; an infinity would be the string `"inf"` or
  `"-inf"`.
- Arrays are `.npy`, little-endian, C order: `<f4`, `<f8` or `<i4` as stated. `NaN` stays
  `NaN` there.
- Times are seconds, frequencies Hz, intensities dB, pitch intervals semitones.
- Two rounding rules are at work. Python's `round` on its own floats rounds the exact binary
  value. The times and probabilities that faster-whisper returns are NumPy floats, whose
  `round(x, n)` is `rint(x * 10^n) / 10^n`: `round(103.45, 1)` is 103.5 with the first and 103.4
  with the second. It shows in `report.html`, where the x positions of the pitch line derive from
  a segment's `start` and `end`.
- A *phone* is `{phone, label, start, end, score}`: the IPA symbol, the TIMIT labels it came
  from, times rounded to 3 decimals, and the mean probability (0 to 1).

## Clips: `.local/clips`

`index.json` describes each WAV: `file, kind, seconds, sample_rate, channels, sha256` and
either `utterances` (`utterance, source, speaker, text, seconds`, plus `start, end` in the
joined and mixed files) or the espeak-ng `voice, words_per_minute, text`.

| Clip | Content |
|---|---|
| `ls_<utterance>.wav` (10) | LibriSpeech, 7 speakers, 1.9 to 29.4 s, 16 kHz mono |
| `joined_speakers.wav` | 12 utterances of 11 speakers with pauses of low noise, 68 s |
| `music_mix.wav` | 5 utterances under synthetic music and noise, 6 dB SNR, 44.1 kHz stereo |
| `es_*.wav` (5) | espeak-ng: contractions, flaps and deletions, assimilation, linking and h, numerals; 22.05 kHz mono |

Speech: LibriSpeech (V. Panayotov, G. Chen, D. Povey, S. Khudanpur, 2015), CC BY 4.0. Speaker
1272 comes from `hf-internal-testing/librispeech_asr_dummy`, which holds no other speaker; the
others come from Mini LibriSpeech (OpenSLR 31). The utterances were converted from FLAC to
WAV; two files join and mix them as described above. `_raw/` keeps the downloads, whose
SHA-256 is checked.

## Data: `.local/parity`

### `manifest.json`

`application` (version, commit of `legacy-python`, rules and metrics versions),
`application_sources` (SHA-256 per module), `seed`, versions of Python, the packages, Praat,
ffmpeg and eSpeak NG, `torch_threads`, `models` (revisions), `data` (SHA-256 of CMUdict and of
the g2p weights), `changes_to_the_run`, `clips` and `files` (`bytes`, `sha256` per path).

### `pipeline/`

`vocabulary.json`: `labels` (index = class id), `blank_id`, `silence_ids`. The model has more
output classes than labels (`classes` in `stages.json`): the extra columns take part in the
log-softmax and have no label.

`<clip>/sep-off/` for every clip and `<clip>/sep-on/` for `music_mix` and
`ls_1462-170142-0008`; engine `timit61`, Whisper `small`:

| Path | Content |
|---|---|
| `app/` | the application's output as written: `transcript.json`, `canonical.json`, `phones_real.json`, `analysis.json`, `report.html`, `audio.wav`, and `audio_dialogue.wav` with separation on |
| `asr_raw.json` | faster-whisper before the application's rounding: `options`, language, `duration`, `duration_after_vad`, `vad_options`, `vad_speech_samples` (start and end sample of each chunk), and per segment its token ids, `temperature`, `avg_logprob`, `compression_ratio`, `no_speech_prob` and words |
| `segments_spoken.json` | the transcript's segments after `_with_spoken_numerals`: `canonical_text` on numerals |
| `segments/NNN/` | one Whisper segment, below |
| `prosody/` | pitch, intensity and what is computed from them, below |
| `separation/` | with separation on, below |

`segments/NNN/`:

| File | Type | Content |
|---|---|---|
| `audio.npy` | `<f4 [n]` | the samples given to the engine: `[i0, i1)` of the analysis WAV |
| `input_values.npy` | `<f4 [1, n]` | the same after the feature extractor (zero mean, unit variance) |
| `log_probs.npy` | `<f4 [T, C]` | CTC log-softmax, natural logarithm |
| `align_blank.npy` | `<f4 [T]` | the blank column used by the forced alignment: `logsumexp` of the blank and the silences |
| `align_path.npy` | `<i4 [T]` | class id per frame returned by `forced_align` |
| `align_scores.npy` | `<f4 [T]` | its log-probability per frame |
| `stages.json` | | all the rest, in pipeline order |

The two `align_*` paths are missing when there was nothing to align or the aligner failed.
`stages.json` holds:

| Key | Content |
|---|---|
| `i0, i1, sample_rate, t0` | the sample window and its start time |
| `frames, classes, frame_duration` | shape of `log_probs`, seconds per frame |
| `greedy_units` | greedy CTC spans before `merge_units`: `[label, start, end, score]` |
| `greedy_phones` | the phones after `merge_units` |
| `targets` | the forced sequence: `{word, id, label}`, `word` being an index |
| `spans` | the forced spans: `{id, label, start_frame, end_frame, score}`; the end is exclusive |
| `alignment_error`, `fallback` | the aligner's exception, and whether the uniform fallback was used |
| `canonical_units` | the canonical spans in seconds, before `merge_units` |
| `canonical_words` | the result of `align_words`: `{word, canonical_units, phones, fallback}` |
| `keep_window`, `kept` | `[lo, hi]` from `_keep_window` and the phones `_kept` leaves |
| `cut_after` | the boundary with the next segment (`_segment_boundary`), `null` for the last |
| `realized` | the phones after `_dedupe_overlap` with both neighbors |
| `buckets` | `assign_real_to_words`: phones per word |
| `detect_input`, `detect_output` | arguments (`words, first_in_segment, narrow`) and result of `phenomena.detect`, `ops` included |
| `rhythm` | the result of `prosody.rhythm` |

`prosody/`, every array `<f8`:

| File | Content |
|---|---|
| `pass_KKK_times.npy`, `_f0.npy`, `_strength.npy` | one pitch analysis each; 000 is the first pass (50 to 800 Hz), the others one per re-tracked turn. Unvoiced frames are `NaN` in `f0` |
| `turn_KKK_folded_f0.npy` | the first pass inside a turn after `fold_octave_errors` |
| `f0_times.npy`, `f0_final.npy` | the final track |
| `intensity_times.npy`, `intensity_db.npy` | `to_intensity(time_step=0.01, minimum_pitch=65)` |
| `prosody.json` | `sound` (Praat's `xmin, xmax, nx, dx, x1`); `passes` with the unrounded `floor` and `ceiling` and the extent of the extracted part; `turns` with the `quartiles` the range comes from and the `pass` used (`null`: too little voicing, first pass kept); `ranges` as the application rounds them; `segments` with `f0_stats`, `f0_track`, `prominence_cues`, `prominence`, `intonation_units` and the unrounded slopes behind them |

`separation/`:

| File | Type | Content |
|---|---|---|
| `separation.json` | | `sample_rate`, `frames`, and the `mean` and `std` of the 44.1 kHz decode's downmix |
| `decode_44k.npy` | `<f4 [2, n]` | ffmpeg's decode |
| `speech_44k.npy` | `<f4 [n]` | the vocals stem, mono |
| `speech_16k.npy` | `<f4 [m]` | after resampling, before clipping and the 16-bit WAV |

### `tables/`

| File | Content |
|---|---|
| `phones.json` | per symbol: `panphon` (normalized form), `panphon_segments`, `in_inventory` and the classes `is_vowel, is_schwa_like, is_full_vowel, is_consonant, is_nucleus, is_syllabic, is_reduced_nucleus` |
| `phone_cost.json` | `phones`, `gap_cost` and three matrices, row = canonical `a`, column = real `b`: `cost`, `is_native_shift` (0 or 1), `panphon_distance` (raw weighted feature edit distance of the normalized symbols). The symbols are the inventory plus every other one the rules price, `a`, `e` and `o` among them |
| `reduces_vowel.json` | matrices `plain` and `weak_form_word` (row = `full`, column = `real`), and `none_arguments` |
| `dict_pronunciation.json` | 3,000 entries: `word, group, clean_word, lookup_tokens, arpabet, ipa, oov, timit` (`arpabet_to_timit`). Groups: function, contraction, common, raw (as Whisper writes them), numeral (spoken forms), oov, pseudo, cmudict_sample |
| `g2p_predict.json` | per out-of-vocabulary token: `predict` (the neural model alone) and `g2p` (the full `G2p` call, with its tokenizer) |
| `numerals.json` | `tokens` and `result` of `expand_tokens`, or `raises` |
| `align_words.json`, `alignment/<name>.npy` | `align_words` over synthetic log-probs `<f4 [T, C]`: fallbacks, ties, repeated labels, words without a canonical. Keys: `name, log_probs` (the file), `samples` (length of the silent audio, which only sets the frame duration), `t_offset, words, targets, spans, forced_align_raises, result, greedy_phones` |

### `cases/`

Calls recorded while the application's test suite runs, one file per function
(`<module>.<function>.json`): `test`, `args` by parameter name, and `result` or `raises`.
Arguments are copied before the call; equal calls are kept once.

- `prosody_extractor.*` and `learner_audio.measure` carry the extractor's state in
  `args.extractor`: `f0_times, f0, intensity_times, intensity, ranges`.
- `random.phenomena.detect.json`: 900 seeded sentences whose realized phones are the
  dictionary form with random deletions, insertions and substitutions.
- `summary.json`: the count per function, and the calls left out because an argument was a
  function.

### `praat/`

Praat through parselmouth, with the arguments of `prosody.py`. Every array is `<f8`.

- `synthetic.json`, `synthetic/`: tones, glides, chirps, silence, noise, octave traps, pauses,
  and signals around the length of the analysis window. Per signal: `<name>_samples.npy`,
  the sound's `sample_rate, samples, xmin, xmax, x1`, the `pitch` analyses at 7 ranges and the
  `intensity`. An analysis carries `floor, ceiling, time_step, files` (the prefix of its arrays),
  `frames, x1, dx` and Praat's `max_candidates`; the times are `x1 + i * dx`. One that Praat
  refuses has `raises` and `message` instead of files.
- `<files>_times.npy`, `_frequency.npy` (0 = unvoiced), `_strength.npy`: the chosen path. For the
  synthetic signals also `_candidates.npy` `[candidate, frame, 2]` (frequency and strength;
  row 0 is the chosen one, `NaN` where there is no candidate) and `_frame_intensity.npy`.
- `<name>_intensity_times.npy`, `<name>_intensity_db.npy`.
- `parts.json`, `parts/`: `extract_part(preserve_times=True)` and then pitch, as in the second pass.
- `clips.json`, `clips/`: every source clip at its own sample rate, at 3 ranges. `music_mix` is
  analyzed in stereo, where Praat averages the energy of the channels and not their samples: it
  does not match an analysis of the downmix. The application itself only analyzes mono files.

### `learner/`

- `pairs.json`: `native_clip, segment, start, end, turn, take`; `native` (`measure_native`),
  `take_error` (a `TakeError` code) and `compare`.
- `takes.json`: `measure_take` per take. `takes/*.wav`: the takes derived from a clip.
