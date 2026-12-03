#!/usr/bin/env python3
"""Resolve only the yoin version when merging the stable branch."""

import pathlib
import re
import subprocess
import sys
import tempfile

REF = sys.argv[1]
MANIFESTS = {
    'Cargo.toml': r'(\[package\]\nname = "yoin"\nversion = ")([^"\n]+)(")',
    'Cargo.lock': r'(\[\[package\]\]\nname = "yoin"\nversion = ")([^"\n]+)(")',
}


def git(*args):
    return subprocess.check_output(['git', *args], text=True)


def set_version(text, pattern, version):
    result, count = re.subn(pattern, lambda match: match[1] + version + match[3], text)
    if count != 1:
        raise ValueError('Expected exactly one yoin version')
    return result


conflicts = set(git('diff', '--name-only', '--diff-filter=U').splitlines())
if conflicts - MANIFESTS.keys():
    sys.exit('Unresolved files: ' + ', '.join(sorted(conflicts)))
changes = {}
for path, pattern in MANIFESTS.items():
    version = re.search(pattern, git('show', f'{REF}:{path}'))
    if not version:
        sys.exit(f'{path} does not contain the yoin version on {REF}')
    main_version = version[2]
    if path in conflicts:
        with tempfile.TemporaryDirectory() as work:
            stages = [pathlib.Path(work, str(stage)) for stage in (2, 1, 3)]
            for file in stages:
                file.write_text(set_version(git('show', f':{file.name}:{path}'), pattern, main_version))
            merge = subprocess.run(['git', 'merge-file', '-p', *stages], text=True, capture_output=True)
            if merge.returncode:
                sys.exit(f'{path} conflicts outside the yoin version')
            changes[path] = merge.stdout
    else:
        changes[path] = set_version(pathlib.Path(path).read_text(), pattern, main_version)
for path, text in changes.items():
    pathlib.Path(path).write_text(text)
subprocess.run(['git', 'add', '--', *changes], check=True)
