#!/usr/bin/env python3
import datetime as dt
import json
from pathlib import Path
import re
import sys
import urllib.request

LOCKS = ("Cargo.lock", "packaging/tools/Cargo.lock")
NAME = re.compile(r"[A-Za-z0-9_-]+")
RELEASE = re.compile(
    r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
    r"(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?"
    r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
)


def version(value):
    match = RELEASE.fullmatch(value)
    if not match:
        return None
    major, minor, patch, suffix = match.groups()
    prerelease = tuple((0, int(part)) if part.isdigit() else (1, part)
                       for part in suffix.split(".")) if suffix else ()
    return int(major), int(minor), int(patch), suffix is None, prerelease


def released(package, candidate):
    url = f"https://crates.io/api/v1/crates/{package}/{candidate}"
    request = urllib.request.Request(url, headers={"User-Agent": "yrmuq/yoin dependency update"})
    try:
        with urllib.request.urlopen(request, timeout=20) as response:
            published = json.load(response)["version"]
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return False
        raise
    return published["num"] == candidate and published["crate"] == package and not published["yanked"]


def cargo_compatibility(value):
    major, minor, patch, *_ = version(value)
    if major:
        return (major,)
    if minor:
        return (0, minor)
    return (0, 0, patch)


def released_fixes(item):
    package = item["package"]
    current = version(item["installed"])
    if not NAME.fullmatch(package) or not current:
        return []
    candidates = {fixed.strip() for fixed in item["fixed"].split(",")}
    fixes = sorted((fixed for fixed in candidates if version(fixed) and version(fixed) > current),
                   key=lambda fixed: (cargo_compatibility(fixed) != cargo_compatibility(item["installed"]), version(fixed)))
    return [candidate for candidate in fixes if released(package, candidate)]


def finding_key(item):
    return tuple(item[key] for key in ("target", "advisory", "package", "installed"))


def read_scan(path):
    results = json.loads(path.read_text())["Results"]
    locks = set()
    findings = []
    for result in results:
        target = result["Target"].removeprefix("./").removeprefix("source/").removeprefix("trivy-source/")
        if target in LOCKS and result["Type"] == "cargo" and result.get("Packages"):
            locks.add(target)
        for vulnerability in result.get("Vulnerabilities") or ():
            findings.append({
                "target": target,
                "advisory": vulnerability["VulnerabilityID"],
                "package": vulnerability["PkgName"],
                "installed": vulnerability["InstalledVersion"],
                "fixed": vulnerability.get("FixedVersion", ""),
                "severity": vulnerability["Severity"],
            })
    if locks != set(LOCKS):
        raise ValueError(f"Trivy did not cover: {', '.join(sorted(set(LOCKS) - locks))}")
    return findings


def report(sha, folder):
    database = json.loads((folder / "database.json").read_text())["VulnerabilityDB"]
    now = dt.datetime.now(dt.timezone.utc)
    if not dt.datetime.fromisoformat(database["UpdatedAt"]) <= now < dt.datetime.fromisoformat(database["NextUpdate"]):
        raise ValueError("Trivy vulnerability database is stale")
    findings = read_scan(folder / "trivy.json")
    waived = []
    if (folder / "gate.json").is_file():
        from waivers import active_on, applicable, read_waivers

        retained = {finding_key(item) for item in read_scan(folder / "gate.json")}
        entries = read_waivers(folder / "waivers.yaml")
        for item in findings:
            if finding_key(item) in retained:
                continue
            reasons = [entry for entry in entries if active_on(entry, now.date()) and applicable(entry, item)]
            if not reasons:
                raise ValueError(f"Trivy removed a finding without a matching waiver: {finding_key(item)}")
            waived.append(dict(item, waivers=reasons))
    return {"sha": sha, "scanned_at": now.isoformat(), "targets": sorted(LOCKS),
            "findings": findings, "waived": waived}


def main():
    sha, folder = sys.argv[1:]
    folder = Path(folder)
    summary = report(sha, folder)
    (folder / "report.json").write_text(json.dumps(summary, indent=2) + "\n")
    for item in summary["findings"]:
        print("{severity} {advisory} {target} {package} {installed}; fixed: {fixed}".format(**item))
    print(f'{len(summary["findings"])} findings in {sha}')


if __name__ == "__main__":
    main()
