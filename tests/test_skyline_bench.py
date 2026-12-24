import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest

from tools import skyline_bench as bench
from tools import skyline_soak
from tools import skyline_flight
from tools import skyline_view


class ViewTests(unittest.TestCase):
    def test_frame_tail_uses_nearest_rank_and_strict_tick_budget(self):
        actual = skyline_view.summarize({"frame_ms": list(range(100, 0, -1))})
        self.assertEqual(actual, dict(frames=100, fps=1000 / 50.5, p50=50, p95=95,
                                      p99=99, maximum=100, over50=50))

    def test_reject_invalid_flight(self):
        for frames in ([], [0], [1, -1], [float("nan")], [float("inf")]):
            with self.assertRaises(ValueError):
                skyline_view.summarize({"frame_ms": frames})


class FlightTests(unittest.TestCase):
    def test_outbound_matches_same_column_and_tick_phase_after_multiple_turns(self):
        self.assertEqual(skyline_flight.outbound_ticks(300, 4), 220)
        self.assertEqual(skyline_flight.outbound_ticks(2997, 4), 2893)
        with self.assertRaisesRegex(ValueError, "return leg"):
            skyline_flight.outbound_ticks(257, 4)

    def test_fringe_accepts_independent_swaps_only_and_requires_complete_coverage(self):
        gen = [0, 0, 0, 0, 0]
        a, b, c = [[0, 0, 1, x, 0] for x in (0, 2, 8)]
        ref, _ = skyline_flight.return_stats([gen, a, b, c], None)
        skyline_flight.return_stats([gen, c, a, b], ref, strict=True)
        for events in ([gen, b, a, c], [gen, a, b], [gen, a, b, c, a], [gen, gen, a, b, c]):
            with self.assertRaisesRegex(ValueError, "Fringe diverged"):
                skyline_flight.return_stats(events, ref, strict=True)

    def test_batch_cap_covers_every_receipt_including_non_peak_updates(self):
        view = dict(batch_limit=4, drain_stats=[2, 3000010, 3000010],
                    drain_passes=[[11, 3000010, 1000000, 900000, 2, 6, 4, 2, 1800000]],
                    drain_stages=[[2, 100, 1600000, 900, 199000]])
        profile = skyline_flight.drain_profile(view, 4)
        self.assertEqual((profile["over_3ms"], profile["max_batch"]), (1, 4))
        self.assertEqual(profile["peak"]["slowest_update"][2], 1600000)
        view["drain_passes"][0][6] = 5
        with self.assertRaisesRegex(ValueError, "batch profile"):
            skyline_flight.drain_profile(view, 4)

    def test_disk_lookups_can_repeat_but_decoration_cannot(self):
        load, decorate = [0, 0, 0, 1, 0], [0, 0, 1, 1, 0]
        events = [load, decorate, load]
        ref, _ = skyline_flight.return_stats(events, None, disk=True, strict=True)
        with self.assertRaisesRegex(ValueError, "Fringe diverged"):
            skyline_flight.return_stats([*events, decorate], ref, disk=True, strict=True)

    def test_return_compares_only_first_overlapping_writes(self):
        events = [[0, 0, 1, x, 0] for x in (0, 2, 8)]
        gen = [0, 0, 0, 0, 0]
        ref, _ = skyline_flight.return_stats([gen, *events], None)
        _, stats = skyline_flight.return_stats(
            [gen, *reversed(events), gen, events[0], [0, 0, 4, 8, 0]], ref)
        self.assertEqual(stats, dict(regenerated=1, redecorated=1, restored=0, restored_proto=1,
                                     inversions=1, first_inversion=((2, 0), (0, 0))))

    def test_destination_reports_changed_blocks_and_light_and_keeps_digest_gate(self):
        base = ("base", "a", [[1, 2, "stone", "dark"], [2, 2, "air", "sky"]])
        changed = ("worker", "b", [[1, 2, "ore", "dark"], [2, 2, "air", "dark"]])
        with self.assertRaisesRegex(ValueError, r"blocks 1 .*1, 2.*light 1 .*2, 2"):
            skyline_flight.check_destinations([base, changed])
        with self.assertRaisesRegex(ValueError, "digest diverged"):
            skyline_flight.check_destinations([base, ("worker", "b", base[2])])

    def test_pipeline_separates_worker_completion_wait_from_tick_pump(self):
        stage = [1, 1200, 1200, 0]
        flight = dict(mailbox_stages=["proto", "decorated", "finished", "light_view", "lit", "other"],
                      mailbox=[stage, [2, 60_000_000, 50_000_000, 1], stage, [0]*4, stage, [0]*4],
                      coordinator=[8, 9000], idle=[[0]*4])
        stats = skyline_flight.pipeline_stats(flight, True)
        self.assertEqual(stats["decorated"], dict(count=2, mean_us=30_000, peak_ns=50_000_000,
                                                  over_25ms=1))
        with self.assertRaisesRegex(ValueError, "owner"):
            skyline_flight.pipeline_stats(flight, False)
        flight["idle"][0][0] = 1
        with self.assertRaisesRegex(ValueError, "activity"):
            skyline_flight.pipeline_stats(flight, True)

    def test_turn_windows_follow_displacement_and_count_only_first_arrivals(self):
        coords = ([(x, 0) for x in range(33)] + [(32, z) for z in range(1, 33)]
                  + [(32, z) for z in range(31, -1, -1)] + [(33, 0)])
        points = [p for p in coords for _ in range(2)]
        samples = [[x, 100, i // 2 not in (32, 33, 39, 65, 70, 97), 0, 0, 0]
                   for i, (x, _) in enumerate(points)]
        flight = dict(ticks_per_chunk=2, radius=6, samples=samples, turns=True, pressure=True,
                      lead=True, z=[z for _, z in points], destination="abc",
                      padding_ns=[12_000_000]*len(points), start_delay_ns=[0]*len(points))
        row = dict(flight=flight, tick_samples_ns=[[52_000_000] + [0]*6]*len(points))
        stats = skyline_flight.summarize(row, 2, stress="ahead")
        self.assertEqual((stats["corner"], stats["reverse"]), ((2, 7), (2, 6)))
        self.assertEqual((stats["missed"], stats["dark_ticks"], stats["unpadded_over"]), (6, 12, 0))
        flight["z"][130] = 33
        with self.assertRaisesRegex(ValueError, "route"):
            skyline_flight.summarize(row, 2, stress="ahead")

    def test_idle_updates_do_not_hide_next_tick_lateness(self):
        flight = dict(ticks_per_chunk=1, radius=6, pump="server",
                      samples=[[0, 100, True, 1, 0, 0], [1, 100, True, 1, 0, 0]],
                      start_delay_ns=[0, 2_000_000],
                      idle=[[2, 8_000_000, 4_000_000, 2_000_000], [0, 0, 0, 0]])
        row = dict(flight=flight, tick_samples_ns=[[t, *([0] * 6)] for t in (40_000_000, 49_000_000)])
        stats = skyline_flight.summarize(row, 1, "server")
        self.assertEqual((stats["over"], stats["late"], stats["spills"]), (0, 1, 1))
        self.assertEqual((stats["idle_calls"], stats["idle_update_ns"]), (2, 4_000_000))
        with self.assertRaisesRegex(ValueError, "mode"):
            skyline_flight.summarize(row, 1, "guarded")
        flight["idle"].pop()
        with self.assertRaisesRegex(ValueError, "between-tick"):
            skyline_flight.summarize(row, 1, "server")

    def test_arrival_counts_once_and_pacing_delay_counts_toward_deadline(self):
        samples = [[0, 100, True, 2, 1, 0], [0, 200, True, 1, 2, 0],
                   [1, 300, False, 0, 4, 1], [1, 400, False, 0, 2, 0],
                   [2, 200, True, 1, 1, 1]]
        flight = dict(ticks_per_chunk=2, radius=6, samples=samples,
                      start_delay_ns=[0, 10_000_000, 10_000_001, 0, 0])
        row = dict(flight=flight, tick_samples_ns=[[40_000_000] + [0]*6]*5)
        result = skyline_flight.summarize(row, 2)
        self.assertEqual((result["arrivals"], result["missed"], result["dark_ticks"]), (2, 1, 2))
        self.assertEqual((result["over"], result["late"]), (0, 1))
        samples[2][0] = 0
        with self.assertRaisesRegex(ValueError, "route"):
            skyline_flight.summarize(row, 2)


class SoakTests(unittest.TestCase):
    def test_budget_matches_local_ticks_and_excludes_unmatched_overruns(self):
        def run(*times):
            return dict(tick_samples_ns=[[t * 10**6, 0, 0, 0, 0, 0, (t - 5) * 10**6]
                                         for t in times])

        rows = [run(80, 60, 55, 45), run(40, 50, 56, 52), run(40, 40, 57, 53)]
        result = skyline_soak.budget_profile(rows, start=2)
        self.assertEqual(result["over_by_run"], [[2, 3], [3, 4], [3, 4]])
        self.assertEqual(result["repeated_ticks"], [3, 4])
        self.assertEqual(result["matched"], 3)
        self.assertEqual(result["mean_delta_ms"]["creature_loop"], 10)
        with self.assertRaises(ValueError):
            skyline_soak.budget_profile([run(60), run(40, 50)])

    def test_nav_profile_cuts_each_repeat_separately_and_counts_large_batches(self):
        rows = [dict(tick_samples_ns=[[1], [1]], nav_phases=[[n, 500, 3000, c], [9000]*4])
                for n, c in [(1000, 127), (3000, 128)]]
        self.assertEqual(skyline_soak.navigation_profile(rows, 1),
                         dict(prediction_us=2, requests_us=0.5, search_us=3, large=1, ticks=2))
        rows[1]["nav_phases"].pop()
        with self.assertRaisesRegex(ValueError, "navigation phases"):
            skyline_soak.navigation_profile(rows)

    def test_nav_comparison_catches_moved_searches_with_equal_totals(self):
        control = dict(nav_reused=[0, 0], path_counts=[[32, 30], [0, 0]], tick_samples_ns=[[1], [1]])
        trial = dict(control, nav_reused=[8, 3])
        self.assertEqual(skyline_soak.check_navigation([control], [trial]), 11)
        trial["path_counts"] = [[0, 0], [32, 30]]
        with self.assertRaisesRegex(ValueError, "hit counts"):
            skyline_soak.check_navigation([control], [trial])

    def test_repeated_overruns_exclude_isolated_stalls_and_exact_budget(self):
        samples = [[90, 51, 52, 200], [50, 100, 54, 35]]
        tail = skyline_soak.tail_profile(
            [{"tick_samples_ns": [[t * 1_000_000] * 7 for t in run]} for run in samples])
        self.assertEqual(tail["over_budget_all_repeats"], 2)
        self.assertEqual(tail["last_repeated_overrun"], 3)
        self.assertEqual(tail["slowest_repeated_ticks"], [3, 2])

    def test_push_comparison_matches_the_same_tick_and_ignores_fallback(self):
        serial = [(1_000, False), (20_000, False), (5_000, False)]
        trial = [(2_000, True), (1_000, False), (2_000, True)]
        self.assertEqual(skyline_soak.matched_pushes(serial, trial),
                         dict(ticks=2, wins=1, serial_us=3, shared_us=2))

    def test_slow_ticks_use_repeat_local_numbers_and_preserve_phase_rows(self):
        repeats = [{"tick_samples_ns": [[1] * 7 for _ in range(120)]} for _ in range(2)]
        for repeat, tick, ms in [(0, 3, 60), (1, 101, 80), (1, 1, 70)]:
            repeats[repeat]["tick_samples_ns"][tick - 1] = [ms * 1_000_000] * 7
        tail = skyline_soak.tail_profile(repeats)
        self.assertEqual(tail["worst_ticks"], [101, 1, 3])
        self.assertEqual(tail["first_100"], 2)
        self.assertEqual(tail["mean_ms"]["creature_loop"], 70)

    def test_serial_push_control_rejects_worker_activity(self):
        row = dict(hash="same", entities=100, trajectory=[], tick_samples_ns=[[1]],
                   final_pushes=[[1000, True]])
        raw = dict(repeat_seeds=True, deterministic=True, audit=False, serial_pushes=True,
                   repeats_detail=[row, row])
        with self.assertRaisesRegex(ValueError, "final push"):
            skyline_soak.check(raw, 1, 2, False, None)

    def test_convoy_requires_real_traffic_and_planned_queries(self):
        traffic = dict(meetings=10, crossings=0, blocked=2)
        row = dict(hash="same", entities=100, trajectory=[], tick_samples_ns=[[1]] * 32,
                   factory=dict(convoy=traffic), shared_collision_grids=32, pair_hits=0)
        raw = dict(repeat_seeds=True, deterministic=True, audit=False, convoy=True,
                   pair_override=True, repeats_detail=[row, row])
        with self.assertRaisesRegex(ValueError, "Inactive convoy"):
            skyline_soak.check(raw, 32, 2, False, None)
        traffic["crossings"] = 20
        with self.assertRaisesRegex(ValueError, "planning activity"):
            skyline_soak.check(raw, 32, 2, False, None)
        row["pair_hits"] = 400
        skyline_soak.check(raw, 32, 2, False, None)

    def test_detects_missed_cross_chunk_contact_even_without_audit(self):
        row = dict(hash="same", entities=1, trajectory=[], tick_samples_ns=[[1]],
                   contacts={"cross_chunk_steps": 1})
        raw = dict(repeat_seeds=True, deterministic=True, audit=False,
                   repeats_detail=[row, dict(row, contacts={"cross_chunk_steps": 0})])
        with self.assertRaisesRegex(ValueError, "cross-chunk"):
            skyline_soak.check(raw, 1, 2, False, None)

    def test_detects_transient_divergence_even_if_final_states_match(self):
        row = dict(hash="same", entities=1, trajectory=["a", "b", "c"], tick_samples_ns=[[1]] * 3)
        raw = dict(repeat_seeds=True, deterministic=True, audit=True, repeats_detail=[row, row])
        reference = skyline_soak.check(raw, 3, 2, True, None)
        raw["repeats_detail"] = [dict(row, trajectory=["a", "d", "c"])] * 2
        with self.assertRaisesRegex(ValueError, "tick 2"):
            skyline_soak.check(raw, 3, 2, True, reference)


def series(suite, records):
    return {"format": 1, "suite": suite, "workers": [1, 2], "runs": 1,
            "resources_sha256": "a" * 64, "host": {"cpu": "test"},
            "records": [{"workers": w, "raw": r} for w, r in enumerate(records, 1)]}


def mobs(base, state="abc"):
    return {"benchmark": "mob_tick_bench", "seed": 1234, "mobs": 1500,
            "ticks_per_repeat": 80, "warmup_ticks": 20, "spawning": False,
            "deterministic": True, "repeat_hash": state, "repeat_entities": 1500,
            "repeats": 5, "repeats_detail": [
                {"entities": 1500, "hash": state, "total_ns_per_tick": base + i}
                for i in (-2, -1, 0, 1, 1000)]}


def chunks():
    report = series("chunks", [
        [{"phase": "proto", "chunks": 256, "threads": n, "wall_s": 2 / n},
         {"phase": "decorate", "chunks": 196, "wall_s": 0.5 / n}]
        for n in (1, 2)])
    report["snapshots"] = [{"terrain": "1" * 64, "decorated": "2" * 64} for _ in range(2)]
    return report


class SkylineBenchTests(unittest.TestCase):
    def test_combat_lookups_must_be_enabled_and_consistent_across_workers(self):
        report = series("mobs", [mobs(100), mobs(100)])
        for item in report["records"]:
            raw = item["raw"]
            raw["indexed_hits"] = True
            for repeat in raw["repeats_detail"]:
                repeat["combat_lookups"] = 20
        bench.analyze(report)
        raw["indexed_hits"] = False
        with self.assertRaisesRegex(ValueError, "combat lookups"):
            bench.analyze(report)
        for repeat in raw["repeats_detail"]:
            repeat["combat_lookups"] = 0
        with self.assertRaisesRegex(ValueError, "Mixed combat"):
            bench.analyze(report)

    def test_work_profile_checks_node_totals_and_includes_absent_callers(self):
        row = dict(searches={"Melee.tick": [2, 9, 6, 42]}, events={"hit": [1, 30]},
                   post_ns={"dispatch": 40})
        repeat = dict(work=[row], turn_profile={"PathSearch": {"samples": [[42, 2]]}})
        bench.check_work(repeat, 1)
        empty = dict(work=[dict(searches={}, events={}, post_ns={})])
        medians = list(bench.work_medians([repeat, empty], 1))
        self.assertIn(("searches", "Melee.tick", [1, 4.5, 3, 21]), medians)
        row["searches"]["Melee.tick"][1] = 13
        with self.assertRaisesRegex(ValueError, "search profile"):
            bench.check_work(repeat, 1)
        row["searches"]["Melee.tick"][1] = 9
        row["events"]["hit"][1] = 50
        with self.assertRaisesRegex(ValueError, "post-loop"):
            bench.check_work(repeat, 1)

    def test_scheduler_dispatch_must_match_jobs_and_verification_is_untimed(self):
        report = series("mobs", [mobs(100), mobs(100)])
        report["workers"][1] = report["records"][1]["workers"] = 4
        for record in report["records"]:
            raw = record["raw"]
            raw.update(serial_collision_grid=False, scheduler="adaptive", path_mode=None, body_mode=None)
            raw.update(terrain_motion=None, scheduled_terrain=True)
            raw["phases"] = {p: {"samples_ns_per_tick": [10] * 5}
                             for p in ("creature_snapshot", "creature_collision_prepare")}
            for repeat in raw["repeats_detail"]:
                repeat.update(shared_collision_grids=0, dispatch=["ordered"] * 80,
                              path_counts=[[0, 0]] * 80, body_hits=0, terrain_masks=0, terrain_moves=0)
        repeat["shared_collision_grids"] = 1
        repeat.update(terrain_masks=3, terrain_moves=12)
        repeat["dispatch"][12] = "starts"
        repeat["path_counts"][12] = [32, 30]
        bench.analyze(report)
        repeat["path_counts"][13] = [32, 30]
        with self.assertRaisesRegex(ValueError, "path counts"):
            bench.analyze(report)
        repeat["path_counts"][13] = [0, 0]
        repeat["dispatch"][12] = "bodies"
        with self.assertRaisesRegex(ValueError, "scheduler dispatch"):
            bench.analyze(report)
        repeat["dispatch"][12] = "starts"
        for record in report["records"]:
            record["raw"]["scheduler"] = "verify"
        with self.assertRaisesRegex(ValueError, "Verification timings"):
            bench.compare(report, report)

    def test_path_ticks_require_a_batch_and_verification_is_untimed(self):
        report = series("mobs", [mobs(100), mobs(100)])
        report["workers"][1] = report["records"][1]["workers"] = 4
        for record in report["records"]:
            raw = record["raw"]
            raw.update(serial_collision_grid=False, path_mode="verify")
            raw["phases"] = {p: {"samples_ns_per_tick": [10] * 5}
                             for p in ("creature_snapshot", "creature_collision_prepare")}
            for repeat in raw["repeats_detail"]:
                repeat.update(shared_collision_grids=0, path_counts=[[0, 0]] * 80)
        repeat.update(shared_collision_grids=80)
        repeat["path_counts"][20] = [32, 18]
        bench.analyze(report)
        with self.assertRaisesRegex(ValueError, "Verification timings"):
            bench.compare(report, report)
        for mode in ("refresh-verify", "melee-verify", "filtered-verify"):
            for record in report["records"]:
                record["raw"]["path_mode"] = mode
            with self.assertRaisesRegex(ValueError, "Verification timings"):
                bench.compare(report, report)
        repeat["path_counts"][20] = [0, 1]
        with self.assertRaisesRegex(ValueError, "path counts"):
            bench.analyze(report)

    def test_turn_ticks_select_individual_samples_and_validate_totals(self):
        report = series("mobs", [mobs(100), mobs(100)])
        report["turn_profile"] = True
        for record in report["records"]:
            for repeat in record["raw"]["repeats_detail"]:
                samples = [[0, 0]] * 80
                samples[20] = [80, 2]
                repeat["turn_profile"] = {"Setup": dict(ns_per_tick=1, calls=2, samples=samples)}
        bench.analyze(report)
        self.assertEqual(bench.turn_samples(report, 20)[1, "Setup"], [0] * 5)
        self.assertEqual(bench.turn_samples(report, 21)[2, "Setup"], [80] * 5)
        with self.assertRaises(ValueError):
            bench.turn_samples(report, 0)
        samples[20] = [80, 1]
        with self.assertRaises(ValueError):
            bench.analyze(report)

    def test_body_measurements_require_dispatch_and_verify_is_untimed(self):
        report = series("mobs", [mobs(100), mobs(100)])
        report["workers"][1] = report["records"][1]["workers"] = 4
        for record in report["records"]:
            raw = record["raw"]
            raw.update(serial_collision_grid=False, body_mode="verify")
            raw["phases"] = {p: {"samples_ns_per_tick": [10] * 5}
                             for p in ("creature_snapshot", "creature_collision_prepare")}
            for repeat in raw["repeats_detail"]:
                repeat.update(shared_collision_grids=0, body_hits=0)
        repeat.update(shared_collision_grids=80, body_hits=300)
        bench.analyze(report)
        with self.assertRaisesRegex(ValueError, "Verification timings"):
            bench.compare(report, report)
        repeat["shared_collision_grids"] = 0
        with self.assertRaisesRegex(ValueError, "body hit"):
            bench.analyze(report)

    def test_tick_percentiles_use_individual_samples_and_the_same_worst_tick(self):
        samples = [[i * 1_000_000, 0, 0, 0, 0, 0, 1] for i in range(1, 101)]
        samples[0][-1] = 900
        samples[-1][-1] = 700
        stats = bench.tick_stats(reversed(samples))
        self.assertEqual([stats[k] // 1_000_000 for k in ("p50", "p95", "p99", "maximum")],
                         [50, 95, 99, 100])
        self.assertEqual(stats["over"], 50)
        self.assertEqual(stats["worst"]["creature_loop"], 700)

    def test_incomplete_tick_traces_and_mixed_populations_are_rejected(self):
        report = series("mobs", [mobs(100), mobs(100)])
        for record in report["records"]:
            raw = record["raw"]
            raw["tick_columns"] = bench.TICK_COLUMNS
            for repeat in raw["repeats_detail"]:
                repeat["tick_samples_ns"] = [[100, 0, 0, 90, 2, 1, 80]] * 80
        bench.analyze(report)
        raw["mobs"] = 6000
        with self.assertRaisesRegex(ValueError, "Inconsistent mobs"):
            bench.analyze(report)
        repeat["tick_samples_ns"].pop()
        with self.assertRaisesRegex(ValueError, "per-tick"):
            bench.analyze(report)

    def test_factory_requires_motion_and_stable_press_outcomes(self):
        report = series("mobs", [mobs(100), mobs(100)])
        for record in report["records"]:
            raw = record["raw"]
            raw["scene"] = "factory"
            for repeat in raw["repeats_detail"]:
                repeat["contacts"] = {"cross_chunk_stops": 3792, "cross_chunk_steps": 48}
                repeat["factory"] = dict(writes=21840, crossings=237, press_stops=40, press_releases=8)
        self.assertIn(("mob_factory", 2), bench.analyze(report)[0])
        repeat["factory"]["path_updates"] = True
        with self.assertRaisesRegex(ValueError, "factory path updates"):
            bench.analyze(report)
        del repeat["factory"]["path_updates"]
        repeat["factory"]["crossings"] -= 1
        with self.assertRaisesRegex(ValueError, "factory motion"):
            bench.analyze(report)
        repeat["factory"]["crossings"] += 1
        for repeat in raw["repeats_detail"]:
            repeat["factory"]["press_releases"] = 7
        with self.assertRaisesRegex(ValueError, "factory motion"):
            bench.analyze(report)

    def test_terrain_reports_separate_verification_and_reject_unplanned_moves(self):
        report = series("mobs", [mobs(100), mobs(100)])
        report["workers"][1] = report["records"][1]["workers"] = 4
        for record in report["records"]:
            raw = record["raw"]
            raw.update(serial_collision_grid=False, terrain_motion="verify")
            raw["phases"] = {p: {"samples_ns_per_tick": [10] * 5}
                             for p in ("creature_snapshot", "creature_collision_prepare")}
            for repeat in raw["repeats_detail"]:
                repeat.update(shared_collision_grids=0, terrain_masks=0, terrain_moves=0)
        repeat.update(shared_collision_grids=80, terrain_masks=2, terrain_moves=400)
        bench.analyze(report)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            bench.show_grid(report)
        self.assertIn("verify terrain, 2 masks built, 400 moves resolved", out.getvalue())
        with self.assertRaisesRegex(ValueError, "Verification timings"):
            bench.compare(report, report)
        for record in report["records"]:
            record["raw"]["terrain_motion"] = "local-verify"
        with self.assertRaisesRegex(ValueError, "Verification timings"):
            bench.compare(report, report)
        repeat["terrain_masks"] = 0
        with self.assertRaisesRegex(ValueError, "terrain counters"):
            bench.analyze(report)

    def test_grid_summary_validates_dispatch_and_phase_samples(self):
        report = series("mobs", [mobs(100), mobs(100)])
        report["workers"][1] = report["records"][1]["workers"] = 4
        for record in report["records"]:
            raw = record["raw"]
            raw["serial_collision_grid"] = False
            raw["phases"] = {
                "creature_collision_prepare": {"samples_ns_per_tick": [12000, 12000, 1000, 1000, 1000]},
                "creature_snapshot": {"samples_ns_per_tick": [2000, 2000, 13000, 2000, 2000]},
            }
            for repeat in raw["repeats_detail"]:
                repeat["shared_collision_grids"] = 80 if record["workers"] == 4 else 0
        bench.analyze(report)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            bench.show_grid(report)
        self.assertIn("14.000 400/400", out.getvalue())
        raw["serial_collision_grid"] = True
        with self.assertRaisesRegex(ValueError, "helper grid"):
            bench.analyze(report)
        raw["serial_collision_grid"] = False
        report["records"][0]["raw"]["serial_collision_grid"] = True
        with self.assertRaisesRegex(ValueError, "Mixed collision"):
            bench.analyze(report)
        raw["phases"]["creature_collision_prepare"]["samples_ns_per_tick"].pop()
        with self.assertRaisesRegex(ValueError, "preparation timings"):
            bench.analyze(report)

    def test_sweep_hits_require_a_shared_snapshot(self):
        report = series("mobs", [mobs(100), mobs(100)])
        report["workers"][1] = report["records"][1]["workers"] = 4
        for record in report["records"]:
            raw = record["raw"]
            raw.update(serial_collision_grid=False, parallel_sweeps=True)
            raw["phases"] = {p: {"samples_ns_per_tick": [10] * 5}
                             for p in ("creature_snapshot", "creature_collision_prepare")}
            for repeat in raw["repeats_detail"]:
                repeat.update(shared_collision_grids=0, sweep_hits=0)
        repeat.update(shared_collision_grids=80, sweep_hits=87)
        bench.analyze(report)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            bench.show_grid(report)
        self.assertIn("87 planned sweeps used", out.getvalue())
        repeat["shared_collision_grids"] = 0
        with self.assertRaisesRegex(ValueError, "sweep hit"):
            bench.analyze(report)

    def test_contacts_need_stable_cross_chunk_stops_and_steps(self):
        report = series("mobs", [mobs(100), mobs(100)])
        for record in report["records"]:
            raw = record["raw"]
            raw["scene"] = "contacts"
            for repeat in raw["repeats_detail"]:
                repeat["contacts"] = {"cross_chunk_stops": 3800, "cross_chunk_steps": 48}
        self.assertIn(("mob_contacts", 2), bench.analyze(report)[0])
        with self.assertRaisesRegex(ValueError, "Workload"):
            bench.compare(report, series("mobs", [mobs(100), mobs(100)]))
        repeat["contacts"]["cross_chunk_steps"] = 0
        with self.assertRaisesRegex(ValueError, "cross-chunk"):
            bench.analyze(report)
        repeat["contacts"]["cross_chunk_steps"] = 48
        repeat["contacts"]["cross_chunk_stops"] -= 1
        with self.assertRaisesRegex(ValueError, "cross-chunk"):
            bench.analyze(report)

    def test_move_summary_uses_paired_stages_and_checks_box_counts(self):
        report = series("mobs", [mobs(10000), mobs(10000)])
        report["turn_profile"] = True
        for record in report["records"]:
            for i, repeat in enumerate(record["raw"]["repeats_detail"]):
                repeat["turn_profile"] = {
                    "Setup": {"ns_per_tick": 40, "calls": 5},
                    "MoveSetup": {"ns_per_tick": 100, "calls": 5},
                    "MoveEntities": {"ns_per_tick": 100 if i < 3 else 900, "calls": 4},
                    "MoveResolve": {"ns_per_tick": 900 if i < 2 else 100, "calls": 4},
                    "MovePosition": {"ns_per_tick": 100, "calls": 4},
                    "MoveSupport": {"ns_per_tick": 100, "calls": 4},
                    "MoveFinish": {"ns_per_tick": 100, "calls": 4},
                }
                repeat["movement"] = dict(empty_entities=3, entity_boxes=2, zero_input=0,
                                          blocked_descent=1, horizontal_clip=0, chunk_crossings=1)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            bench.show_turns(report)
        self.assertIn("do_move median 1.400 us/tick", out.getvalue())
        self.assertIn("chunk_crossings 5", out.getvalue())
        repeat["movement"]["empty_entities"] = 4
        with self.assertRaisesRegex(ValueError, "box count"):
            bench.analyze(report)

    def test_turn_comparison_rejects_different_timers(self):
        reports = [series("mobs", [mobs(100), mobs(100)]) for _ in range(2)]
        for report, key in zip(reports, ("Travel", "Body")):
            report["turn_profile"] = True
            for record in report["records"]:
                for repeat in record["raw"]["repeats_detail"]:
                    repeat["turn_profile"] = {
                        phase: {"ns_per_tick": 30, "calls": 4} for phase in ("Setup", key)}
        with self.assertRaisesRegex(ValueError, "turn phases"):
            bench.compare(*reports)

    def test_blocked_resolution_is_a_subset_of_resolution_time(self):
        repeat = {
            "movement": dict(empty_entities=3, entity_boxes=0, zero_input=0, blocked_descent=2,
                             horizontal_clip=0, chunk_crossings=0, fast_descents=1,
                             blocked_resolve_ns=1500),
            "turn_profile": {k: dict(calls=3, ns_per_tick=20) for k in (
                "MoveSetup", "MoveEntities", "MoveResolve", "MovePosition", "MoveSupport", "MoveFinish")},
        }
        bench.check_movement(repeat, "fast")
        with self.assertRaisesRegex(ValueError, "descent"):
            bench.check_movement(repeat, "reference")
        repeat["movement"]["blocked_resolve_ns"] = 1601
        with self.assertRaisesRegex(ValueError, "descent"):
            bench.check_movement(repeat, "fast")

    def test_turn_timing_is_exclusive_and_separate_from_plain_ticks(self):
        baseline = series("mobs", [mobs(100), mobs(90)])
        report = series("mobs", [mobs(120), mobs(110)])
        report["turn_profile"] = True
        for record in report["records"]:
            for i, repeat in enumerate(record["raw"]["repeats_detail"]):
                repeat["turn_profile"] = {
                    "Setup": {"ns_per_tick": 10 + i, "calls": 80},
                    "Travel": {"ns_per_tick": 60, "calls": 80},
                }
        bench.analyze(report)
        self.assertEqual(bench.turn_samples(report)[2, "Setup"], [10, 11, 12, 13, 14])
        with self.assertRaisesRegex(ValueError, "instrumentation"):
            bench.compare(baseline, report)
        report["records"][0]["raw"]["repeats_detail"][0]["turn_profile"]["Travel"]["ns_per_tick"] = 115
        with self.assertRaisesRegex(ValueError, "exclusive"):
            bench.analyze(report)

    def test_archived_samples_reproduce_noise_timing(self):
        data = json.loads((bench.ROOT / "docs/skyline/scaling.json").read_text())
        pool, _ = bench.analyze(data)
        self.assertEqual(len(pool["noise_tiles", 8]), 27)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            bench.show(pool)
        self.assertIn("3535.90000", out.getvalue())
        self.assertIn("85.10000", out.getvalue())

    def test_archived_ticks_ignore_derived_medians(self):
        data = json.loads((bench.ROOT / "docs/skyline/level-ticks-dcb5252.json").read_text())
        data["modes"][1]["full_tick_ns_per_step"]["median"] = 0
        pool, _ = bench.analyze(data)
        self.assertEqual(sorted(pool["full/10000", 1])[4], 2394275)

    def test_missing_worker_fails(self):
        report = chunks()
        report["records"].pop()
        with self.assertRaisesRegex(ValueError, "Incomplete series"):
            bench.analyze(report)

    def test_chunk_phase_units_and_snapshot_mismatch(self):
        report = chunks()
        pool, _ = bench.analyze(report)
        self.assertEqual(pool["decorate", 2], [250000000])
        self.assertEqual(pool["proto", 1], [2000000000])
        report["snapshots"][1]["decorated"] = "3" * 64
        with self.assertRaisesRegex(ValueError, "decorated snapshot mismatch"):
            bench.analyze(report)

    def test_changed_mob_state_rejected_across_workers_and_versions(self):
        with self.assertRaisesRegex(ValueError, "Inconsistent"):
            bench.analyze(series("mobs", [mobs(100), mobs(50, "changed")]))
        with self.assertRaisesRegex(ValueError, "result changed"):
            bench.compare(series("mobs", [mobs(100), mobs(50)]),
                          series("mobs", [mobs(90, "new"), mobs(40, "new")]))

    def test_nonfinite_or_zero_time_is_invalid(self):
        for value in (float("nan"), float("inf"), 0, -1):
            report = chunks()
            report["records"][0]["raw"][0]["wall_s"] = value
            with self.assertRaisesRegex(ValueError, "Invalid timing"):
                bench.analyze(report)

    def test_resource_key_tracks_worldgen(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "facts.json").write_text("{}")
            (root / "worldgen").mkdir()
            noise = root / "worldgen/noise.json"
            noise.write_text("1")
            key = bench.resource_key(root)
            noise.write_text("2")
            self.assertNotEqual(key, bench.resource_key(root))

    def test_regression_exit_codes_and_host_guard(self):
        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stdout(io.StringIO()), \
                contextlib.redirect_stderr(io.StringIO()):
            old, new = Path(tmp) / "old.json", Path(tmp) / "new.json"
            old.write_text(json.dumps(series("mobs", [mobs(100), mobs(50)])))
            report = series("mobs", [mobs(100), mobs(55)])
            new.write_text(json.dumps(report))
            args = ["compare", str(old), str(new), "--fail-over"]
            self.assertEqual(bench.main(args + ["9"]), 1)
            self.assertEqual(bench.main(args + ["10"]), 0)
            report["host"]["cpu"] = "another"
            new.write_text(json.dumps(report))
            self.assertEqual(bench.main(args + ["20"]), 2)

    def test_identical_snapshots_required_across_revisions(self):
        candidate = chunks()
        for pair in candidate["snapshots"]:
            pair["terrain"] = "9" * 64
        with self.assertRaisesRegex(ValueError, "result changed"):
            bench.compare(chunks(), candidate)

    def test_cross_resource_comparison_is_rejected(self):
        candidate = chunks()
        candidate["resources_sha256"] = "9" * 64
        with self.assertRaisesRegex(ValueError, "Resource inputs differ"):
            bench.compare(chunks(), candidate)

    def test_isolation_prevents_seed_replay_and_directory_reuse(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            env = bench.isolated(root, 2)
            homes = [Path(env[k]) for k in ("HORIZON_HOME", "HORIZON_LAUNCHER_HOME",
                                             "XDG_DATA_HOME", "XDG_CONFIG_HOME")]
            self.assertEqual(len(set(homes)), 4)
            self.assertTrue(all(p.parent == root and p.is_dir() for p in homes))
            self.assertNotIn("HORIZON_TEST_SEEDS", env)
            self.assertEqual(env["HORIZON_WORKER_THREADS"], "2")
            self.assertEqual(env["HORIZON_PARALLEL_TICK"], "1")
