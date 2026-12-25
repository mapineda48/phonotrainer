"""Test vectors of the phone link: the pairing (docs/phone-link.md, 4.2) and the probes (6.1, 7.2).

    python tools/link/vectors.py            writes crates/link/tests/vectors.json
    python tools/link/vectors.py --check    fails when the file is not what this computes

Written from the document alone and with the standard library only, so that the implementations of
the computer and of the phone are measured against something neither of them wrote. Every key here is
made up and protects nothing.
"""

import argparse
import base64
import hashlib
import hmac
import json
import struct
import sys
from pathlib import Path

OUTPUT = Path(__file__).resolve().parents[2] / "crates" / "link" / "tests" / "vectors.json"

# Public points of P-256 for the private keys 1 and 2, which are in the standard's own examples.
POINT_1 = (
    "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296"
    "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5"
)
POINT_2 = (
    "7cf27b188d034f7e8a52380304b51ac3c08969e277f21b35a60b48fc47669978"
    "07775510db8ed040293d9ac69f7430dbba7dade63ce982299e04b79d227873d1"
)
# SubjectPublicKeyInfo of an uncompressed P-256 point, up to the point itself.
SPKI_PREFIX = bytes.fromhex("3059301306072a8648ce3d020106082a8648ce3d03010703420004")


def mac(key: bytes, message: bytes) -> bytes:
    return hmac.new(key, message, hashlib.sha256).digest()


def hkdf(secret: bytes, info: bytes) -> bytes:
    """RFC 5869 with an empty salt; 32 bytes are one block."""
    return mac(mac(b"\x00" * 32, secret), info + b"\x01")


def base32(data: bytes) -> str:
    return base64.b32encode(data).decode("ascii").rstrip("=")


def pairing(name: str, secret: bytes, spki_c: bytes, spki_p: bytes, nonces: tuple) -> dict:
    nonce_p, nonce_c = nonces
    pin_c = hashlib.sha256(spki_c).digest()
    pin_p = hashlib.sha256(spki_p).digest()
    k_proof = hkdf(secret, b"pt2/pair/proof")
    k_probe = hkdf(secret, b"pt2/pair/probe")
    seal = hashlib.sha256(b"pt2/pair/nonce" + nonce_p).digest()
    transcript = b"pt2-pair" + b"\x01" + pin_c + pin_p + seal + nonce_c
    number = int.from_bytes(mac(k_proof, b"n" + transcript + nonce_p)[:4], "big") % 1_000_000
    typed = base32(secret)
    return {
        "name": name,
        "secret": secret.hex(),
        "computer_spki": spki_c.hex(),
        "phone_spki": spki_p.hex(),
        "phone_nonce": nonce_p.hex(),
        "computer_nonce": nonce_c.hex(),
        "computer_pin": pin_c.hex(),
        "phone_pin": pin_p.hex(),
        "qr": "PT2:" + base32(b"\x01" + secret + pin_c),
        "typed": "-".join(typed[i : i + 4] for i in range(0, len(typed), 4)),
        "proof_key": k_proof.hex(),
        "probe_key": k_probe.hex(),
        "phone_seal": seal.hex(),
        "transcript": transcript.hex(),
        "computer_proof": mac(k_proof, b"c" + transcript).hex(),
        "phone_proof": mac(k_proof, b"p" + transcript + nonce_p).hex(),
        "digits": f"{number:06d}",
    }


def datagrams(name: str, key: bytes, nonce: bytes, seconds: int, port: int) -> dict:
    def tagged(body: bytes) -> str:
        return (body + mac(key, body)[:16]).hex()

    return {
        "name": name,
        "key": key.hex(),
        "nonce": nonce.hex(),
        "seconds": seconds,
        "port": port,
        "probe": tagged(b"PTL1\x01" + nonce + struct.pack(">Q", seconds)),
        "here": tagged(b"PTL1\x02" + nonce + struct.pack(">H", port)),
        "remote_probe": tagged(b"PTL1\x03" + nonce + struct.pack(">Q", seconds)),
    }


def with_leading_zero(first: bytes, second: bytes) -> tuple:
    """Nonces whose digits start with zero: the case an implementation gets wrong by printing a number."""
    for attempt in range(1_000_000):
        nonces = (hashlib.sha256(b"%d" % attempt).digest()[:16], bytes(range(16, 32)))
        if pairing("", bytes(range(100, 110)), first, second, nonces)["digits"].startswith("00"):
            return nonces
    raise SystemExit("no nonce gives digits that start with zeros")


def vectors() -> dict:
    first = SPKI_PREFIX + bytes.fromhex(POINT_1)
    second = SPKI_PREFIX + bytes.fromhex(POINT_2)
    counting = (bytes(range(16)), bytes(range(16, 32)))
    pairings = [
        pairing("counting bytes", bytes(range(100, 110)), first, second, counting),
        pairing("the other way round", bytes([255] * 10), second, first, counting[::-1]),
        pairing(
            "digits with leading zeros",
            bytes(range(100, 110)),
            first,
            second,
            with_leading_zero(first, second),
        ),
    ]
    probe_key = bytes.fromhex(pairings[0]["probe_key"])
    return {
        "comment": "Written by tools/link/vectors.py from docs/phone-link.md. Bytes are hexadecimal.",
        "pairings": pairings,
        "datagrams": [
            datagrams("a paired phone", bytes(range(32)), bytes(range(200, 216)), 1_798_200_000, 45318),
            datagrams("while pairing", probe_key, bytes([0] * 16), 0, 65535),
        ],
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true", help="compare instead of writing")
    arguments = parser.parse_args()
    text = json.dumps(vectors(), indent=2) + "\n"
    if not arguments.check:
        OUTPUT.write_text(text, encoding="utf-8", newline="\n")
        return 0
    if OUTPUT.read_text(encoding="utf-8") == text:
        return 0
    print(f"{OUTPUT.name} is not what this program computes", file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
