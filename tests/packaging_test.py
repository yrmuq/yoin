import datetime as dt
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

PACKAGING = Path(__file__).resolve().parents[1] / "packaging"
sys.path.insert(0, str(PACKAGING / "security"))
from report import LOCKS, cargo_compatibility, report
from waivers import prune_waivers

blockers = runpy.run_path(str(PACKAGING / "security" / "release-gate.py"))["blockers"]


class PackagingTest(unittest.TestCase):
    def test_flatpak_stable_uses_the_prepared_tree(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)

            def git(*args):
                return subprocess.check_output(["git", *args], cwd=root, text=True).strip()

            git("init", "--quiet")
            for name in ("VERSION", "Cargo.toml", "Cargo.lock"):
                (root / name).write_text("0.18.0\n")
            git("add", "VERSION", "Cargo.toml", "Cargo.lock")
            git("-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                "commit", "--quiet", "-m", "Set the previous version")
            for name in ("VERSION", "Cargo.toml", "Cargo.lock"):
                (root / name).write_text("0.18.1\n")
            git("add", "VERSION", "Cargo.toml", "Cargo.lock")
            tree = git("write-tree")

            commands = root / "commands"
            commands.mkdir()
            builder = commands / "flatpak-builder"
            builder.write_text("#!/bin/sh\nset -eu\n"
                               'for f in VERSION Cargo.toml Cargo.lock; do\n'
                               '    test "$(cat "$f")" = "$EXPECTED_VERSION"\n'
                               'done\n'
                               'case " $* " in *" --default-branch=$EXPECTED_BRANCH "*) ;; *) exit 1 ;; esac\n')
            flatpak = commands / "flatpak"
            flatpak.write_text("#!/bin/sh\nset -eu\n"
                               'test "$6" = "$EXPECTED_BRANCH"\n'
                               'printf "%s\\n" "$EXPECTED_VERSION" > "$4"\n')
            for command in commands.iterdir():
                command.chmod(0o755)
            script = PACKAGING / "flatpak" / "build.sh"
            env = dict(os.environ, PATH=f"{commands}{os.pathsep}{os.environ['PATH']}")
            self.assertNotEqual(
                subprocess.run(["sh", script, "stable", "HEAD"], cwd=root, env=env,
                               capture_output=True).returncode,
                0,
            )
            for branch, version, source in [("test", "0.18.0", []), ("stable", "0.18.1", [tree])]:
                subprocess.run(["sh", script, branch, *source], cwd=root, check=True,
                               env=dict(env, EXPECTED_VERSION=version, EXPECTED_BRANCH=branch))
                self.assertEqual((root / "dist/Yoin-x86_64.flatpak").read_text().strip(), version)

    def test_rejects_an_incomplete_or_stale_dependency_scan(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            now = dt.datetime.now(dt.timezone.utc)
            database = {"UpdatedAt": (now - dt.timedelta(minutes=1)).isoformat(),
                        "NextUpdate": (now + dt.timedelta(hours=1)).isoformat()}
            results = [{"Target": lock, "Type": "cargo", "Packages": [{"Name": "example"}]} for lock in LOCKS]
            (path / "database.json").write_text(json.dumps({"VulnerabilityDB": database}))
            (path / "trivy.json").write_text(json.dumps({"Results": results}))
            self.assertEqual(report("a" * 40, path)["targets"], sorted(LOCKS))
            (path / "trivy.json").write_text(json.dumps({"Results": results[:1]}))
            with self.assertRaisesRegex(ValueError, "did not cover"):
                report("a" * 40, path)
            database["NextUpdate"] = now.isoformat()
            (path / "database.json").write_text(json.dumps({"VulnerabilityDB": database}))
            with self.assertRaisesRegex(ValueError, "stale"):
                report("a" * 40, path)

    def test_waivers_preserve_raw_findings_and_require_a_matching_trivy_filter(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            now = dt.datetime.now(dt.timezone.utc)
            deadline = (now.date() + dt.timedelta(days=1)).isoformat()
            expired = now.date().isoformat()
            waiver = {"id": "CVE-fixture", "paths": [LOCKS[0]], "expired_at": deadline, "statement": "Fixture"}
            vulnerability = {"VulnerabilityID": waiver["id"], "PkgName": "example", "InstalledVersion": "1.0.0",
                             "Severity": "HIGH", "FixedVersion": "1.0.1"}
            results = [{"Target": lock, "Type": "cargo", "Packages": [{"Name": "example"}]} for lock in LOCKS]
            database = {"UpdatedAt": (now - dt.timedelta(minutes=1)).isoformat(),
                        "NextUpdate": (now + dt.timedelta(hours=1)).isoformat()}
            (path / "database.json").write_text(json.dumps({"VulnerabilityDB": database}))
            (path / "gate.json").write_text(json.dumps({"Results": [results[0], dict(results[1], Vulnerabilities=[vulnerability])]}))
            (path / "trivy.json").write_text(json.dumps({"Results": [dict(row, Vulnerabilities=[vulnerability]) for row in results]}))
            with patch("waivers.read_waivers", return_value=[waiver]):
                summary = report("a" * 40, path)
            self.assertEqual(len(summary["findings"]), 2)
            self.assertEqual(summary["waived"], [dict(summary["findings"][0], waivers=[waiver])])
            remaining = prune_waivers([waiver, dict(waiver, expired_at=expired), dict(waiver, id="Absent")],
                                      summary["findings"], now.date())
            self.assertEqual(remaining, [waiver])
            with patch("waivers.read_waivers", return_value=[dict(waiver, paths=[LOCKS[1]])]):
                with self.assertRaisesRegex(ValueError, "without a matching waiver"):
                    report("a" * 40, path)

    def test_cargo_zero_major_updates_require_compatibility_review(self):
        self.assertEqual(cargo_compatibility("0.50.0"), cargo_compatibility("0.50.1"))
        self.assertNotEqual(cargo_compatibility("0.50.0"), cargo_compatibility("0.51.0"))
        self.assertNotEqual(cargo_compatibility("0.0.1"), cargo_compatibility("0.0.2"))

    def test_release_gate_checks_severity_fix_and_platform(self):
        high = {"target": "Cargo.lock", "advisory": "CVE-test", "package": "example",
                "severity": "HIGH", "installed": "1.0.0", "fixed": "1.0.1"}
        items = [high, dict(high, severity="MEDIUM"), dict(high, fixed=""), dict(high, package="other")]
        filtered = list(blockers({"findings": items}, lambda _: {("example", "1.0.0")}, lambda _: ["1.0.1"]))
        self.assertEqual(filtered, [(high, "1.0.1")])


if __name__ == "__main__":
    unittest.main()
