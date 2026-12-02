#!/usr/bin/env python3
import datetime as dt
import json
import os
import subprocess
import sys


def gh(path):
    return json.loads(subprocess.check_output(["gh", "api", path], text=True))


repo = "repos/" + os.environ["GITHUB_REPOSITORY"]
sha = sys.argv[1]
runs = gh(f"{repo}/actions/workflows/dev.yml/runs?branch=dev&event=workflow_dispatch&status=success&head_sha={sha}")["workflow_runs"]
now = dt.datetime.now(dt.timezone.utc)
for run in runs:
    if run["head_sha"] != sha:
        continue
    for job in gh(f'{repo}/actions/runs/{run["id"]}/jobs')["jobs"]:
        if job["name"] != "release-scan" or job["conclusion"] != "success":
            continue
        completed = dt.datetime.fromisoformat(job["completed_at"])
        if dt.timedelta() <= now - completed < dt.timedelta(hours=2):
            print(f'Trivy passed for {sha}: {run["html_url"]}')
            sys.exit(0)
raise SystemExit(f"No fresh completed Trivy release scan for {sha}")
