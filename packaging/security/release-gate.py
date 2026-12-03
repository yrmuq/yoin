#!/usr/bin/env python3
import json
from pathlib import Path
import subprocess
import sys

from report import LOCKS, finding_key, released_fixes

PLATFORM = "x86_64-unknown-linux-gnu"


def blockers(report, cargo_tree, fixes_for=released_fixes):
    trees = {}
    for item in report["findings"]:
        target = item["target"]
        if item["severity"] not in {"HIGH", "CRITICAL"} or not item["fixed"]:
            continue
        if target not in LOCKS:
            raise ValueError(f"No platform verifier for {target}")
        if target not in trees:
            trees[target] = cargo_tree(target)
        if (item["package"], item["installed"]) not in trees[target]:
            continue
        for fixed in fixes_for(item):
            yield item, fixed


def cargo_tree(lockfile):
    manifest = str(Path(lockfile).with_name("Cargo.toml"))
    tree = subprocess.check_output(
        ["cargo", "tree", "--locked", "--target", PLATFORM, "--manifest-path", manifest,
         "--prefix", "none", "--format", "{p}", "--all-features"], text=True)
    packages = set()
    for line in tree.splitlines():
        name, version, *_ = line.split()
        packages.add((name, version.removeprefix("v")))
    return packages


if __name__ == "__main__":
    report_path, sha = sys.argv[1:]
    results = json.loads(Path(report_path).read_text())
    if results["sha"] != sha or results["targets"] != sorted(LOCKS):
        raise SystemExit("The release scan does not cover the expected commit and both Cargo projects")
    waivers = {finding_key(item): item["waivers"] for item in results["waived"]}
    blocked = False
    reported = set()
    for item, fixed in blockers(results, cargo_tree):
        reasons = waivers.get(finding_key(item), ())
        if reasons:
            for entry in reasons:
                waiver = entry["id"], entry["statement"], entry["expired_at"]
                if waiver not in reported:
                    print("Active waiver: {} — {} (expires {})".format(*waiver))
                    reported.add(waiver)
            continue
        blocked = True
        print(f'{item["severity"]} {item["advisory"]} {item["package"]} on {PLATFORM}: {item["installed"]} → {fixed}')
    sys.exit(blocked)
