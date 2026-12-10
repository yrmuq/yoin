import datetime as dt
import importlib
import unittest

weekly = importlib.import_module("weekly-plan")
changes = importlib.import_module("program-changes")


class ReleasePlanningTest(unittest.TestCase):
    def test_selects_main_before_a_late_job(self):
        created = dt.datetime.fromisoformat("2026-12-11T19:00:00+00:00")
        new, cutoff_tip, old = "a" * 40, "b" * 40, "c" * 40
        activity = [
            {"ref": weekly.MAIN, "after": new, "before": cutoff_tip, "timestamp": "2026-12-11T17:01:00Z"},
            {"ref": weekly.MAIN, "after": cutoff_tip, "before": old, "timestamp": "2026-12-11T17:00:00Z"},
        ]
        self.assertEqual(weekly.cutoff_tip(activity, new, weekly.cutoff_at(created)), cutoff_tip)

    def test_allocated_patch_is_never_reused(self):
        self.assertEqual(weekly.allocate_version("0.18.1", ["v0.18.4", "0.18.6", "0.19.7"]), "0.18.7")

    def test_only_the_application_version_is_ignored(self):
        old = '[[package]]\nname = "yoin"\nversion = "0.18.0"\n\n[[package]]\nname = "zbus"\nversion = "6.5.0"\n'
        normalize = changes.without_yoin_version
        self.assertEqual(normalize(old, True), normalize(old.replace("0.18.0", "0.18.1"), True))
        self.assertNotEqual(normalize(old, True), normalize(old.replace("6.5.0", "6.6.0"), True))
