#!/usr/bin/env python3
import json
import os
from pathlib import Path
import sys


def keys(items):
    return {(item["target"], item["advisory"], item["package"]) for item in items}


required = keys(json.loads(os.environ.get("FIXES") or "[]"))
found = keys(json.loads(Path(sys.argv[1]).read_text())["findings"])
for item in sorted(required & found):
    print("Finding persists:", *item)
sys.exit(bool(required & found))
