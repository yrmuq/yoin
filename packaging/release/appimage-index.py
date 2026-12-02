#!/usr/bin/env python3
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.request

IMAGE = "yoin-x86_64.AppImage"
CONTROL = IMAGE + ".zsync"
RELEASE = re.compile(r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")
RELEASES = "https://github.com/yrmuq/yoin/releases/download"


def published_appimages(releases):
    images = {}
    for release in releases:
        version = RELEASE.fullmatch(release["tag_name"])
        if release["draft"] or not version:
            continue
        rank = tuple(map(int, version.groups()))
        if release["prerelease"] != (rank[2] > 0):
            continue
        asset = next((asset for asset in release["assets"] if asset["name"] == IMAGE and asset["state"] == "uploaded"), None)
        if asset:
            images[rank] = (release, asset)
    return images


def generate(releases, folder):
    images = published_appimages(releases)
    if not images:
        raise ValueError("No published x86_64 AppImages")
    release, image = images[max(images)]
    url = f'{RELEASES}/{release["tag_name"]}/{IMAGE}'
    target = (folder / "appimage" / "prerelease" / CONTROL).resolve()
    with tempfile.TemporaryDirectory() as tmp:
        source = Path(tmp) / IMAGE
        with urllib.request.urlopen(url, timeout=30) as response, source.open("wb") as stream:
            shutil.copyfileobj(response, stream)
        with source.open("rb") as stream:
            digest = "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()
        if source.stat().st_size != image["size"] or digest != image["digest"]:
            raise ValueError("Published AppImage checksum mismatch")
        with source.open("rb") as stream:
            sha1 = hashlib.file_digest(stream, "sha1").hexdigest()
        subprocess.run(["zsyncmake", "-u", url, IMAGE], cwd=tmp, check=True)
        control = (Path(tmp) / CONTROL).read_bytes()
        header, separator, blocks = control.partition(b"\n\n")
        expected = [f"Filename: {IMAGE}", f"Length: {image['size']}", f"URL: {url}", f"SHA-1: {sha1}"]
        if not separator or not blocks or not all(line.encode() in header.splitlines() for line in expected):
            raise ValueError("Generated zsync does not match the published AppImage")
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(control)
        print(f'{target.name}: {release["tag_name"]}')


if __name__ == "__main__":
    generate([release for page in json.load(sys.stdin) for release in page], Path(sys.argv[1]))
