import datetime as dt
import json
from pathlib import Path
import runpy
import sys
import tempfile
import unittest
from unittest.mock import patch

PACKAGING = Path(__file__).resolve().parents[1] / "packaging"
sys.path.insert(0, str(PACKAGING / "security"))
from report import LOCKS, report
from waivers import prune_waivers

blockers = runpy.run_path(str(PACKAGING / "security" / "release-gate.py"))["blockers"]


class PackagingTest(unittest.TestCase):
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

    def test_release_gate_checks_severity_fix_and_platform(self):
        high = {"target": "Cargo.lock", "advisory": "CVE-test", "package": "example",
                "severity": "HIGH", "installed": "1.0.0", "fixed": "1.0.1"}
        items = [high, dict(high, severity="MEDIUM"), dict(high, fixed=""), dict(high, package="other")]
        filtered = list(blockers({"findings": items}, lambda _: {("example", "1.0.0")}, lambda _: ["1.0.1"]))
        self.assertEqual(filtered, [(high, "1.0.1")])


if __name__ == "__main__":
    unittest.main()
