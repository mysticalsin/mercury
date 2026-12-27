#!/usr/bin/env python3
"""Fails when the source holds an https or wss host that docs/outbound.md does not list.

    python3 scripts/outbound.py          check
    python3 scripts/outbound.py --list   every host with the files that hold it

It reads what goes into the app: not tests, and not the code of other people's packages.
A listed host is one written between backquotes in the document.
The app directory also lets a person choose between bare host names, which are read too.
"""

import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
DOC = ROOT / "docs/outbound.md"
SOURCES = [
    "crates/*/src", "crates/*/data", "crates/*/migrations",
    "crates/hover/src-rust/src", "crates/hover/src-rust/native", "crates/hover/src-rust/build.rs",
    "apps/desktop/src", "apps/desktop/public", "apps/desktop/*.html", "apps/desktop/vite.config.ts",
    "apps/desktop/src-tauri/src", "apps/desktop/src-tauri/capabilities", "apps/desktop/src-tauri/build.rs",
    "apps/desktop/src-tauri/tauri.conf.json", "apps/desktop/src-tauri/*.plist",
]
ADDRESS = re.compile(r"""(?:https|wss)://([^\s"'`<>()\[\]/?#\\,;|]+)""", re.I)
# The licence list quotes the addresses of licence texts. The app shows them as text.
QUOTED = "apps/desktop/public/licences.txt"
# A test module at the top level of a Rust file, as rustfmt lays it out.
TEST_MODULE = re.compile(r"^#\[cfg\((?:test|all\(test[^\n]*\))\)\]\n(?:#\[[^\n]*\]\n)*(?:pub(?:\([a-z]+\))? )?mod \w+ \{.*?^\}", re.M | re.S)
# Names that can never be a real site (RFC 2606 and RFC 6761), and the addresses of examples.
RESERVED = re.compile(r"(^|\.)(example|invalid|test|localhost)$|(^|\.)example\.(com|org|net)(\.|$)")


def is_test(path):
    name = path.name
    return "tests" in path.parts or name == "tests.rs" or name.endswith(("_tests.rs", ".test.ts", ".test.tsx", ".test.js"))


def files():
    for pattern in SOURCES:
        for found in ROOT.glob(pattern):
            for path in [found] if found.is_file() else found.rglob("*"):
                if path.is_file() and not is_test(path.relative_to(ROOT)) and path != ROOT / QUOTED:
                    yield path


def host(found):
    name = found.split("@")[-1].lower().rstrip(".:")
    name = name.lstrip("$")
    return re.sub(r":\d+$", "", name)


def choices(data):
    """Host names that a choice in the app directory puts into an address."""
    for app in data["apps"]:
        for method in app["methods"]:
            for field in method.get("fields", []):
                for option in field.get("options", []):
                    if re.fullmatch(r"[a-z0-9-]+(\.[a-z0-9-]+)+", option["value"]):
                        yield option["value"]


def hosts():
    seen = {}
    for path in sorted(set(files())):
        try:
            text = path.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        if path.suffix == ".rs":
            text = TEST_MODULE.sub("", text)
        for found in ADDRESS.findall(text):
            name = host(found)
            # One word is not a site on the internet, except when a part of it is filled in later.
            if ("." not in name and "{" not in name) or RESERVED.search(name):
                continue
            seen.setdefault(name, set()).add(str(path.relative_to(ROOT)))
        if path.name == "apps.json":
            for name in choices(json.loads(text)):
                seen.setdefault(name, set()).add(str(path.relative_to(ROOT)))
    return seen


def main():
    seen = hosts()
    if "--list" in sys.argv:
        for name in sorted(seen):
            print(name, " ".join(sorted(seen[name])))
        return
    listed = {word.lower() for word in re.findall(r"`([^`\n]+)`", DOC.read_text(encoding="utf-8"))}
    missing = sorted(set(seen) - listed)
    for name in missing:
        print(f"Not listed in docs/outbound.md: {name}  ({', '.join(sorted(seen[name]))})", file=sys.stderr)
    if missing:
        sys.exit(1)
    print(f"{len(seen)} hosts in the source, all listed.")


if __name__ == "__main__":
    main()
