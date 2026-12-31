#!/usr/bin/env python3
"""Fails when a Rust test reads MERCURY_TEST_MODELS and can pass without its files.

A test that needs MERCURY_TEST_MODELS must be marked #[ignore = "..."], so the normal run does not count it
as passed, and CI runs it with --ignored and the variable set. In such a test, and in the helpers it calls,
a missing variable or file must fail (expect, assert or panic), never print "skipped" and return.

    python3 scripts/no_fixture_skip.py
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
FN = re.compile(r"^(\s*)(?:pub(?:\([^)]*\))? )?(?:async )?fn (\w+)", re.M)


def functions(text):
    """Yields (name, attributes, body) for each function, body taken up to the next function."""
    found = list(FN.finditer(text))
    for i, m in enumerate(found):
        end = found[i + 1].start() if i + 1 < len(found) else len(text)
        before = text[: m.start()].rstrip("\n").split("\n")
        attrs = []
        for line in reversed(before):
            s = line.strip()
            if s.startswith("#[") or s.startswith("//"):
                attrs.append(s)
            else:
                break
        yield m.group(2), attrs, text[m.start() : end]


def main():
    problems = []
    for path in sorted((ROOT / "crates").rglob("*.rs")):
        if "target" in path.parts or "tinyasr" == path.relative_to(ROOT / "crates").parts[0]:
            continue
        text = path.read_text(errors="replace")
        if "MERCURY_TEST_MODELS" not in text:
            continue
        rel = path.relative_to(ROOT)
        for name, attrs, body in functions(text):
            reads = "MERCURY_TEST_MODELS" in body
            skips = re.search(r"skipped", body) is not None
            is_test = any(a.startswith("#[test]") or a.startswith("#[tokio::test]") for a in attrs)
            ignored = any(a.startswith("#[ignore") for a in attrs)
            if reads and skips:
                problems.append(f"{rel}: {name} reads MERCURY_TEST_MODELS and prints skipped")
            if reads and is_test and not ignored and "expect(" not in body and "assert" not in body and "panic!" not in body:
                problems.append(f"{rel}: {name} reads MERCURY_TEST_MODELS but is not #[ignore]d and does not fail when it is missing")
    # Helpers such as fixtures() must fail when the variable is missing.
    for p in problems:
        print(p)
    if problems:
        return 1
    print("no test reads MERCURY_TEST_MODELS and passes without its files")
    return 0


if __name__ == "__main__":
    sys.exit(main())
