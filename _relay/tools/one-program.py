"""one-program.py: lists every test file of three crates in tests/all.rs, and makes the files share the helpers of that program. Run again after a join."""
import os, re
ROOT = os.getcwd() + "/crates/"
OWN = {"local-brain-server": ["crew", "door", "floor"], "crew-core": ["computer", "floor", "hosts", "money", "people", "rooms", "web"]}       # Programs that keep their own root.
HEAD = """//! The test files of this crate as one program. A program for each would take over 100 MB and a
//! link of its own. A file that is missing here fails tests/programs.rs in workspace-core.

"""
for crate in ("crew-core", "workspace-core", "local-brain-server"):
    t = ROOT + crate + "/tests/"
    own = OWN.get(crate, [])
    files = sorted(f[:-3] for f in os.listdir(t) if f.endswith(".rs") and f != "all.rs" and f[:-3] not in own)
    folders = sorted(d for d in os.listdir(t) if os.path.isfile(t + d + "/main.rs") and d not in own)
    shared = [d for d in sorted(os.listdir(t)) if os.path.isfile(t + d + "/mod.rs")]
    text = HEAD + "".join(f"mod {d};\n" for d in shared) + ("\n" if shared else "")
    text += "".join(f"mod {f};\n" for f in files)
    text += "".join(f'#[path = "{d}/main.rs"]\nmod {d};\n' for d in folders)
    open(t + "all.rs", "w").write(text)
    for path in [t + f + ".rs" for f in files] + [t + d + "/main.rs" for d in folders]:
        s = open(path).read(); n = s
        for d in shared:
            n = re.sub(r'(#\[path = "\.\./%s/mod\.rs"\]\n)?(#\[allow\([a-z_, ]*\)\]\n)?^mod %s;' % (d, d), f"use crate::{d};", n, count=1, flags=re.M)
        if n != s: open(path, "w").write(n)
    c = ROOT + crate + "/Cargo.toml"; s = open(c).read()
    if "autotests" not in s:
        s = s.replace("license.workspace = true\n", "license.workspace = true\nautotests = false\n", 1)
        tests = '\n[[test]]\nname = "all"\n' + "".join(f'\n[[test]]\nname = "{d}"\npath = "tests/{d + ('/main' if os.path.isdir(t + d) else '')}.rs"\n' for d in own)
        i = s.index("\n[dependencies]"); s = s[:i] + tests + s[i:]
        open(c, "w").write(s)
    print(crate, len(files), "files,", len(folders), "folders, own:", own)
