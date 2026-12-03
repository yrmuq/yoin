#!/usr/bin/env python3
import datetime as dt
import json
import os
import subprocess
import sys


def gh(path, *, allow_missing=False):
    result = subprocess.run(["gh", "api", path], capture_output=True, text=True)
    if allow_missing and result.returncode and "HTTP 404" in result.stderr:
        return {"workflow_runs": []}
    if result.returncode:
        raise SystemExit(result.stderr.strip())
    return json.loads(result.stdout)


repo = "repos/" + os.environ["GITHUB_REPOSITORY"]
sha = sys.argv[1]
now = dt.datetime.now(dt.timezone.utc)
for workflow, job_name in [("trivy.yml", "scan"), ("dev.yml", "release-scan / scan")]:
    query = f"branch=dev&event=workflow_dispatch&status=success&head_sha={sha}"
    runs = gh(f"{repo}/actions/workflows/{workflow}/runs?{query}", allow_missing=True)["workflow_runs"]
    for run in runs:
        if run["head_sha"] != sha or not run["display_title"].endswith(" / release-scan"):
            continue
        for job in gh(f'{repo}/actions/runs/{run["id"]}/jobs')["jobs"]:
            if job["name"] != job_name or job["conclusion"] != "success":
                continue
            completed = dt.datetime.fromisoformat(job["completed_at"])
            if dt.timedelta() <= now - completed < dt.timedelta(hours=2):
                print(f'Trivy passed for {sha}: {run["html_url"]}')
                sys.exit(0)
raise SystemExit(f"No fresh completed Trivy release scan for {sha}")
