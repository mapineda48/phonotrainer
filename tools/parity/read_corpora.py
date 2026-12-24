# SPDX-License-Identifier: GPL-3.0-or-later
"""Pick LibriSpeech utterances out of the downloaded archives.

The downloads are untrusted data: clips.py runs this file in a separate, isolated
interpreter (`python -I`), with every path passed as an argument. Nothing is
extracted by name from the archives: only the FLAC streams of the requested
utterances are decoded, in memory, and written again as 16-bit WAV.

usage: read_corpora.py PARQUET TARBALL OUT_DIR ID [ID ...]
"""

import io
import json
import re
import sys
import tarfile
from pathlib import Path

import pyarrow.parquet as pq
import soundfile as sf

ID = re.compile(r"\d+-\d+-\d{4}")


def from_parquet(path, wanted):
    table = pq.read_table(path, columns=["id", "audio", "text"])
    for row in table.to_pylist():
        if row["id"] in wanted:
            yield row["id"], row["audio"]["bytes"], row["text"]


def from_tarball(path, wanted):
    audio, text = {}, {}
    chapters = {utt.rsplit("-", 1)[0] for utt in wanted}
    with tarfile.open(path, "r:gz") as tar:
        for member in tar:
            if not member.isfile():
                continue
            name = member.name.rsplit("/", 1)[-1]
            if name.endswith(".flac") and name[:-5] in wanted:
                audio[name[:-5]] = tar.extractfile(member).read()
            elif name.endswith(".trans.txt") and name[:-10] in chapters:
                for line in tar.extractfile(member).read().decode("utf-8").splitlines():
                    utt, _, words = line.partition(" ")
                    text[utt] = words
    for utt in wanted:
        if utt in audio:
            yield utt, audio[utt], text[utt]


def main() -> None:
    parquet, tarball, out = sys.argv[1], sys.argv[2], Path(sys.argv[3])
    wanted = sys.argv[4:]
    assert wanted and all(ID.fullmatch(utt) for utt in wanted)
    index = {}
    for source, rows in (("hf-internal-testing/librispeech_asr_dummy", from_parquet(parquet, wanted)),
                         ("Mini LibriSpeech dev-clean-2 (OpenSLR 31)", None)):
        if rows is None:
            rows = from_tarball(tarball, [utt for utt in wanted if utt not in index])
        for utt, flac, text in rows:
            samples, rate = sf.read(io.BytesIO(flac), dtype="int16")
            assert rate == 16000 and samples.ndim == 1
            sf.write(str(out / f"{utt}.wav"), samples, rate, subtype="PCM_16")
            index[utt] = {"source": source, "speaker": utt.split("-")[0], "text": str(text),
                          "seconds": len(samples) / rate}
    missing = [utt for utt in wanted if utt not in index]
    assert not missing, f"not found: {missing}"
    (out / "index.json").write_text(json.dumps(index, indent=1, sort_keys=True) + "\n",
                                    encoding="utf-8")


main()
