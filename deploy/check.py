#!/usr/bin/env python3
"""Proves the server image on this machine with one command: python3 deploy/check.py

It builds the image, gives it an empty disk that belongs to root, starts it behind Caddy at
https://localhost, lets two people join, restarts it and signs both in again. It prints the time the
build took and the size of the image, and removes what it made (a project of its own, never yours).

python3 deploy/check.py --url http://localhost:47300 --link <owner link> runs only the two people
against a server that is already there.
"""

import argparse
import http.cookiejar
import json
import os
import re
import secrets
import ssl
import subprocess
import sys
import time
import urllib.request

PASSWORD = secrets.token_urlsafe(18)
PEOPLE = ("owner@example.invalid", "member@example.invalid")


class Browser:
    def __init__(self, url):
        self.url = url
        # Only Caddy's own certificate for localhost is let through.
        context = ssl._create_unverified_context() if url.startswith("https://localhost") else None
        self.open = urllib.request.build_opener(
            urllib.request.ProxyHandler({}),
            urllib.request.HTTPSHandler(context=context),
            urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()),
        ).open

    def call(self, path, body=None):
        headers = {"X-Mercury": "local", "Origin": self.url}
        data = None
        if body is not None:
            headers["Content-Type"] = "application/json"
            data = json.dumps(body).encode()
        with self.open(urllib.request.Request(self.url + path, data, headers), timeout=60) as answer:
            text = answer.read()
        return json.loads(text) if text[:1] in (b"{", b"[") else text.decode()


def owner_link(log, url):
    """The one-time link for this address in what the server printed. The line it first prints is
    JSON, so the link ends where the characters of its code end."""
    return re.search(re.escape(url) + r"/join#[A-Za-z0-9._-]+", log).group(0)


def join(url, link, address, name):
    browser = Browser(url)
    code = link.split("/join#", 1)[1]
    browser.call("/api/door/join", {"code": code, "address": address, "name": name, "password": PASSWORD})
    return browser


def two_people(url, link):
    owner = join(url, link, PEOPLE[0], "Robin")
    workspace = owner.call("/api/workspaces", {"name": "Studio"})["id"]
    owner.call(f"/api/w/{workspace}/action/people.invite", {"address": PEOPLE[1]})
    made = owner.call("/api/door/people/link", {"address": PEOPLE[1], "workspace": workspace})
    member = join(url, made["link"], "", "Sam")
    assert member.call(f"/api/w/{workspace}")["id"] == workspace, "the second person sees the workspace"
    assert "<" in owner.call("/"), "the interface is served"
    print("Two people joined and share a workspace.")
    return workspace


def sign_in_again(url, workspace):
    for address in PEOPLE:
        browser = Browser(url)
        browser.call("/api/door/sign-in", {"address": address, "password": PASSWORD})
        assert browser.call(f"/api/w/{workspace}")["id"] == workspace
    print("After a restart both sign in again and find their workspace.")


def wait(url):
    for _ in range(120):
        try:
            if Browser(url).call("/healthz") == "ok":
                return
        except OSError:
            pass
        time.sleep(1)
    sys.exit("The server did not answer at " + url)


def image():
    folder = os.path.dirname(os.path.abspath(__file__))
    env = dict(os.environ, MERCURY_DOMAIN="localhost", MERCURY_SECRET_KEY=secrets.token_hex(32))
    compose = ["docker", "compose", "-p", "mercury-check", "-f", os.path.join(folder, "compose.yaml")]

    def run(*more, **kw):
        return subprocess.run([*compose, *more], env=env, check=True, **kw)

    url = "https://localhost"
    try:
        started = time.monotonic()
        run("build")
        print(f"Built in {time.monotonic() - started:.0f} seconds.")
        size = subprocess.run(
            ["docker", "image", "inspect", "mercury-check-mercury", "--format", "{{.Size}}"],
            check=True, capture_output=True, text=True)
        print(f"The image is {int(size.stdout) / 1e6:.0f} MB.")
        # An empty disk that belongs to root, as some hosts give it.
        run("run", "--rm", "--no-deps", "--entrypoint", "chown", "mercury", "0:0", "/data")
        run("up", "-d")
        wait(url)
        log = run("logs", "mercury", capture_output=True, text=True).stdout
        link = owner_link(log, url)
        workspace = two_people(url, link)
        run("restart", "mercury")
        wait(url)
        sign_in_again(url, workspace)
        run("exec", "-T", "mercury", "local-brain", "admin", "people", "--data", "/data")
        owner = run("exec", "-T", "mercury", "stat", "-c", "%u", "/data/workspace.sqlite",
                    capture_output=True, text=True).stdout.strip()
        assert owner == "10001", "the database belongs to the ordinary user"
    finally:
        subprocess.run([*compose, "down", "--volumes"], env=env, check=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--url")
    parser.add_argument("--link")
    asked = parser.parse_args()
    if asked.url:
        sign_in_again(asked.url, two_people(asked.url, asked.link))
    else:
        image()
