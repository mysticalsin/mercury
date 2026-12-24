"""one-program.py: lists every test file of three crates in tests/all.rs, and makes the files share the helpers of that program. Run again after a join."""
import os, re
ROOT = os.getcwd() + "/crates/"
OWN = {"local-brain-server": ["crew", "door", "floor"], "crew-core": ["computer", "floor", "hosts", "money", "people", "rooms", "web"]}       # Programs that keep their own root.
# Helpers of another crate, loaded once for the whole program: {crate: {name: path}}.
LENT = {"local-brain-server": {"speech": "../../voice/tests/common/mod.rs"}, "crew-core": {"vendor": "../../app-directory/tests/common/mod.rs"}}
HEAD = """//! The test files of this crate as one program. A program for each would take over 100 MB and a
//! link of its own. A file that is missing here fails tests/programs.rs in workspace-core.

"""
for crate in ("crew-core", "workspace-core", "local-brain-server"):
    t = ROOT + crate + "/tests/"
    own = OWN.get(crate, [])
    files = sorted(f[:-3] for f in os.listdir(t) if f.endswith(".rs") and f != "all.rs" and f[:-3] not in own)
    folders = sorted(d for d in os.listdir(t) if os.path.isfile(t + d + "/main.rs") and d not in own)
    shared = [d for d in sorted(os.listdir(t)) if os.path.isfile(t + d + "/mod.rs")]
    lent = LENT.get(crate, {})
    # A file that needs a feature of the crate keeps the line that says so.
    before = open(t + "all.rs").read() if os.path.isfile(t + "all.rs") else ""
    when = {name: line for line, name in re.findall(r'(#\[cfg\([^\n]*\)\]\n)(?:#\[path = "[^"]*"\]\n)?mod (\w+);', before)}
    text = HEAD + "".join(f'{when.get(d, "")}#[path = "{p}"]\nmod {d};\n' for d, p in lent.items()) + "".join(f"{when.get(d, '')}mod {d};\n" for d in shared) + ("\n" if shared or lent else "")
    text += "".join(f"{when.get(f, '')}mod {f};\n" for f in files)
    text += "".join(f'{when.get(d, "")}#[path = "{d}/main.rs"]\nmod {d};\n' for d in folders)
    open(t + "all.rs", "w").write(text)
    for path in [t + f + ".rs" for f in files] + [t + d + "/main.rs" for d in folders]:
        s = open(path).read(); n = s
        for d in shared:
            n = re.sub(r'(#\[path = "\.\./%s/mod\.rs"\]\n)?(#\[allow\([a-z_, ]*\)\]\n)?^mod %s;' % (d, d), f"use crate::{d};", n, count=1, flags=re.M)
        for d, p in lent.items():
            n = re.sub(r'#\[path = "%s"\]\n(?:#\[allow\([a-z_, ]*\)\]\n)?mod (\w+);' % re.escape(p), lambda m: f"use crate::{d};" if m[1] == d else f"use crate::{d} as {m[1]};", n, count=1)
        if n != s: open(path, "w").write(n)
    c = ROOT + crate + "/Cargo.toml"; s = open(c).read()
    if "autotests" not in s:
        s = s.replace("license.workspace = true\n", "license.workspace = true\nautotests = false\n", 1)
        tests = '\n[[test]]\nname = "all"\n' + "".join(f'\n[[test]]\nname = "{d}"\npath = "tests/{d + ('/main' if os.path.isdir(t + d) else '')}.rs"\n' for d in own)
        i = s.index("\n[dependencies]"); s = s[:i] + tests + s[i:]
        open(c, "w").write(s)
    print(crate, len(files), "files,", len(folders), "folders, own:", own)
