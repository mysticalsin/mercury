#!/usr/bin/env python3
"""Starts a Mercury with made-up people to try it by hand, by script or with hand.mjs. Nothing touches your own Mercury.

  try.py mine <folder> <port> <program> <pages>      Mercury as on a person's own computer, and a browser window for it
  try.py company <folder> <port> <program> <pages>   a server: Ana owns it and the workspaces Studio and Lab, Ben is a member
                                                     of Studio, Cem of Lab; a browser window for Ana and one for Ben
  try.py ask <folder> <ana|ben|cem|-> <GET|POST|…> <address> [json]     one request to the company as that person
  try.py stop <folder>                               ends the program and its windows; the data stays

<program> is a built `local-brain`, <pages> the folder of the built interface (`vite build --outDir`). Start it again with
the same folder and it goes on with the same data. The windows are invisible; use them with
`node hand.mjs <folder>/window …` (company: `<folder>/ana` and `<folder>/ben`). MIC=<file.wav> is what the microphone hears.
Passwords, keys and cookies are made up and lie only in <folder>."""
import json, os, secrets, signal, subprocess, sys, time, urllib.error, urllib.request

HERE, CHROME = os.path.dirname(os.path.abspath(__file__)), "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"


def read(name, make=None):
    """What a file of the folder says; made once when `make` is given."""
    if make and not os.path.exists(f"{folder}/{name}"): write(name, make())
    with open(f"{folder}/{name}") as file: return file.read()


def write(name, text):
    os.makedirs(os.path.dirname(f"{folder}/{name}"), 0o700, exist_ok=True)
    with open(f"{folder}/{name}", "w") as file: file.write(str(text))


def stop():
    for name in ("pid", "window/chrome.pid", "ana/chrome.pid", "ben/chrome.pid"):
        try:
            pid = int(read(name))
            if folder in subprocess.run(["/bin/ps", "-o", "command=", "-p", str(pid)], capture_output=True, text=True).stdout: os.kill(pid, signal.SIGTERM)
        except (OSError, ValueError): pass
    time.sleep(1)


def answers(address):
    for _ in range(300):
        try: urllib.request.urlopen(address, timeout=2); return
        except urllib.error.HTTPError: return
        except OSError: time.sleep(.1)
    sys.exit(f"{address} does not answer; see {folder}/log")


def program(words, more):
    os.makedirs(f"{folder}/data", 0o700, exist_ok=True)
    env = {"PATH": os.environ["PATH"], "HOME": folder, "MERCURY_KEYCHAIN": "off", "MERCURY_STATE_DIR": f"{folder}/state", "HOVER_DATA_DIR": f"{folder}/hover", **more}
    with open(f"{folder}/log", "a") as log: started = subprocess.Popen(words, env=env, stdout=log, stderr=log, start_new_session=True)
    write("pid", started.pid)


def window(name, control, address, *steps):
    write(f"{name}/chrome.port", control)
    write(f"{name}/address", address)
    mic = os.environ.get("MIC")
    more = ["--disable-features=AudioServiceSandbox", "--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream", f"--use-file-for-fake-audio-capture={mic}%noloop"] if mic else []
    with open(f"{folder}/{name}/chrome.log", "a") as log:
        chrome = subprocess.Popen([CHROME, "--headless=new", f"--remote-debugging-port={control}", f"--user-data-dir={folder}/{name}/chrome", "--no-first-run", "--no-default-browser-check",
                                   "--disable-background-networking", "--disable-sync", "--mute-audio", *more, "--window-size=1360,900", "about:blank"], stdout=log, stderr=log, start_new_session=True)
    write(f"{name}/chrome.pid", chrome.pid)
    answers(f"http://127.0.0.1:{control}/json/version")
    subprocess.run(["node", f"{HERE}/hand.mjs", f"{folder}/{name}", *steps, f"open:{address}", "see"])


def ask(at, path, body=None, cookie="", method=None):
    head = {"Content-Type": "application/json", "X-Mercury": "local", "Origin": at, "Cookie": cookie}
    request = urllib.request.Request(at + path, body.encode() if isinstance(body, str) else None if body is None else json.dumps(body).encode(), head, method=method)
    try: return urllib.request.urlopen(request, timeout=30)
    except urllib.error.HTTPError as error: return error


def must(*words, **more):
    answer = ask(*words, **more)
    if answer.status >= 400: sys.exit(f"{words[1]} {answer.status} {answer.read()[:300]}")
    return answer.headers.get("set-cookie", "").split(";")[0], json.loads(answer.read() or b"{}")


def mine(port, binary, pages):
    token = read("token", lambda: secrets.token_hex(24))
    program([binary, "serve", "--vault", f"{folder}/data", "--port", port, "--ui-dir", pages], {"MERCURY_LAUNCH_TOKEN": token})
    answers(f"http://localhost:{port}/healthz")
    window("window", int(port) + 1, f"http://localhost:{port}/?k={token}")


def company(port, binary, pages):
    at = f"http://localhost:{port}"
    write("log", "")
    program([binary, "server", "--data", f"{folder}/data", "--host", "127.0.0.1", "--port", port, "--ui-dir", pages],
            {"MERCURY_SECRET_KEY": read("secret", lambda: secrets.token_hex(32)), "MERCURY_PUBLIC_URL": at, "MERCURY_INSIDE": "http://127.0.0.1:1234"})
    answers(f"{at}/healthz")
    device = {"device": "Browser"}
    if os.path.exists(f"{folder}/box.json"):
        box = json.loads(read("box.json"))
        for person in box["people"].values(): person["cookie"] = must(at, "/api/door/sign-in", {"address": person["address"], "password": person["password"], **device})[0]
    else:
        people = {n: {"address": f"{n}@example.invalid", "password": secrets.token_hex(12)} for n in ("ana", "ben", "cem")}
        def join(link, n): people[n]["cookie"] = must(at, "/api/door/join", {"code": link.split("#")[1], "address": people[n]["address"], "name": n.title(), "password": people[n]["password"], **device})[0]
        join(next(w.strip('",}') for w in read("log").replace('"', " ").split() if "/join#" in w), "ana")
        ana = people["ana"]["cookie"]
        spaces = {w: must(at, "/api/workspaces", {"name": w}, ana)[1]["id"] for w in ("Studio", "Lab")}
        for n, w in (("ben", "Studio"), ("cem", "Lab")):
            must(at, f"/api/w/{spaces[w]}/action/people.invite", {"address": people[n]["address"]}, ana)
            join(must(at, "/api/door/people/link", {"address": people[n]["address"], "workspace": spaces[w]}, ana)[1]["link"], n)
        box = {"at": at, "people": people, "workspaces": spaces}
    write("box.json", json.dumps(box, indent=1))
    for n, name in enumerate(("ana", "ben"), 1): window(name, int(port) + n, f"{at}/", f"cookie:{box['people'][name]['cookie']}")
    print("workspaces", box["workspaces"])


if len(sys.argv) < 3: sys.exit(__doc__)
what, folder, rest = sys.argv[1], os.path.abspath(sys.argv[2]), sys.argv[3:]
if what in ("mine", "company"): stop(); globals()[what](*rest)
elif what == "stop": stop()
elif what == "ask":
    who, method, path, *body = rest
    box = json.loads(read("box.json"))
    answer = ask(box["at"], path, *body, cookie=box["people"][who]["cookie"] if who != "-" else "", method=method)
    print(answer.status, answer.read(20000).decode(errors="replace"))
else: sys.exit(__doc__)
