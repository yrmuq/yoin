#!/usr/bin/env python3
"""Select and reserve the weekly release from the server's deps ref history."""
import datetime as dt
import json
import os
import re
import subprocess
import tomllib

DEPS = "refs/heads/deps"
PREFIX = "weekly-prerelease/"
PUBLISHED = "weekly-prerelease-published/"
VERSION = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")
SHA = re.compile(r"[0-9a-f]{40}")


def cutoff_at(timestamp):
    timestamp = timestamp.astimezone(dt.timezone.utc)
    friday = timestamp - dt.timedelta(days=(timestamp.weekday() - 4) % 7)
    cutoff = friday.replace(hour=17, minute=0, second=0, microsecond=0)
    return cutoff if cutoff <= timestamp else cutoff - dt.timedelta(days=7)


def cutoff_tips(activity, live, cutoff):
    previous_cutoff = cutoff - dt.timedelta(days=7)
    if not activity or activity[0]["after"] != live:
        raise ValueError("deps ref and its GitHub activity are out of sync")
    tip = live
    selected = None
    last_timestamp = None
    for change in activity:
        when = dt.datetime.fromisoformat(change["timestamp"])
        if last_timestamp and when > last_timestamp:
            raise ValueError("deps activity was not ordered from newest to oldest")
        last_timestamp = when
        if change["ref"] != DEPS or change["after"] != tip:
            raise ValueError("GitHub activity does not form an unbroken deps history")
        if when <= cutoff and selected is None:
            selected = tip
        if when <= previous_cutoff:
            return selected, tip
        tip = change["before"]
        if not SHA.fullmatch(tip) or tip == "0" * 40:
            raise ValueError("deps did not exist at both weekly cutoffs")
    raise ValueError("GitHub activity does not cover the previous cutoff")


def allocate_version(current, tags, release_tags, reserved):
    base = VERSION.fullmatch(current)
    if not base:
        raise ValueError("Cargo version is not a numeric X.Y.Z")
    x, y, z = (int(value) for value in base.groups())
    for name in (*tags, *release_tags, *reserved):
        match = VERSION.fullmatch(name.removeprefix("v"))
        if match:
            a, b, patch = (int(value) for value in match.groups())
            if (a, b) == (x, y):
                z = max(z, patch)
    return f"{x}.{y}.{z + 1}"


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def gh(path, *, paginate=False):
    args = ["gh", "api"]
    if paginate:
        args.extend(("--paginate", "--slurp"))
    data = json.loads(subprocess.check_output([*args, path], text=True))
    return [item for page in data for item in page] if paginate else data


def write_outputs(**values):
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        for key, value in values.items():
            print(f"{key}={value}", file=output)


def reservation(tag):
    data = json.loads(git("for-each-ref", "--format=%(contents)", f"refs/tags/{tag}"))
    sha = git("rev-parse", f"refs/tags/{tag}^{{commit}}")
    if data["source"] != sha or not SHA.fullmatch(data["previous"]) or not VERSION.fullmatch(data["version"]):
        raise ValueError(f"Invalid allocation record {tag}")
    return data


def published(releases, plan):
    release_tag = f'v{plan["version"]}'
    release = next((item for item in releases if item["tag_name"] == release_tag and not item["draft"]), None)
    if release is None:
        return False
    parent = git("rev-parse", f"refs/tags/{release_tag}^{{commit}}^")
    if not release["prerelease"] or parent != plan["source"]:
        raise ValueError(f"{release_tag} does not match the recorded prerelease")
    return True


def main():
    repo = "repos/" + os.environ["GITHUB_REPOSITORY"]
    run = gh(f'{repo}/actions/runs/{os.environ["GITHUB_RUN_ID"]}')
    cutoff = cutoff_at(dt.datetime.fromisoformat(run["created_at"]))
    date = cutoff.date().isoformat()
    tag = PREFIX + date
    receipt = PUBLISHED + date
    git("fetch", "--tags", "origin", f"{DEPS}:refs/remotes/origin/deps")
    tags = git("tag", "--list").splitlines()
    releases = gh(f"{repo}/releases?per_page=100", paginate=True)
    if tag in tags:
        plan = reservation(tag)
    else:
        activity = gh(f"{repo}/activity?ref=refs%2Fheads%2Fdeps&direction=desc&per_page=100", paginate=True)
        source, previous = cutoff_tips(activity, git("rev-parse", "origin/deps"), cutoff)
        if source == previous:
            print(f"{cutoff.isoformat()}: deps had no changes since the previous cutoff")
            return
        version = allocate_version(
            tomllib.loads(git("show", f"{source}:Cargo.toml"))["package"]["version"], tags,
            [item["tag_name"] for item in releases],
            [reservation(record)["version"] for record in tags if record.startswith(PREFIX)],
        )
        plan = {"source": source, "previous": previous, "version": version}
        git("tag", "-a", tag, source, "-m", json.dumps(plan, sort_keys=True))
        git("push", "origin", f"refs/tags/{tag}:refs/tags/{tag}")

    if receipt in tags:
        commit = git("rev-parse", f"refs/tags/{receipt}^{{commit}}")
        version = tomllib.loads(git("show", f"{commit}:Cargo.toml"))["package"]["version"]
        if version != plan["version"] or git("rev-parse", f"{commit}^") != plan["source"]:
            raise ValueError(f"{receipt} does not match the recorded prerelease")
        done = True
    else:
        done = published(releases, plan)
        if done:
            git("tag", receipt, f'v{plan["version"]}^{{commit}}')
            git("push", "origin", f"refs/tags/{receipt}:refs/tags/{receipt}")
    write_outputs(**plan, cutoff=cutoff.isoformat(), published=str(done).lower())
    print(f'{cutoff.isoformat()}: {plan["source"]} reserved as v{plan["version"]}')


if __name__ == "__main__":
    main()
