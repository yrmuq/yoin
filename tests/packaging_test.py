import datetime as dt
import json
from pathlib import Path
import runpy
import sys
import tempfile
import unittest

PACKAGING = Path(__file__).resolve().parents[1] / "packaging"
sys.path.insert(0, str(PACKAGING / "security"))
from report import LOCKS, report

index = runpy.run_path(str(PACKAGING / "release" / "appimage-index.py"))
blockers = runpy.run_path(str(PACKAGING / "security" / "release-gate.py"))["blockers"]


class PackagingTest(unittest.TestCase):
    def test_selects_highest_published_version_for_the_appimage_architecture(self):
        image, control = index["IMAGE"], index["CONTROL"]
        releases = [
            {"tag_name": tag, "draft": draft,
             "assets": [{"name": name, "state": "uploaded"} for name in assets]}
            for tag, draft, assets in [
                ("v0.9.9", False, (image, control)),
                ("v0.10.0", False, (image, control)),
                ("v0.1.0", False, (image, control)),
                ("v2.0.0", True, (image, control)),
                ("v1.0.0", False, ("yoin-arm64.AppImage", "yoin-arm64.AppImage.zsync")),
            ]
        ]
        self.assertEqual(max(index["published_pairs"](releases)), (0, 10, 0))
        control_bytes = f"zsync: 0.6.2\nFilename: {image}\nLength: 4\nSHA-1: {'a' * 40}\nURL: {image}\n\n".encode() + b"\x00\xff"
        routed = index["redirect_control"](control_bytes, {"size": 4}, "v0.10.0")
        self.assertIn(f"URL: {index['RELEASES']}/v0.10.0/{image}".encode(), routed)
        self.assertTrue(routed.endswith(b"\n\n\x00\xff"))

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

    def test_release_gate_checks_severity_fix_and_platform(self):
        high = {"target": "Cargo.lock", "advisory": "CVE-test", "package": "example",
                "severity": "HIGH", "installed": "1.0.0", "fixed": "1.0.1"}
        items = [high, dict(high, severity="MEDIUM"), dict(high, fixed=""), dict(high, package="other")]
        filtered = list(blockers({"findings": items}, lambda _: {("example", "1.0.0")}, lambda _: ["1.0.1"]))
        self.assertEqual(filtered, [(high, "1.0.1")])


if __name__ == "__main__":
    unittest.main()
