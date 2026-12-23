# Keep both sides of conflicts that only add module lines, sorted. Anything else is left alone.
import re
import subprocess

LINE = re.compile(r"\s*(pub )?mod \w+;$|\s*&crate::\w+::MODULE,$")


def both(match):
    lines = [x for x in (match[1] + match[2]).splitlines() if x.strip()]
    if not all(LINE.match(x) for x in lines):
        return match[0]
    return "\n".join(sorted(set(lines))) + "\n"


names = subprocess.run(["git", "diff", "--name-only", "--diff-filter=U"], capture_output=True, text=True).stdout
for path in names.split():
    text = open(path).read()
    text = re.sub(r"<<<<<<< [^\n]*\n(.*?)=======\n(.*?)>>>>>>> [^\n]*\n", both, text, flags=re.S)
    open(path, "w").write(text)
    print(path, "LEFT" if "<<<<<<<" in text else "ok")
