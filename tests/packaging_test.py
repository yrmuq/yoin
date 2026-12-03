import datetime as dt
import hashlib
import io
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

index = runpy.run_path(str(PACKAGING / "release" / "appimage-index.py"))
blockers = runpy.run_path(str(PACKAGING / "security" / "release-gate.py"))["blockers"]
weekly = runpy.run_path(str(PACKAGING / "release" / "weekly-plan.py"))


class PackagingTest(unittest.TestCase):
    def test_selects_highest_published_version_for_the_appimage_architecture(self):
        image, control = index["IMAGE"], index["CONTROL"]
        releases = [
            {"tag_name": tag, "draft": draft, "prerelease": not tag.endswith(".0"),
             "assets": [{"name": name, "state": "uploaded"} for name in assets]}
            for tag, draft, assets in [
                ("v0.9.9", False, (image, control)),
                ("v0.10.0", False, (image,)),
                ("v0.1.0", False, (image, control)),
                ("v2.0.0", True, (image, control)),
                ("v1.0.0", False, ("yoin-arm64.AppImage", "yoin-arm64.AppImage.zsync")),
            ]
        ]
        self.assertEqual(max(index["published_appimages"](releases)), (0, 10, 0))
        raw = b"example"
        winning_image = releases[1]["assets"][0]
        winning_image.update(size=len(raw), digest="sha256:" + hashlib.sha256(raw).hexdigest())
        url = f"{index['RELEASES']}/v0.10.0/{image}"
        header = f"Filename: {image}\nLength: {len(raw)}\nURL: {url}\nSHA-1: {hashlib.sha1(raw).hexdigest()}"

        def fake_zsyncmake(args, cwd, check):
            self.assertEqual(args, ["zsyncmake", "-u", url, image])
            self.assertEqual((Path(cwd) / image).read_bytes(), raw)
            (Path(cwd) / control).write_bytes(header.encode() + b"\n\n\x00\xff")

        with tempfile.TemporaryDirectory() as temp:
            with patch.object(index["urllib"].request, "urlopen", return_value=io.BytesIO(raw)):
                with patch.object(index["subprocess"], "run", side_effect=fake_zsyncmake):
                    index["generate"](releases, Path(temp))
            self.assertIn(url.encode(), (Path(temp) / "appimage" / "prerelease" / control).read_bytes())

    def test_weekly_cutoff_uses_ref_arrival_time_even_when_run_starts_late(self):
        first, selected, late = (letter * 40 for letter in "abc")
        movement = [
            {"before": before, "after": after, "timestamp": at, "ref": weekly["DEPS"]}
            for before, after, at in [
                (selected, late, "2026-12-04T17:00:01Z"),
                (first, selected, "2026-12-04T17:00:00Z"),
                ("0" * 40, first, "2026-11-26T14:00:00Z"),
            ]
        ]
        cutoff = weekly["cutoff_at"](dt.datetime.fromisoformat("2026-12-06T09:30:00Z"))
        self.assertEqual(cutoff.isoformat(), "2026-12-04T17:00:00+00:00")
        self.assertEqual(weekly["cutoff_tips"](movement, late, cutoff), (selected, first))
        with self.assertRaisesRegex(ValueError, "out of sync"):
            weekly["cutoff_tips"](movement[1:], late, cutoff)
        self.assertEqual(weekly["cutoff_tips"](movement[-1:], first, cutoff), (first, first))

    def test_weekly_version_counts_published_and_reserved_versions(self):
        allocate = weekly["allocate_version"]
        self.assertEqual(allocate("0.16.0", ["v0.16.2", "v0.15.99"], ["v0.16.3"], ["0.16.10"]), "0.16.11")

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
