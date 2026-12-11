#!/usr/bin/env python3
import re
import subprocess
import sys


NON_PROGRAM = (".github", "README.md", "docs", "chit", "assets", ".trivyignore.yaml", "VERSION")


def git(*args):
    return subprocess.check_output(["git", *args], text=True)


def without_yoin_version(text, lockfile):
    if lockfile:
        return "".join(
            re.sub(r'^version = "[^"]*"\n', "", block, count=1, flags=re.MULTILINE)
            if re.search(r'^name = "yoin"\n', block, re.MULTILINE) else block
            for block in re.split(r"(?=^\[\[package\]\]$)", text, flags=re.MULTILINE)
        )
    section_header = re.search(r"^\[package\]\n", text, re.MULTILINE)
    if section_header is None:
        return text
    before = text[:section_header.end()]
    package, *rest = re.split(r"(?=^\[)", text[section_header.end():], maxsplit=1, flags=re.MULTILINE)
    return before + re.sub(r'^version = "[^"]*"\n', "", package, count=1, flags=re.MULTILINE) + "".join(rest)


def without_release_metadata(text):
    return re.sub(r'^    <release version="[0-9]+\.[0-9]+\.[0-9]+"/>\n', "", text, flags=re.MULTILINE)


def has_program_changes(before, after, *, include_version=False):
    paths = git("diff", "--name-only", "--no-renames", "-z", before, after).split("\0")
    for path in filter(None, paths):
        if any(path == item or path.startswith(item + "/") for item in NON_PROGRAM):
            continue
        metadata = path == "packaging/flatpak/io.github.yrmuq.yoin.metainfo.xml"
        if not include_version and (metadata or path in {"Cargo.toml", "Cargo.lock"}):
            old = subprocess.run(["git", "show", f"{before}:{path}"], capture_output=True, text=True)
            new = subprocess.run(["git", "show", f"{after}:{path}"], capture_output=True, text=True)
            if old.returncode == new.returncode == 0:
                if metadata:
                    if without_release_metadata(old.stdout) == without_release_metadata(new.stdout):
                        continue
                elif without_yoin_version(old.stdout, path == "Cargo.lock") == without_yoin_version(new.stdout, path == "Cargo.lock"):
                    continue
        return True
    return False


if __name__ == "__main__":
    before, after, *options = sys.argv[1:]
    print("true" if has_program_changes(before, after, include_version="--include-version" in options) else "false")
