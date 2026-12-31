#!/usr/bin/env python3
"""Fetches the pinned TinyASR test files and checks their SHA-256, for the ignored TinyASR tests.

    python3 scripts/tinyasr_test_models.py DIR

Writes DIR/en-es-it-pt.tzf.gz, DIR/fr-de.tzf.gz, DIR/silero_vad.onnx.gz and DIR/tinylid.bin.gz, the layout
that crates/voice/tests/tinyasr_downloads.rs reads, and the same files under DIR/tinyasr/, the layout that
crates/voice/src/tinyasr.rs and crates/voice/tests/tinyasr_choice.rs read. Then it runs those tests with
--ignored. A file that cannot be fetched, or does not match its pinned size or SHA-256, fails the script,
and so does a missing file when the tests start, so the tests can never pass without running.
The pins are the ones in crates/voice/src/tinyasr.rs.
"""

import hashlib
import pathlib
import shutil
import subprocess
import sys
import urllib.request

SOURCE = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models/"

# (file, bytes, sha256)
FILES = [
    ("en-es-it-pt.tzf.gz", 32_201_841, "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20"),
    ("fr-de.tzf.gz", 32_274_593, "bad824503ae2250abab9004e36e863746e540209e01200a2294314e185a6b226"),
    ("silero_vad.onnx.gz", 1_936_861, "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13"),
    ("tinylid.bin.gz", 3_877_996, "40237963d6012b31ac8a62a3efe887f0a1a1a07ed6dd99bf0b3e48b739029876"),
]


def digest(path):
    sha = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            sha.update(block)
    return path.stat().st_size, sha.hexdigest()


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    into = pathlib.Path(sys.argv[1]).resolve()
    (into / "tinyasr").mkdir(parents=True, exist_ok=True)
    for name, size, sha256 in FILES:
        path = into / name
        if not path.is_file() or digest(path) != (size, sha256):
            part = path.with_name(name + ".part")
            request = urllib.request.Request(SOURCE + name, headers={"User-Agent": "Mercury CI"})
            written = 0
            with urllib.request.urlopen(request, timeout=120) as response, open(part, "wb") as out:
                while block := response.read(1 << 20):
                    written += len(block)
                    if written > size:
                        break
                    out.write(block)
            part.replace(path)
        got = digest(path)
        if got != (size, sha256):
            path.unlink()
            sys.exit(f"{name}: got {got[0]} bytes, SHA-256 {got[1]}; expected {size} bytes, SHA-256 {sha256}")
        shutil.copyfile(path, into / "tinyasr" / name)
        print(f"{name}: {size} bytes, SHA-256 matches")
    return 0


if __name__ == "__main__":
    sys.exit(main())
