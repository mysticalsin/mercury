#!/usr/bin/env python3
"""Fetches the models that the release app carries, from pinned revisions, and checks their SHA-256.

    python3 scripts/bundle_models.py            fetch what is missing, then check every file
    python3 scripts/bundle_models.py --check    check every file, fetch nothing
    python3 scripts/bundle_models.py --into DIR put the files in DIR instead of the Tauri resources
    python3 scripts/bundle_models.py --app Mercury.app
                                          check the models inside a built macOS app, in Contents/Resources/models

The files go to apps/desktop/src-tauri/models, which tauri.conf.json ships as the "models" resource.
They are never committed. A file that does not match its pinned size or SHA-256 is removed and the
script exits 1, so a release is never built with a changed or damaged model. The pins are the ones
in crates/voice/src/models.rs and crates/workspace-core/src/embed.rs, and a test holds them equal.
"""

import argparse
import hashlib
import pathlib
import sys
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
INTO = ROOT / "apps/desktop/src-tauri/models"

WHISPER = "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/"
POTION = "https://huggingface.co/minishlab/potion-base-8M/resolve/bf8b056651a2c21b8d2565580b8569da283cab23/"

# (path inside the models folder, address, bytes, sha256)
FILES = [
    # Whisper Tiny, the smallest model that hears every language. The default language is "auto".
    ("ggml-tiny.bin", WHISPER + "ggml-tiny.bin", 77_691_713,
     "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21"),
    ("potion-base-8M/model.safetensors", POTION + "model.safetensors", 30_236_760,
     "f65d0f325faadc1e121c319e2faa41170d3fa07d8c89abd48ca5358d9a223de2"),
    ("potion-base-8M/tokenizer.json", POTION + "tokenizer.json", 683_666,
     "e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50"),
]


def digest(path):
    sha = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            sha.update(block)
    return path.stat().st_size, sha.hexdigest()


def problem(path, size, sha256):
    if not path.is_file():
        return "missing"
    got_size, got = digest(path)
    if got_size != size:
        return f"{got_size} bytes, expected {size}"
    if got != sha256:
        return f"SHA-256 {got}, expected {sha256}"
    return None


def fetch(url, path, size):
    path.parent.mkdir(parents=True, exist_ok=True)
    part = path.with_name(path.name + ".part")
    request = urllib.request.Request(url, headers={"User-Agent": "Mercury release build"})
    written = 0
    with urllib.request.urlopen(request, timeout=60) as response, open(part, "wb") as out:
        while block := response.read(1 << 20):
            written += len(block)
            if written > size:
                break
            out.write(block)
    part.replace(path)


def main():
    asked = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    asked.add_argument("--check", action="store_true")
    asked.add_argument("--into", type=pathlib.Path, default=INTO)
    asked.add_argument("--app", type=pathlib.Path)
    args = asked.parse_args()
    if args.app:
        args.check = True
        args.into = args.app / "Contents" / "Resources" / "models"
        print(f"Checking the models in {args.into}")
    failed = False
    for name, url, size, sha256 in FILES:
        path = args.into / name
        why = problem(path, size, sha256)
        if why and not args.check and why != "missing" or (why == "missing" and not args.check):
            if why != "missing":
                print(f"{name}: {why}; fetching it again")
            try:
                fetch(url, path, size)
            except OSError as error:
                print(f"{name}: could not be fetched: {error}", file=sys.stderr)
                failed = True
                continue
            why = problem(path, size, sha256)
        if why:
            print(f"{name}: {why}", file=sys.stderr)
            if path.is_file():
                path.unlink()
            failed = True
        else:
            print(f"{name}: {size} bytes, SHA-256 {sha256}, ok")
    if failed:
        print("The bundled models are not the pinned ones. The build stops.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
