#!/usr/bin/env python3
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tomllib
from report import LOCKS, finding_key, released_fixes, version
from waivers import prune_waivers, read_waivers, write_waivers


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


def queue(number, head, item=None):
    args = ["-f", "fixes=" + json.dumps([item])] if item else []
    gh("workflow", "run", "dependency-build.yml", "--ref", "main", "-f", f"number={number}",
       "-f", f"head={head}", *args)


def cleanup_waivers(summary, prs):
    path = Path(".trivyignore.yaml")
    if not path.exists() and not path.is_symlink():
        return
    entries = read_waivers(path)
    today = dt.datetime.now(dt.timezone.utc).date()
    active = prune_waivers(entries, summary["findings"], today)
    if active == entries:
        return
    write_waivers(path, active)
    title = "Remove expired and obsolete Trivy waivers"
    git("add", str(path))
    tree = git("write-tree")
    branch = f"automation/trivy-waivers-{tree[:16]}"
    for pr in prs:
        if pr["baseRefName"] == "main" and pr["headRefName"] == branch and pr["trusted"]:
            queue(pr["number"], pr["headRefOid"])
            return
    if git("ls-remote", "origin", f"refs/heads/{branch}"):
        git("fetch", "origin", f"refs/heads/{branch}")
        if git("rev-parse", "FETCH_HEAD^{tree}") != tree:
            raise ValueError(f"{branch} does not contain the expected waiver cleanup")
        head = git("rev-parse", "FETCH_HEAD")
    else:
        git("commit", "-m", title)
        git("push", "origin", f"HEAD:refs/heads/{branch}")
        head = git("rev-parse", "HEAD")
    url = gh("pr", "create", "--base", "main", "--head", branch, "--title", title,
             "--body", f'Remove waivers expired or absent from the complete Trivy report for {summary["sha"]}.')
    queue(int(url.rsplit("/", 1)[1]), head)
    print(url)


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
        if pr["baseRefName"] != "main":
            continue
        git("fetch", "origin", f'refs/pull/{int(pr["number"])}/head')
        if git("rev-parse", "FETCH_HEAD") != head:
            continue
        blob = subprocess.run(["git", "show", f"{head}:{target}"], capture_output=True, text=True)
        if blob.returncode:
            continue
        try:
            has_fix = covered(blob.stdout, item, fixes)
        except (KeyError, TypeError, tomllib.TOMLDecodeError):
            continue
        if not has_fix:
            continue
        print(f'{advisory}: reused PR #{pr["number"]}')
        if pr["trusted"] and pr["headRefName"].startswith("automation/trivy-minor-"):
            queue(pr["number"], head, item)
        return
    label = hashlib.sha256(f"{target}:{package}:{installed}:{advisory}".encode()).hexdigest()[:16]
    branches = [f"automation/trivy-{kind}-{label}" for kind in ("minor", "major")]
    existing = [branch for branch in branches if git("ls-remote", "origin", f"refs/heads/{branch}")]
    if existing:
        if len(existing) != 1:
            raise ValueError(f"{advisory} has multiple pending fix branches")
        branch = existing[0]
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
        installed_major = version(installed)[0]
        changed = versions(Path(target).read_text(), package) & set(fixes)
        major = any(version(fixed)[0] != installed_major for fixed in changed)
        branch = branches[int(major)]
        git("add", target, str(manifest))
        git("commit", "-m", f"Fix {package} advisory {advisory}")
        git("push", "origin", f"HEAD:refs/heads/{branch}")
    head = git("rev-parse", "HEAD")
    review = branch.startswith("automation/trivy-major-")
    reason = "This major upgrade requires manual approval." if review else "The candidate must pass a fresh scan."
    url = gh("pr", "create", "--base", "main", "--head", branch, "--title", f"Fix {package} advisory {advisory}",
             "--body", f"Trivy reported {advisory} in {target} at {sha}. {reason}")
    if not review:
        queue(int(url.rsplit("/", 1)[1]), head, item)
    print(url)


def main():
    directory, report_path = sys.argv[1:]
    summary = json.loads(Path(report_path).read_text())
    sha = os.environ["SCANNED_SHA"]
    age = dt.datetime.now(dt.timezone.utc) - dt.datetime.fromisoformat(summary["scanned_at"])
    if summary["sha"] != sha or summary["targets"] != sorted(LOCKS) or not dt.timedelta() <= age < dt.timedelta(hours=2):
        raise ValueError("Missing or stale scan for the expected main commit")
    os.chdir(directory)
    if git("rev-parse", "HEAD") != sha:
        raise ValueError("main moved after the scan")
    pages = gh("api", "--paginate", f'repos/{os.environ["GITHUB_REPOSITORY"]}/pulls?state=open&per_page=100')
    prs = json.loads(subprocess.check_output(["jq", "-s", "add"], input=pages, text=True))
    prs = [
        {"number": pr["number"], "headRefOid": pr["head"]["sha"], "baseRefName": pr["base"]["ref"],
         "headRefName": pr["head"]["ref"], "trusted": not pr["draft"] and
         pr["user"]["login"] == "github-actions[bot]" and pr["head"]["repo"]["full_name"] == os.environ["GITHUB_REPOSITORY"]}
        for pr in prs if pr["head"]["repo"]
    ]
    failures = []
    try:
        cleanup_waivers(summary, prs)
    except (ValueError, subprocess.CalledProcessError) as error:
        failures.append(str(error))
    finally:
        git("reset", "--hard", sha)
    waived = {finding_key(item) for item in summary["waived"]}
    for item in summary["findings"]:
        if finding_key(item) in waived:
            continue
        try:
            fix(item, prs, sha)
        except (ValueError, subprocess.CalledProcessError) as error:
            failures.append(str(error))
        finally:
            git("reset", "--hard", "HEAD")
            git("switch", "--detach", sha)
    if failures:
        raise SystemExit("\n".join(failures))


if __name__ == "__main__":
    main()
