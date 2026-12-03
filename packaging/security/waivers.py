#!/usr/bin/env python3
from datetime import date, datetime, timedelta, timezone
from pathlib import Path
import sys

from report import LOCKS


def read_waivers(path):
    import yaml

    if path.is_symlink():
        raise ValueError(f"{path} must be a regular file")
    data = yaml.safe_load(path.read_text())
    if not isinstance(data, dict) or set(data) != {"vulnerabilities"}:
        raise ValueError(f"{path} must contain a vulnerabilities list")
    entries = data["vulnerabilities"]
    if not isinstance(entries, list):
        raise ValueError(f"{path} must contain a vulnerabilities list")
    today = datetime.now(timezone.utc).date()
    for entry in entries:
        if not isinstance(entry, dict) or set(entry) != {"id", "paths", "expired_at", "statement"}:
            raise ValueError("A waiver requires id, paths, expired_at and statement")
        advisory, paths, expiry, statement = (entry[key] for key in ("id", "paths", "expired_at", "statement"))
        if not isinstance(advisory, str) or not advisory or any(c.isspace() for c in advisory):
            raise ValueError("A waiver requires an exact advisory ID")
        if not isinstance(paths, list) or not paths or any(path not in LOCKS for path in paths):
            raise ValueError(f"{advisory} requires exact Cargo lockfile paths")
        if type(expiry) is str:
            expiry = date.fromisoformat(expiry)
            if expiry.isoformat() != entry["expired_at"]:
                raise ValueError(f"{advisory} requires an ISO expiry date")
        if type(expiry) is not date or expiry > today + timedelta(days=30):
            raise ValueError(f"{advisory} expiry must be within 30 days")
        if not isinstance(statement, str) or not statement.strip():
            raise ValueError(f"{advisory} requires a reason")
        entry["expired_at"] = expiry.isoformat()
    return entries


def applicable(entry, finding):
    return finding["advisory"] == entry["id"] and finding["target"] in entry["paths"]


def prune_waivers(entries, findings, today):
    return [entry for entry in entries if date.fromisoformat(entry["expired_at"]) > today
            and any(applicable(entry, finding) for finding in findings)]


def write_waivers(path, entries):
    import yaml

    dated_entries = [dict(entry, expired_at=date.fromisoformat(entry["expired_at"])) for entry in entries]
    path.write_text(yaml.safe_dump({"vulnerabilities": dated_entries}, sort_keys=False, allow_unicode=True))


if __name__ == "__main__":
    read_waivers(Path(sys.argv[1]))
