#!/usr/bin/env python3
"""Refresh the explicit versions used by CI and AppImage packaging."""
import json
import re
import subprocess
from pathlib import Path
from urllib.request import urlopen


def command(*args):
    return subprocess.check_output(args, text=True)


def fetch(url):
    with urlopen(url, timeout=30) as response:
        return response.read().decode()


def numeric(text):
    return tuple(map(int, text.split(".")))


def replace(path, text):
    if path.read_text() != text:
        path.write_text(text)


def main():
    ubuntu_versions = re.findall(r"^Version: (\d+\.\d+)(?:\.\d+)? LTS$", fetch(
        "https://changelogs.ubuntu.com/meta-release-lts"), re.MULTILINE)
    ubuntu = max(ubuntu_versions, key=numeric)
    image = ubuntu.replace(".", "")
    for suffix in ("", "-Arm64"):
        command("gh", "api", "--silent", f"repos/actions/runner-images/contents/images/ubuntu/Ubuntu{image}{suffix}-Readme.md")
    fedora_info = json.loads(fetch("https://bodhi.fedoraproject.org/releases/?state=current"))["releases"]
    fedora = str(max(int(item["version"]) for item in fedora_info if re.fullmatch(r"F[0-9]+", item["name"])))
    flatpak_info = command("flatpak", "remote-ls", "--user", "--runtime", "--columns=ref", "flathub")
    kde = max(re.findall(r"^(?:runtime/)?org\.kde\.Platform/x86_64/([0-9]+\.[0-9]+)$", flatpak_info, re.MULTILINE), key=numeric)
    release = json.loads(command("gh", "api", "repos/AppImage/appimagetool/releases/latest"))
    asset, = [asset for asset in release["assets"] if asset["name"] == "appimagetool-x86_64.AppImage"]
    digest = asset["digest"]
    url = asset["browser_download_url"]
    if not re.fullmatch(r"sha256:[0-9a-f]{64}", digest or "") or not re.fullmatch(
        r"https://github\.com/AppImage/appimagetool/releases/download/[-.a-zA-Z0-9]+/appimagetool-x86_64\.AppImage", url
    ):
        raise ValueError("The published appimagetool asset lacks a verified pin")
    for path in Path(".github/workflows").glob("*.yml"):
        updated = re.sub(r"(?m)(runs-on: ubuntu-)\d+\.\d+", rf"\g<1>{ubuntu}", path.read_text())
        updated = re.sub(r"(?<=ubuntu:)\d+\.\d+", ubuntu, updated)
        updated = re.sub(r"(?<=fedora:)\d+", fedora, updated)
        replace(path, updated)
    flatpak = Path("packaging/flatpak/io.github.yrmuq.yoin.yml")
    replace(flatpak, re.sub(r'(?m)^runtime-version: "[^"]+"$', f'runtime-version: "{kde}"', flatpak.read_text()))
    appimage = Path("packaging/appimage/build.sh")
    updated = re.sub(r'^TOOL_URL="[^"]+"$', f'TOOL_URL="{url}"', appimage.read_text(), flags=re.MULTILINE)
    updated = re.sub(r'^TOOL_SHA="[^"]+"$', f'TOOL_SHA="{digest.removeprefix("sha256:")}"', updated, flags=re.MULTILINE)
    replace(appimage, updated)
    print(f"Ubuntu {ubuntu}, Fedora {fedora}, KDE runtime {kde}, appimagetool {release['tag_name']}")


if __name__ == "__main__":
    main()
