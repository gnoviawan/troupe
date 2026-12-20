#!/usr/bin/env python3
"""Regenerates the `CryptoVectors.Fixed` literals in
core/net/src/commonTest/kotlin/dev/usetroupe/android/core/net/crypto/CryptoVectors.kt.

The relay E2EE tests on the host and in Rune use random keys, so the Android
vectors pin a deterministic session instead: fixed private scalars, OpenSSL (via
Python `cryptography`) for SPKI, ECDH, HKDF and AES-256-GCM, and RFC 6979
deterministic ECDSA for the two signatures so every byte is reproducible.

Usage (needs `pip install cryptography`, any version >= 3.4):
    python3 generate.py            # print the Kotlin constants
    python3 generate.py --check    # exit 1 unless CryptoVectors.kt holds exactly these bytes

`--check` also re-verifies the `CryptoVectors.Rust` literals copied from the Rust
tests: their transcripts and that each signature verifies under its key.
"""

import base64
import hashlib
import hmac
import json
import re
import sys
from pathlib import Path

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.asymmetric.utils import encode_dss_signature
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF

VECTORS_KT = (
    Path(__file__).resolve().parents[2]
    / "core/net/src/commonTest/kotlin/dev/usetroupe/android/core/net/crypto/CryptoVectors.kt"
)

# P-256 group order.
N = 0xFFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551

# Inputs. Everything else in the Fixed block is derived from these.
HOST_ID = "host-rune"
CHANNEL_ID = "chan-42"
HOST_D = "50cfed527552b22162f5751f710303b19ce363c92e6c132988de64a7ab884a67"
HOST_EPHEMERAL_D = "3e6155c550ff53df3f9b1df78c0ada345f1caf23351e27f452da6abdeec82521"
CLIENT_EPHEMERAL_D = "33e9f8651f46cef45abfa6e8764bb5892b8a832bf709e3bd1b67f08bae7e105f"
DEVICE_D = "15065961267b5c277ab7955a2f11a44ee16080a773cd54cf78bf96ae3b2b2839"
CLIENT_PLAINTEXT_0 = '{"type":"projects.ensure_repo","ephemeralCloneToken":"ghs_secret_123"}'
CLIENT_PLAINTEXT_1 = '{"id":"2","type":"ping","payload":{}}'
HOST_PLAINTEXT_0 = '{"id":"1","ok":true}'
HOST_PLAINTEXT_1 = "__bin__:AAEC_f7_"
DPOP_JTI = "nonce-1234"
DPOP_IAT = 1_700_000_000_000
DPOP_HTU = "/v1/grants"

# E2EE constants (host src-tauri/src/remote/e2ee.rs, Rune apps/rune/crates/client/src/e2ee.rs).
C2H_INFO = b"troupe-e2ee-c2h-v1"
H2C_INFO = b"troupe-e2ee-h2c-v1"
DIRECTION_CLIENT_TO_HOST = 1
DIRECTION_HOST_TO_CLIENT = 2


def b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def b64url_decode(text: str) -> bytes:
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def private_key(d_hex: str) -> ec.EllipticCurvePrivateKey:
    return ec.derive_private_key(int(d_hex, 16), ec.SECP256R1())


def spki(key) -> str:
    public = key.public_key() if isinstance(key, ec.EllipticCurvePrivateKey) else key
    return b64url(
        public.public_bytes(serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo)
    )


def rfc6979_k(d: int, h1: bytes) -> int:
    """RFC 6979 section 3.2 nonce for P-256 / HMAC-SHA256."""

    def bits2int(data: bytes) -> int:
        value = int.from_bytes(data, "big")
        excess = len(data) * 8 - N.bit_length()
        return value >> excess if excess > 0 else value

    def mac(key: bytes, data: bytes) -> bytes:
        return hmac.new(key, data, hashlib.sha256).digest()

    x = d.to_bytes(32, "big")
    h = (bits2int(h1) % N).to_bytes(32, "big")
    v = b"\x01" * 32
    k = b"\x00" * 32
    k = mac(k, v + b"\x00" + x + h)
    v = mac(k, v)
    k = mac(k, v + b"\x01" + x + h)
    v = mac(k, v)
    while True:
        v = mac(k, v)
        candidate = bits2int(v)
        if 1 <= candidate < N:
            return candidate
        k = mac(k, v + b"\x00")
        v = mac(k, v)


def sign_p1363(d_hex: str, message: bytes) -> bytes:
    """Deterministic ECDSA P-256 / SHA-256 as the 64-byte `r || s` Troupe sends."""
    d = int(d_hex, 16)
    h1 = hashlib.sha256(message).digest()
    z = int.from_bytes(h1, "big")
    k = rfc6979_k(d, h1)
    r = ec.derive_private_key(k, ec.SECP256R1()).public_key().public_numbers().x % N
    s = pow(k, -1, N) * (z + r * d) % N
    assert r != 0 and s != 0
    signature = r.to_bytes(32, "big") + s.to_bytes(32, "big")
    verify_p1363(private_key(d_hex).public_key(), message, signature)
    return signature


def verify_p1363(public: ec.EllipticCurvePublicKey, message: bytes, signature: bytes) -> None:
    assert len(signature) == 64, "P1363 signature must be 64 bytes"
    der = encode_dss_signature(int.from_bytes(signature[:32], "big"), int.from_bytes(signature[32:], "big"))
    public.verify(der, message, ec.ECDSA(hashes.SHA256()))


def self_test_rfc6979() -> None:
    """RFC 6979 appendix A.2.5, P-256 with SHA-256, message "sample"."""
    d = "C9AFA9D845BA75166B5C215767B1D6934E50C3DB36E89B127B8A622B120F6721"
    k = rfc6979_k(int(d, 16), hashlib.sha256(b"sample").digest())
    assert k == 0xA6E3C57DD01ABE90086538398355DD4C3B17AA873382B0F24D6129493D8AAD60, "RFC 6979 k"
    signature = sign_p1363(d, b"sample")
    assert signature.hex().upper() == (
        "EFD48B2AACB6A8FD1140DD9CD45E81D69D2C877B56AAF991C34D0EA84EAF3716"
        "F7CB1C942D657C41D436C7A1B6E29F65F3E900DBB9AFF4064DC4AB2F843ACDA8"
    ), "RFC 6979 signature"


def nonce(direction: int, seq: int) -> bytes:
    return bytes([direction, 0, 0, 0]) + seq.to_bytes(8, "big")


def hkdf(shared: bytes, info: bytes) -> bytes:
    return HKDF(algorithm=hashes.SHA256(), length=32, salt=CHANNEL_ID.encode(), info=info).derive(shared)


def fixed_vectors() -> dict:
    host = private_key(HOST_D)
    host_ephemeral = private_key(HOST_EPHEMERAL_D)
    client_ephemeral = private_key(CLIENT_EPHEMERAL_D)
    device = private_key(DEVICE_D)

    shared = client_ephemeral.exchange(ec.ECDH(), host_ephemeral.public_key())
    assert shared == host_ephemeral.exchange(ec.ECDH(), client_ephemeral.public_key())
    c2h = hkdf(shared, C2H_INFO)
    h2c = hkdf(shared, H2C_INFO)

    def seal(key: bytes, direction: int, seq: int, plaintext: str) -> str:
        return b64url(AESGCM(key).encrypt(nonce(direction, seq), plaintext.encode(), None))

    hello = f"troupe-e2ee-v1\n{HOST_ID}\n{CHANNEL_ID}\n{spki(host_ephemeral)}".encode()
    claims_json = json.dumps(
        {"jti": DPOP_JTI, "htm": "POST", "htu": DPOP_HTU, "iat": DPOP_IAT, "publicSpki": spki(device)},
        separators=(",", ":"),
    )
    claims = b64url(claims_json.encode())

    return {
        "HOST_ID": HOST_ID,
        "CHANNEL_ID": CHANNEL_ID,
        "HOST_D": HOST_D,
        "HOST_SPKI": spki(host),
        "HOST_EPHEMERAL_D": HOST_EPHEMERAL_D,
        "HOST_EPHEMERAL_SPKI": spki(host_ephemeral),
        "CLIENT_EPHEMERAL_D": CLIENT_EPHEMERAL_D,
        "CLIENT_EPHEMERAL_SPKI": spki(client_ephemeral),
        "DEVICE_D": DEVICE_D,
        "DEVICE_SPKI": spki(device),
        "HELLO_SIGNATURE": b64url(sign_p1363(HOST_D, hello)),
        "SHARED_SECRET": shared.hex(),
        "C2H_KEY": c2h.hex(),
        "H2C_KEY": h2c.hex(),
        "CLIENT_PLAINTEXT_0": CLIENT_PLAINTEXT_0,
        "CLIENT_CT_0": seal(c2h, DIRECTION_CLIENT_TO_HOST, 0, CLIENT_PLAINTEXT_0),
        "CLIENT_PLAINTEXT_1": CLIENT_PLAINTEXT_1,
        "CLIENT_CT_1": seal(c2h, DIRECTION_CLIENT_TO_HOST, 1, CLIENT_PLAINTEXT_1),
        "HOST_PLAINTEXT_0": HOST_PLAINTEXT_0,
        "HOST_CT_0": seal(h2c, DIRECTION_HOST_TO_CLIENT, 0, HOST_PLAINTEXT_0),
        "HOST_PLAINTEXT_1": HOST_PLAINTEXT_1,
        "HOST_CT_1": seal(h2c, DIRECTION_HOST_TO_CLIENT, 1, HOST_PLAINTEXT_1),
        "DPOP_JTI": DPOP_JTI,
        "DPOP_IAT": DPOP_IAT,
        "DPOP_CLAIMS": claims,
        "DPOP_SIGNATURE": b64url(sign_p1363(DEVICE_D, f"troupe-connect-dpop-v1\n{claims}".encode())),
    }


def kotlin_literal(value) -> str:
    if isinstance(value, int):
        return f"{value:_}L"
    if '"' in value:
        return f'"""{value}"""'
    return f'"{value}"'


def read_kotlin_block(source: str, name: str) -> dict:
    """The `const val` string/long literals of `object <name> { ... }` (a const may wrap one line)."""
    start = source.index(f"object {name} {{")
    end = re.search(r"\n    \}\n", source[start:])
    block = source[start : start + end.end()]
    consts = {}
    for match in re.finditer(r'const val (\w+)\s*=\s*("""(.*?)"""|"(.*?)"|([\d_]+)L)', block, re.S):
        key = match.group(1)
        if match.group(5) is not None:
            consts[key] = int(match.group(5).replace("_", ""))
        else:
            consts[key] = match.group(3) if match.group(3) is not None else match.group(4)
    return consts


def check_rust_vectors(rust: dict) -> list:
    """The literals copied from the Rust tests still hang together."""
    problems = []
    digest = lambda text: b64url(hashlib.sha256(text.encode()).digest())  # noqa: E731
    tail = f"host\n{{}}\nnonce\n{digest('credential')}\n{digest(rust['PUBLIC_SPKI'])}"
    expected = {
        "WS_TRANSCRIPT": "troupe-auth-v2\n" + tail.format("ws"),
        "HTTP_TRANSCRIPT": "troupe-http-auth-v1\n" + tail.format("http"),
    }
    for key, value in expected.items():
        if rust[key].encode().decode("unicode_escape") != value:
            problems.append(f"Rust.{key} does not match the reference transcript")
    public = serialization.load_der_public_key(b64url_decode(rust["PUBLIC_SPKI"]))
    for signature, transcript in (("WS_SIGNATURE", "WS_TRANSCRIPT"), ("HTTP_SIGNATURE", "HTTP_TRANSCRIPT")):
        try:
            verify_p1363(public, expected[transcript].encode(), b64url_decode(rust[signature]))
        except InvalidSignature:
            problems.append(f"Rust.{signature} does not verify")
    fingerprint = b64url(hashlib.sha256(b64url_decode(rust["PUBLIC_SPKI"])).digest()[:16])
    if fingerprint != rust["PUBLIC_SPKI_FINGERPRINT"]:
        problems.append("Rust.PUBLIC_SPKI_FINGERPRINT does not match PUBLIC_SPKI")
    return problems


def main() -> int:
    self_test_rfc6979()
    vectors = fixed_vectors()
    if "--check" not in sys.argv[1:]:
        for key, value in vectors.items():
            print(f"const val {key} = {kotlin_literal(value)}")
        return 0

    source = VECTORS_KT.read_text()
    committed = read_kotlin_block(source, "Fixed")
    problems = [
        f"Fixed.{key}: committed {committed.get(key)!r}, generated {value!r}"
        for key, value in vectors.items()
        if committed.get(key) != value
    ]
    problems += check_rust_vectors(read_kotlin_block(source, "Rust"))
    for problem in problems:
        print(problem, file=sys.stderr)
    if problems:
        return 1
    print(f"OK: {len(vectors)} Fixed vectors and the Rust vectors match {VECTORS_KT.name}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
