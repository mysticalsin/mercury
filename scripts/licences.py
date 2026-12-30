#!/usr/bin/env python3
"""The other people's parts in Mercury and their licences, from the lock files and the sources on this computer.

    python3 scripts/licences.py                  show what is unknown or not allowed
    python3 scripts/licences.py --check          the same, and fail on either, or on a list that is out of date
    python3 scripts/licences.py --notices FILE   write the list with the licence texts
    python3 scripts/licences.py --sbom FILE      write a CycloneDX 1.5 component list

The sources have to be here first: `cargo fetch --locked` in the root and in apps/desktop/src-tauri, and
`pnpm install --frozen-lockfile` in apps/desktop. A part whose source is missing has an unknown licence.
"""

import argparse
import base64
import datetime
import json
import os
import pathlib
import re
import sys
import tomllib
import urllib.parse

ROOT = pathlib.Path(__file__).resolve().parent.parent
DESKTOP = ROOT / "apps/desktop"
CARGO_LOCKS = [ROOT / "Cargo.lock", DESKTOP / "src-tauri/Cargo.lock"]
LIST = DESKTOP / "public/licences.txt"

# Permissive licences, and MPL-2.0, which asks only that changes to its own files are published.
# Anything else fails until a person has decided about it.
ALLOWED = {
    "0BSD", "Apache-2.0", "BlueOak-1.0.0", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0", "CC-BY-4.0", "CC0-1.0",
    "CDLA-Permissive-2.0", "ISC", "MIT", "MIT-0", "MPL-2.0", "OFL-1.1", "Unicode-3.0", "Unlicense", "Zlib",
}
EXCEPTIONS = {"LLVM-exception"}
# npm packages that only a Mac installs, with the licence read from their package.json on a Mac.
ON_A_MAC_ONLY = {"fsevents@2.3.3": "MIT"}
TEXT_FILE = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicense)([-._].*)?$", re.I)
PLATFORM = re.compile(r"(aix|android|darwin|freebsd|linux|netbsd|openbsd|openharmony|sunos|win32).*$")


def allowed(expression):
    """Whether an SPDX expression can be met with licences from ALLOWED. `/` is an old way to write OR."""
    words = re.findall(r"\(|\)|[^\s()]+", expression.replace("/", " OR "))

    def either(at):
        ok, at = both(at)
        while at < len(words) and words[at] == "OR":
            other, at = both(at + 1)
            ok = ok or other
        return ok, at

    def both(at):
        ok, at = one(at)
        while at < len(words) and words[at] == "AND":
            other, at = one(at + 1)
            ok = ok and other
        return ok, at

    def one(at):
        if words[at] == "(":
            ok, at = either(at + 1)
            if words[at] != ")":
                raise ValueError(expression)
            return ok, at + 1
        ok, at = words[at] in ALLOWED, at + 1
        if at < len(words) and words[at] == "WITH":
            return ok and words[at + 1] in EXCEPTIONS, at + 2
        return ok, at

    try:
        ok, end = either(0)
    except (IndexError, ValueError):
        return False
    return ok and end == len(words)


def texts_in(folder):
    found = []
    for path in sorted(folder.iterdir()):
        if path.is_file() and TEXT_FILE.match(path.name):
            found.append(path.read_text(encoding="utf-8", errors="replace").strip())
    return found


def part(kind, name, version, licence=None, folder=None, shipped=True, checksum=None):
    return {
        "kind": kind, "name": name, "version": version, "licence": licence, "shipped": shipped,
        "texts": texts_in(folder) if folder else [], "checksum": checksum,
    }


def crates():
    home = pathlib.Path(os.environ.get("CARGO_HOME") or pathlib.Path.home() / ".cargo")
    registries = sorted((home / "registry/src").glob("*"))
    found = {}
    for lock in CARGO_LOCKS:
        for entry in tomllib.loads(lock.read_text(encoding="utf-8"))["package"]:
            # Without a source it is a folder of this repository.
            if "source" not in entry:
                continue
            name, version = entry["name"], entry["version"]
            licence = folder = None
            for registry in registries:
                manifest = registry / f"{name}-{version}" / "Cargo.toml"
                if manifest.is_file():
                    folder = manifest.parent
                    about = tomllib.loads(manifest.read_text(encoding="utf-8"))["package"]
                    licence = about.get("license")
                    break
            checksum = ("SHA-256", entry["checksum"]) if "checksum" in entry else None
            found[name, version] = part("cargo", name, version, licence, folder, checksum=checksum)
    return [found[key] for key in sorted(found)]


def pnpm_lock():
    """The entries of `packages` and, to tell what is shipped, of `importers` and `snapshots`."""
    packages, needs, direct = {}, {}, []
    section = key = group = dependency = None
    for line in (DESKTOP / "pnpm-lock.yaml").read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        depth = len(line) - len(line.lstrip(" "))
        name, _, value = line.strip().partition(":") if not line.strip().startswith("'") else quoted(line.strip())
        value = value.strip()
        if depth == 0:
            section = name
        elif section == "importers":
            if depth == 4:
                group = name
            elif depth == 6:
                dependency = name
            elif depth == 8 and name == "version" and group == "dependencies":
                direct.append(f"{dependency}@{value.split('(')[0]}")
        elif section == "packages":
            if depth == 2:
                key = name
                packages[key] = {"platform": False, "integrity": None}
            elif depth == 4 and name in ("os", "cpu"):
                packages[key]["platform"] = True
            elif depth == 4 and name == "resolution" and (hashed := re.search(r"sha512-([A-Za-z0-9+/=]+)", value)):
                packages[key]["integrity"] = base64.b64decode(hashed[1]).hex()
        elif section == "snapshots":
            if depth == 2:
                key = name.split("(")[0]
            elif depth == 4:
                group = name
            elif depth == 6 and group in ("dependencies", "optionalDependencies"):
                needs.setdefault(key, []).append(f"{name}@{value.strip(chr(39)).split('(')[0]}")
    shipped = set()
    while direct:
        at = direct.pop()
        if at not in shipped:
            shipped.add(at)
            direct.extend(needs.get(at, []))
    return packages, shipped


def quoted(line):
    """`'@scope/name@1.0.0': value`, split after the quoted key."""
    end = line.index("'", 1)
    return line[1:end], ":", line[end + 1:].lstrip(":")


def declared(about):
    licence = about.get("license") or about.get("licenses")
    if isinstance(licence, list):
        return " OR ".join(item.get("type", "?") for item in licence) or None
    if isinstance(licence, dict):
        return licence.get("type")
    return licence


def npm():
    installed = {}
    store = DESKTOP / "node_modules/.pnpm"
    for pattern in ("*/node_modules/*/package.json", "*/node_modules/@*/*/package.json"):
        for manifest in store.glob(pattern):
            about = json.loads(manifest.read_text(encoding="utf-8"))
            installed[f"{about.get('name')}@{about.get('version')}"] = (declared(about), manifest.parent)
    packages, shipped = pnpm_lock()
    found = []
    for key, entry in sorted(packages.items()):
        name, _, version = key.rpartition("@")
        licence, folder = installed.get(key, (None, None))
        if folder is None and entry["platform"]:
            # One build of a tool for each system, all from one project: the installed one speaks for them.
            family = PLATFORM.sub("", name)
            licence = ON_A_MAC_ONLY.get(key) or next(
                (other[0] for at, other in sorted(installed.items())
                 if family != name and at.startswith(family) and at.endswith("@" + version)), None)
        checksum = ("SHA-512", entry["integrity"]) if entry["integrity"] else None
        found.append(part("npm", name, version, licence, folder, key in shipped, checksum))
    return found


MIT_TERMS = """Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""


def copied(rust):
    """Code that lies inside this repository or inside a crate under another licence than the crate's."""
    found = [part("copied", "hover", "0.9.0", "MIT", ROOT / "crates/hover")]
    notices = (ROOT / "THIRD_PARTY_NOTICES.md").read_text(encoding="utf-8")
    lucide = part("copied", "Lucide icons", "in symbols.svg", "ISC AND MIT")
    lucide["texts"] = re.findall(r"## Lucide icons.*?```text\n(.*?)```", notices, re.S)
    found.append(lucide)
    sys_crate = next((c for c in rust if c["name"] == "whisper-rs-sys"), None)
    home = pathlib.Path(os.environ.get("CARGO_HOME") or pathlib.Path.home() / ".cargo")
    if sys_crate:
        folder = next(home.glob(f"registry/src/*/whisper-rs-sys-{sys_crate['version']}/whisper.cpp"), None)
        found.append(part("copied", "whisper.cpp and ggml", f"in whisper-rs-sys {sys_crate['version']}",
                          "MIT" if folder else None, folder))
    # Models carried in the release app (scripts/bundle_models.py). Both are MIT.
    whisper = part("copied", "Whisper Tiny speech model", "ggerganov/whisper.cpp@5359861c", "MIT")
    whisper["texts"] = ["MIT License\n\nCopyright (c) 2022 OpenAI\n\n" + MIT_TERMS]
    found.append(whisper)
    potion = part("copied", "potion-base-8M search model", "minishlab/potion-base-8M@bf8b0566", "MIT")
    potion["texts"] = ["MIT License\n\nCopyright (c) 2024 Minish Lab\n\n" + MIT_TERMS]
    found.append(potion)
    sqlite = next((c for c in rust if c["name"] == "libsqlite3-sys"), None)
    if sqlite:
        # SQLite is in the public domain and ships no licence file.
        found.append(part("copied", "SQLite", f"in libsqlite3-sys {sqlite['version']}", "Public Domain"))
    return found


def problems(parts):
    unknown = [p for p in parts if not p["licence"]]
    refused = [p for p in parts if p["licence"] and p["licence"] != "Public Domain" and not allowed(p["licence"])]
    return unknown, refused


def line(p):
    return f"  {p['name']}@{p['version']}  {p['licence'] or 'licence not read: source not on this computer'}"


def notices(parts):
    groups = [
        ("Code copied into Mercury", [p for p in parts if p["kind"] == "copied"]),
        ("Rust crates named in the lock files (not every one is built into the Mac app)",
         [p for p in parts if p["kind"] == "cargo"]),
        ("npm packages built into the interface", [p for p in parts if p["kind"] == "npm" and p["shipped"]]),
        ("npm packages that only build and test it", [p for p in parts if p["kind"] == "npm" and not p["shipped"]]),
    ]
    out = ["Mercury: open source parts and their licences", "Made by scripts/licences.py. Do not edit."]
    for title, listed in groups:
        out += ["", f"{title} ({len(listed)})", ""] + [line(p) for p in listed]
    users = {}
    for p in parts:
        if p["shipped"]:
            for text in p["texts"]:
                # The same words with other line breaks are one text.
                users.setdefault(" ".join(text.split()), (text, []))[1].append(f"{p['name']} {p['version']}")
    out += ["", "Licence texts", "", "As found in the sources. A part without a file of its own is listed above only."]
    for text, names in users.values():
        out += ["", "-" * 72, ", ".join(names), "-" * 72, "", text]
    return "\n".join(out) + "\n"


def names_in(text):
    """Every `name@version` of the list, so that it can be held against the lock files."""
    return sorted(re.findall(r"^  (\S[^\n]*?@[^\n]*?)  ", text.split("\nLicence texts\n")[0], re.M))


def sbom(parts):
    version = json.loads((DESKTOP / "src-tauri/tauri.conf.json").read_text(encoding="utf-8"))["version"]
    components = []
    for p in parts:
        ref = f"mercury:{urllib.parse.quote(p['name'])}@{urllib.parse.quote(p['version'])}"
        if p["kind"] != "copied":
            ref = f"pkg:{p['kind']}/{urllib.parse.quote(p['name'])}@{urllib.parse.quote(p['version'])}"
        item = {"type": "library", "bom-ref": ref, "name": p["name"], "version": p["version"],
                "scope": "required" if p["shipped"] else "excluded"}
        if p["kind"] != "copied":
            item["purl"] = ref
        if p["licence"] == "Public Domain":
            item["licenses"] = [{"license": {"name": "Public Domain"}}]
        elif p["licence"]:
            item["licenses"] = [{"expression": p["licence"].replace("/", " OR ")}]
        if p["checksum"]:
            item["hashes"] = [{"alg": p["checksum"][0], "content": p["checksum"][1]}]
        components.append(item)
    return {
        "bomFormat": "CycloneDX", "specVersion": "1.5", "version": 1,
        "metadata": {
            "timestamp": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
            "component": {"type": "application", "name": "Mercury", "version": version},
        },
        "components": components,
    }


def main():
    arguments = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    arguments.add_argument("--check", action="store_true")
    arguments.add_argument("--notices", type=pathlib.Path)
    arguments.add_argument("--sbom", type=pathlib.Path)
    asked = arguments.parse_args()

    rust = crates()
    parts = copied(rust) + rust + npm()
    text = notices(parts)
    if asked.notices:
        asked.notices.write_text(text, encoding="utf-8")
    if asked.sbom:
        asked.sbom.write_text(json.dumps(sbom(parts), indent=1) + "\n", encoding="utf-8")
    unknown, refused = problems(parts)
    for p in unknown:
        print(f"Unknown licence: {p['kind']} {p['name']}@{p['version']}", file=sys.stderr)
    for p in refused:
        print(f"Licence not allowed: {p['kind']} {p['name']}@{p['version']}: {p['licence']}", file=sys.stderr)
    stale = asked.check and (not LIST.is_file() or names_in(LIST.read_text(encoding="utf-8")) != names_in(text))
    if stale:
        print(f"{LIST.relative_to(ROOT)} does not match the lock files. Write it again with --notices.", file=sys.stderr)
    print(f"{len(parts)} parts, {len(unknown)} unknown, {len(refused)} not allowed.")
    if asked.check and (unknown or refused or stale):
        sys.exit(1)


if __name__ == "__main__":
    main()
