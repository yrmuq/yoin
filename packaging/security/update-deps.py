#!/usr/bin/env python3
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tomllib
from report import LOCKS, released_fixes


def versions(text, package):
    return {entry["version"] for entry in tomllib.loads(text)["package"]
            if entry["name"] == package and entry.get("source", "").startswith("registry+")}


def covered(text, item, fixes):
    candidates = versions(text, item["package"])
    return not candidates or item["installed"] not in candidates and bool(candidates & set(fixes))


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def gh(*args):
    return subprocess.check_output(["gh", *args], text=True).strip()


def queue(number, head, item):
    gh("workflow", "run", "dependency-build.yml", "--ref", "main", "-f", f"number={number}",
       "-f", f"head={head}", "-f", "fixes=" + json.dumps([item]))


def fix(item, prs, sha):
    package, installed, target, advisory = (item[key] for key in ("package", "installed", "target", "advisory"))
    if target not in LOCKS:
        return
    if installed not in versions(Path(target).read_text(), package):
        return
    fixes = released_fixes(item)
    if not fixes:
        return
    for pr in prs:
        head = pr["headRefOid"]
        if pr["baseRefName"] not in {"deps", "main"}:
            continue
        git("fetch", "origin", f'refs/pull/{int(pr["number"])}/head')
        if git("rev-parse", "FETCH_HEAD") != head:
            continue
        if not covered(git("show", f"{head}:{target}"), item, fixes):
            continue
        print(f'{advisory}: reused PR #{pr["number"]}')
        if pr["baseRefName"] == "deps":
            queue(pr["number"], head, item)
        return
    label = hashlib.sha256(f"{target}:{package}:{installed}:{advisory}".encode()).hexdigest()[:16]
    branch = f"automation/trivy-{label}"
    if git("ls-remote", "origin", f"refs/heads/{branch}"):
        git("fetch", "origin", f"refs/heads/{branch}")
        git("switch", "--detach", "FETCH_HEAD")
        if not covered(Path(target).read_text(), item, fixes):
            raise ValueError(f"{branch} has no verified fix for {advisory}")
    else:
        manifest = Path(target).with_name("Cargo.toml")
        original = tomllib.loads(manifest.read_text())
        sections = [flag for section, flag in [("dependencies", []), ("build-dependencies", ["--build"]),
                                               ("dev-dependencies", ["--dev"])]
                    if package in original.get(section, {})]
        for candidate in fixes:
            print(f"{advisory}: trying {package} {installed} → {candidate}", flush=True)
            result = subprocess.run(["cargo", "update", "--manifest-path", str(manifest),
                                     "--package", f"{package}@{installed}", "--precise", candidate])
            if result.returncode == 0 and covered(Path(target).read_text(), item, fixes):
                break
            git("restore", "--", target)
            if len(sections) != 1:
                continue
            result = subprocess.run(["cargo", "add", "--manifest-path", str(manifest),
                                     *sections[0], f"{package}@={candidate}"])
            if result.returncode == 0 and covered(Path(target).read_text(), item, fixes):
                break
            git("restore", "--", target, str(manifest))
        else:
            raise ValueError(f"Cargo could not resolve {advisory} to a released fix")
        git("add", target, str(manifest))
        git("commit", "-m", f"Fix {package} advisory {advisory}")
        git("push", "origin", f"HEAD:refs/heads/{branch}")
    head = git("rev-parse", "HEAD")
    url = gh("pr", "create", "--base", "deps", "--head", branch, "--title", f"Fix {package} advisory {advisory}",
             "--body", f"Trivy reported {advisory} in {target} at {sha}. The merged candidate must pass a fresh scan.")
    queue(int(url.rsplit("/", 1)[1]), head, item)
    print(url)


def main():
    directory, report_path = sys.argv[1:]
    summary = json.loads(Path(report_path).read_text())
    sha = os.environ["SCANNED_SHA"]
    age = dt.datetime.now(dt.timezone.utc) - dt.datetime.fromisoformat(summary["scanned_at"])
    if summary["sha"] != sha or summary["targets"] != sorted(LOCKS) or not dt.timedelta() <= age < dt.timedelta(hours=2):
        raise ValueError("Missing or stale scan for the expected deps commit")
    os.chdir(directory)
    if git("rev-parse", "HEAD") != sha:
        raise ValueError("deps moved after the scan")
    prs = [pr for page in json.loads(gh("api", "--paginate", "--slurp",
                                      f'repos/{os.environ["GITHUB_REPOSITORY"]}/pulls?state=open&per_page=100'))
           for pr in page]
    prs = [{"number": pr["number"], "headRefOid": pr["head"]["sha"], "baseRefName": pr["base"]["ref"]}
           for pr in prs if pr["head"]["repo"] and pr["head"]["repo"]["full_name"] == os.environ["GITHUB_REPOSITORY"]
           and pr["user"]["login"] in {"dependabot[bot]", "github-actions[bot]"} and not pr["draft"]]
    failures = []
    for item in summary["findings"]:
        try:
            fix(item, prs, sha)
        except (ValueError, subprocess.CalledProcessError) as error:
            failures.append(str(error))
        finally:
            git("switch", "--detach", sha)
    if failures:
        raise SystemExit("\n".join(failures))


if __name__ == "__main__":
    main()
