#!/usr/bin/env python3
from datetime import date


def read_waivers(path):
    import yaml

    if path.is_symlink():
        raise ValueError(f"{path} must be a regular file")
    entries = yaml.safe_load(path.read_text())["vulnerabilities"]
    return [dict(entry, expired_at=str(entry["expired_at"])) for entry in entries]


def applicable(entry, finding):
    return finding["advisory"] == entry["id"] and finding["target"] in entry["paths"]


def active_on(entry, today):
    return date.fromisoformat(entry["expired_at"]) > today


def prune_waivers(entries, findings, today):
    return [entry for entry in entries if active_on(entry, today)
            and any(applicable(entry, finding) for finding in findings)]


def write_waivers(path, entries):
    import yaml

    path.write_text(yaml.safe_dump({"vulnerabilities": entries}, sort_keys=False, allow_unicode=True))
