#!/usr/bin/env python3
import json
from pathlib import Path
import re
import sys

release = json.load(sys.stdin)
tag = release["tag_name"]
if release["draft"] or release["prerelease"] or not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag):
    raise SystemExit("Expected a published stable Trivy release")
version = tag[1:]
asset = next(asset for asset in release["assets"] if asset["name"] == f"trivy_{version}_Linux-64bit.tar.gz")
digest = asset["digest"]
if not re.fullmatch(r"sha256:[a-f0-9]{64}", digest):
    raise SystemExit("Published Trivy archive has no verified digest")
path = Path(sys.argv[1])
text = path.read_text()
text, version_count = re.subn(r"^version=[0-9]+\.[0-9]+\.[0-9]+$", f"version={version}", text, flags=re.M)
text, digest_count = re.subn(r"^digest=[a-f0-9]{64}$", f"digest={digest[7:]}", text, flags=re.M)
if (version_count, digest_count) != (1, 1):
    raise SystemExit("Could not locate the Trivy pin")
path.write_text(text)
