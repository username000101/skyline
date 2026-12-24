import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

from tools import skyline_port, version_port


def no_changes():
    return dict(classes=dict(added=[], removed=[], changed={}, moved={}), blocks={})


class ImpactTests(unittest.TestCase):
    def test_move_only_and_added_inner_class_need_review_even_without_rust_mapping(self):
        diff = dict(classes=dict(added=["x/MeleeAttackGoal$State"], removed=[], changed={},
                                 moved={"a/AABB": "b/AABB"}), blocks={})
        result = skyline_port.impact(diff, {"classes": {}})
        self.assertEqual(set(result), {"navigation", "contacts"})
        self.assertEqual(result["contacts"]["direct"], ["a/AABB", "b/AABB"])

    def test_removed_indirect_dependency_keeps_its_parity_harness(self):
        path = "crates/horizon-client/src/mobs/nav/routes.rs"
        diff = dict(classes=dict(added=[], removed=["x/Other$Node"], changed={}, moved={}), blocks={})
        result = skyline_port.impact(diff, {"classes": {"x/Other": dict(rust={path: []}, harnesses=["ai"])}})
        self.assertEqual(result["navigation"]["files"], [path])
        self.assertEqual(result["navigation"]["harnesses"], ["ai"])

    def test_state_renumbering_alone_affects_shape_consumers(self):
        diff = dict(classes=dict(added=[], removed=[], changed={}, moved={}), blocks={"state_count": [1, 1]})
        self.assertEqual(skyline_port.impact(diff, {"classes": {}}), {})
        diff["blocks"]["state_ids_shifted"] = 1
        self.assertEqual(set(skyline_port.impact(diff, {"classes": {}})),
                         {"terrain", "bodies", "navigation", "worldgen"})

    def test_protocol_and_save_schema_drift_without_a_class_mapping(self):
        diff = dict(no_changes(), facts={"protocol_version": [777, 779], "world_version": [5023, 5141]})
        areas = skyline_port.impact(diff, {"classes": {}})
        self.assertEqual(set(areas), {"network", "storage"})
        checks = skyline_port.plan(areas)["checks"]
        self.assertIn("retrogen_chunk", checks["parity"])
        self.assertIn("paletted_container", checks["parity"])
        self.assertNotIn("navigation", checks)

    def test_no_matches_keeps_ordered_replay_and_separates_timing(self):
        diff = dict(no_changes(), registries=version_port.diff_registries({}, {}),
                    commands={"added": [], "removed": [], "changed": {}})
        areas = skyline_port.impact(diff, {"classes": {}})
        self.assertEqual(areas, {})
        checks = skyline_port.plan(areas)["checks"]
        self.assertIn("--audit", checks["replay"])
        self.assertNotIn("--audit", checks["timing"])
        self.assertNotIn("parity", checks)

    def test_data_only_changes_follow_registry_consumers_and_chunk_generation(self):
        diff = dict(no_changes(), registries={"changed": {"minecraft:fluid": {"ids_shifted": 2}}},
                    data={"kinds": {"worldgen/biome": {"changed": ["forest.json"]}}})
        areas = skyline_port.impact(diff, {"classes": {}})
        self.assertEqual(set(areas), {"terrain", "bodies", "navigation", "network", "worldgen"})

    def test_view_changes_flag_the_lod_and_profiling_paths(self):
        lod = "crates/horizon-client-render/src/lod.rs"
        trace = "crates/horizon-perf-format/examples/view_trace.rs"
        areas = skyline_port.impact(no_changes(), {"classes": {}}, [lod, trace])
        self.assertEqual(areas["worldgen"]["touched"], [lod])
        self.assertEqual(areas["instrumentation"]["touched"], [trace])

    def test_rust_only_changes_select_checks_outside_the_client_crate(self):
        paths = ["crates/horizon-world/src/worldgen/generator.rs",
                 "crates/horizon-client/src/mobs/nav/routes.rs",
                 "crates/horizon-client/src/mobs/seen_grid/pairs.rs"]
        areas = skyline_port.impact(no_changes(), {"classes": {}}, paths)
        self.assertEqual(areas["worldgen"]["touched"], paths[:1])
        self.assertTrue({"contacts", "navigation", "chunks"} <= skyline_port.plan(areas)["checks"].keys())


class CandidateTests(unittest.TestCase):
    def git(self, *args):
        return subprocess.check_output(["git", "-c", "user.name=Test", "-c", "user.email=test@example.org",
                                        "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false", *args],
                                       cwd=self.root, text=True).strip()

    def commit(self, version):
        (self.root / "research-lock.json").write_text(json.dumps({"minecraft": {"version": version}}))
        self.git("add", ".")
        self.git("commit", "-qm", version)
        return self.git("rev-parse", "HEAD")

    def setUp(self):
        git_env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        patch = mock.patch.dict(os.environ, git_env, clear=True)
        patch.start()
        self.addCleanup(patch.stop)
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "candidate"
        self.root.mkdir()
        self.out = Path(tmp.name) / "reports"
        self.git("init", "-q")
        self.scheduler = self.root / "crates/horizon-client/src/game/mobs/creatures/scheduler.rs"
        self.scheduler.parent.mkdir(parents=True)
        self.scheduler.touch()
        self.base = self.commit("26.4.1")
        self.scheduler.rename(self.scheduler.with_name("new_scheduler.rs"))
        tools = self.root / "tools"
        tools.mkdir()
        (tools / "skyline_soak.py").write_text(
            "import os, sys\nfrom pathlib import Path\n"
            "assert Path(os.environ['HORIZON_HOME']).is_dir()\n"
            "Path(sys.argv[1]).mkdir()\nraise SystemExit(0 if '--audit' in sys.argv else 3)\n")
        self.head = self.commit("27.1")

    def plan(self):
        source = skyline_port.candidate_changes(self.root, self.base, "26.4.1", "27.1")
        areas = skyline_port.impact(no_changes(), {"classes": {}}, source["changed"])
        return skyline_port.plan(areas, source)

    def test_renamed_optimization_cannot_silently_disappear(self):
        review = self.plan()
        self.assertEqual(review["removed"], [self.scheduler.relative_to(self.root).as_posix()])
        self.assertEqual(review["source"]["revision"], self.head)
        with self.assertRaisesRegex(ValueError, "does not pin"):
            skyline_port.candidate_changes(self.root, self.base, "26.4.1", "27.2")

    def test_failed_checks_and_successes_are_scoped_to_the_tested_revision(self):
        review = self.plan()
        args = (self.out, "26.4.1", "27.1")
        self.assertEqual(skyline_port.run_checks(review, ["replay", "timing"], self.root, *args), 3)
        results = skyline_port.results(review, *args)
        self.assertEqual(results["replay"]["status"], "pass")
        self.assertEqual(results["timing"]["status"], "fail")
        self.scheduler.touch()
        self.assertEqual(skyline_port.results(self.plan(), *args), {})
        self.commit("27.1")
        self.assertEqual(skyline_port.results(self.plan(), *args), {})
        with self.assertRaisesRegex(ValueError, "changed"):
            skyline_port.run_checks(review, ["replay"], self.root, *args)


class PipelineTests(unittest.TestCase):
    @mock.patch.object(version_port, "prepare")
    @mock.patch.object(version_port, "diff")
    @mock.patch.object(version_port, "regen", return_value=1)
    def test_port_reports_partial_regeneration_without_returning_success(self, *_):
        args = argparse.Namespace(old="26.4.1", new="27.1", no_regen=False, base="HEAD",
                                  jobs=1, results=None, lines=10)
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / "report.json"

            def report(options):
                target.write_text(json.dumps([options.old, options.new]))
                return 0

            with mock.patch.object(version_port, "report", report):
                self.assertEqual(version_port.port(args), 1)
            self.assertEqual(json.loads(target.read_text()), ["26.4.1", "27.1"])
