#!/usr/bin/env python3
"""Reserve the exact main tip at the Friday cutoff once."""
import datetime as dt
import json
import os
import re
import subprocess
import time

from importlib import import_module

has_program_changes = import_module("program-changes").has_program_changes
MAIN = "refs/heads/main"
PREFIX = "weekly-stable/"
PUBLISHED = "weekly-stable-published/"
VERSION = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")
SHA = re.compile(r"[0-9a-f]{40}")


def cutoff_at(timestamp):
    timestamp = timestamp.astimezone(dt.timezone.utc)
    friday = timestamp - dt.timedelta(days=(timestamp.weekday() - 4) % 7)
    cutoff = friday.replace(hour=17, minute=0, second=0, microsecond=0)
    return cutoff if cutoff <= timestamp else cutoff - dt.timedelta(days=7)


def cutoff_tip(activity, live, cutoff):
    tip = live
    previous = None
    for change in activity:
        when = dt.datetime.fromisoformat(change["timestamp"])
        if change["ref"] != MAIN or change["after"] != tip or (previous and when > previous):
            raise ValueError("Main branch activity is not a continuous history")
        previous = when
        if when <= cutoff:
            return tip
        tip = change["before"]
        if not SHA.fullmatch(tip) or tip == "0" * 40:
            raise ValueError("Main did not exist at the weekly cutoff")
    raise ValueError("GitHub activity does not cover the weekly cutoff")


def allocate_version(current, recorded):
    base = VERSION.fullmatch(current)
    if base is None:
        raise ValueError("VERSION is not a numeric X.Y.Z")
    x, y, z = (int(value) for value in base.groups())
    for name in recorded:
        match = VERSION.fullmatch(name.removeprefix("v"))
        if match:
            a, b, patch = (int(value) for value in match.groups())
            if (a, b) == (x, y):
                z = max(z, patch)
    return f"{x}.{y}.{z + 1}"


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def gh(path, *, paginate=False):
    mode = ["--paginate"] if paginate else []
    payload = subprocess.check_output(["gh", "api", *mode, path], text=True)
    if paginate:
        payload = subprocess.check_output(["jq", "-s", "."], input=payload, text=True)
    data = json.loads(payload)
    return [item for page in data for item in page] if paginate else data


def reservation(tag):
    data = json.loads(git("for-each-ref", "--format=%(contents)", f"refs/tags/{tag}"))
    sha = git("rev-parse", f"refs/tags/{tag}^{{commit}}")
    if (data["source"] != sha or not VERSION.fullmatch(data["version"])
            or not VERSION.fullmatch(data["previous"].removeprefix("v"))):
        raise ValueError(f"Invalid allocation record {tag}")
    return data


def source_at_cutoff(repo, cutoff):
    for attempt in range(3):
        git("fetch", "--tags", "origin", f"{MAIN}:refs/remotes/origin/main")
        live = git("rev-parse", "origin/main")
        activity = gh(f"{repo}/activity?ref=refs%2Fheads%2Fmain&direction=desc&per_page=100", paginate=True)
        if activity and activity[0]["after"] == live:
            return cutoff_tip(activity, live, cutoff)
        if attempt < 2:
            time.sleep(3)
    raise ValueError("Main and its GitHub activity are out of sync")


def main():
    repo = "repos/" + os.environ["GITHUB_REPOSITORY"]
    run = gh(f'{repo}/actions/runs/{os.environ["GITHUB_RUN_ID"]}')
    cutoff = cutoff_at(dt.datetime.fromisoformat(run["created_at"]))
    tag = PREFIX + cutoff.date().isoformat()
    receipt = PUBLISHED + cutoff.date().isoformat()
    preview = os.environ.get("PREVIEW") == "true"
    source = git("rev-parse", "HEAD") if preview else source_at_cutoff(repo, cutoff)
    tags = git("tag", "--list").splitlines()
    releases = gh(f"{repo}/releases?per_page=100", paginate=True)
    if not preview and tag in tags:
        plan = reservation(tag)
        if plan["source"] != source:
            raise ValueError("The cutoff source no longer matches its allocation record")
    else:
        previous = subprocess.check_output(["sh", "packaging/release/latest-stable.sh"], text=True).strip()
        if previous == "none":
            print("A feature release must establish the first stable version.")
            return
        previous_source = git("rev-parse", f"{previous}^{{commit}}^")
        if subprocess.run(["git", "merge-base", "--is-ancestor", previous_source, source]).returncode != 0:
            print(f"{cutoff.isoformat()}: {previous} is newer than the cutoff source")
            return
        if not has_program_changes(previous, source):
            print(f"{cutoff.isoformat()}: no program changes since {previous}")
            return
        recorded = [
            *tags,
            *(item["tag_name"] for item in releases),
            *(reservation(name)["version"] for name in tags if name.startswith(PREFIX)),
        ]
        version = allocate_version(git("show", f"{source}:VERSION"), recorded)
        plan = {"source": source, "previous": previous, "version": version}
        if not preview:
            git("tag", "-a", tag, source, "-m", json.dumps(plan, sort_keys=True))
            git("push", "origin", f"refs/tags/{tag}:refs/tags/{tag}")
    release_tag = f'v{plan["version"]}'
    if not preview and receipt in tags:
        commit = git("rev-parse", f"{receipt}^{{commit}}")
        if git("rev-parse", f"{commit}^") != plan["source"] or git("show", f"{commit}:VERSION") != plan["version"]:
            raise ValueError(f"{receipt} does not match the recorded stable release")
        print(f"{release_tag} was already published")
        return
    published = next((item for item in releases if item["tag_name"] == release_tag and not item["draft"]), None)
    if published is not None:
        if published["prerelease"] or git("rev-parse", f"{release_tag}^{{commit}}^") != plan["source"]:
            raise ValueError(f"{release_tag} does not match the recorded stable release")
        if not preview:
            subprocess.run(["gh", "workflow", "run", "sync-dev.yml", "--ref", "main"], check=True)
            git("tag", receipt, f"{release_tag}^{{commit}}")
            git("push", "origin", f"refs/tags/{receipt}:refs/tags/{receipt}")
        print(f"{release_tag} is already published")
        return
    label = "preview" if preview else cutoff.isoformat()
    print(f'{label}: {plan["source"]} selected for {release_tag}')
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        for key, value in plan.items():
            print(f"{key}={value}", file=output)
        if not preview:
            print(f"receipt={receipt}", file=output)


if __name__ == "__main__":
    main()
