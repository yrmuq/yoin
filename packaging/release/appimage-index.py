#!/usr/bin/env python3
import hashlib
import json
from pathlib import Path
import re
import sys
import urllib.request

IMAGE = "yoin-x86_64.AppImage"
CONTROL = IMAGE + ".zsync"
RELEASE = re.compile(r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")
RELEASES = "https://github.com/yrmuq/yoin/releases/download"


def published_pairs(releases):
    pairs = {}
    for release in releases:
        version = RELEASE.fullmatch(release["tag_name"])
        if release["draft"] or not version:
            continue
        assets = {asset["name"]: asset for asset in release["assets"] if asset["state"] == "uploaded"}
        if IMAGE in assets and CONTROL in assets:
            pairs[tuple(map(int, version.groups()))] = (release, assets[IMAGE], assets[CONTROL])
    return pairs


def redirect_control(control, image, tag):
    header, separator, checksums = control.partition(b"\n\n")
    if not separator or not checksums or not header.startswith(b"zsync: "):
        raise ValueError(f"{tag}: invalid zsync file")
    lines = header.splitlines()
    if f"Filename: {IMAGE}".encode() not in lines or f'Length: {image["size"]}'.encode() not in lines:
        raise ValueError(f"{tag}: zsync does not describe the published AppImage")
    if not any(re.fullmatch(rb"SHA-1: [a-fA-F0-9]{40}", line) for line in lines):
        raise ValueError(f"{tag}: zsync has no AppImage checksum")
    # Only the download location changes; the byte checksums are from the final image.
    lines = [line for line in lines if not line.startswith(b"URL: ")]
    lines.append(f"URL: {RELEASES}/{tag}/{IMAGE}".encode())
    return b"\n".join(lines) + separator + checksums


def generate(releases, folder):
    pairs = published_pairs(releases)
    if not pairs:
        raise ValueError("No published x86_64 AppImage pairs")
    best = max(pairs)
    release, image, zsync = pairs[best]
    with urllib.request.urlopen(f'{RELEASES}/{release["tag_name"]}/{CONTROL}', timeout=30) as response:
        control = response.read(zsync["size"] + 1)
    if len(control) != zsync["size"] or f"sha256:{hashlib.sha256(control).hexdigest()}" != zsync["digest"]:
        raise ValueError("Published zsync checksum mismatch")
    routed = redirect_control(control, image, release["tag_name"])
    folder.mkdir(parents=True, exist_ok=True)
    for installed, (old, _, _) in sorted(pairs.items()):
        if not old["prerelease"]:
            continue
        # If the installed version is the highest one, its own digest suppresses the update.
        target = folder / "appimage" / old["tag_name"] / CONTROL
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(routed)
        print(f'{old["tag_name"]} -> {release["tag_name"]}' if installed < best else f'{old["tag_name"]}: current')


if __name__ == "__main__":
    generate([release for page in json.load(sys.stdin) for release in page], Path(sys.argv[1]))
