"""Synthetic gate tests: no display, wall-clock benchmark, network, or fixtures needed."""
from contextlib import redirect_stdout
import hashlib
import io
import json
import subprocess
import unittest
from unittest.mock import Mock

import performance_gate as pg
from player_shutdown import close_player


class PlayerShutdownTests(unittest.TestCase):
    def setUp(self):
        self.player = Mock()
        self.player.poll.return_value = None
        self.request_close = Mock(return_value=True)

    def test_allows_normal_close_through_fios_watchdog_window(self):
        self.player.wait.return_value = 0
        close_player(self.player, self.request_close)
        self.request_close.assert_called_once_with()
        self.assertGreater(self.player.wait.call_args.kwargs["timeout"], 7)
        self.player.kill.assert_not_called()

    def test_watchdog_and_other_nonzero_exits_fail_the_trial(self):
        for status in (2, 1):
            self.player.wait.return_value = status
            with self.assertRaisesRegex(RuntimeError, f"status {status}"):
                close_player(self.player, self.request_close)
        self.player.kill.assert_not_called()

    def test_killing_a_hung_player_cannot_produce_a_valid_measurement(self):
        self.player.wait.side_effect = [subprocess.TimeoutExpired("Fio", 12), 1]
        with self.assertRaisesRegex(RuntimeError, "forced termination"):
            close_player(self.player, self.request_close)
        self.player.kill.assert_called_once_with()
        self.assertEqual(self.player.wait.call_count, 2)

    def test_unconfirmed_termination_stops_the_run(self):
        self.player.wait.side_effect = subprocess.TimeoutExpired("Fio", 15)
        with self.assertRaises(subprocess.TimeoutExpired):
            close_player(self.player, self.request_close)
        self.player.kill.assert_called_once_with()

    def test_early_exit_never_sends_to_a_stale_window(self):
        self.player.poll.return_value = 1
        with self.assertRaisesRegex(RuntimeError, "before the close"):
            close_player(self.player, self.request_close)
        self.request_close.assert_not_called()
        self.player.kill.assert_not_called()

    def test_missing_window_still_reaps_the_trial_and_fails(self):
        self.request_close.return_value = False
        with self.assertRaisesRegex(RuntimeError, "Could not deliver"):
            close_player(self.player, self.request_close)
        self.player.kill.assert_called_once_with()
        self.player.wait.assert_called_once()


PLAN_SHA, BASE, CANDIDATE, CONTEXT, FIXTURE = (char * 64 for char in "abcde")
CASE = "first-picture-h264"


def sample(value, marker=0):
    return {"value": value, "markers": {"frame_id": marker, "presented": True}}


def comparison(values_ab, values_ba=None, *, relative=30_000, absolute=5_000_000,
               unit="ns", better="lower"):
    """Default metric: 3% or 5 ms allowed, whichever is larger."""
    values_ba = values_ab if values_ba is None else values_ba
    orders = [order for _ in values_ab for order in ("AB", "BA")]
    plan = {
        "schema": pg.PLAN, "baseline_sha256": BASE, "context_sha256": CONTEXT,
        "cases": {CASE: {"fixture_sha256": FIXTURE, "unit": unit, "better": better,
                         "relative_budget_ppm": relative, "absolute_budget": absolute,
                         "expected": {"frame_id": 0, "presented": True}, "orders": orders}},
    }
    run = {
        "schema": pg.RUN, "plan_sha256": PLAN_SHA, "baseline_sha256": BASE,
        "candidate_sha256": CANDIDATE, "context_sha256": CONTEXT,
        "cases": {CASE: {"fixture_sha256": FIXTURE, "pairs": [
            {"round": i + 1, "order": order,
             "baseline": sample((values_ab if order == "AB" else values_ba)[i // 2][0]),
             "candidate": sample((values_ab if order == "AB" else values_ba)[i // 2][1])}
            for i, order in enumerate(orders)
        ]}},
    }
    return plan, run


def repeat(a, b, n=12):
    return [(a, b)] * n


class GateTests(unittest.TestCase):
    def evaluate(self, inputs):
        plan, run = inputs
        return pg.assess(plan, PLAN_SHA, run)

    def test_practical_budget_boundary_is_inclusive_and_uses_absolute_floor(self):
        self.assertEqual(self.evaluate(comparison(repeat(100_000_000, 105_000_000)))["status"], "pass")
        self.assertEqual(self.evaluate(comparison(repeat(100_000_000, 105_000_001)))["status"],
                         "regression")

    def test_large_cases_use_relative_budget(self):
        self.assertEqual(self.evaluate(comparison(repeat(300_000_000, 309_000_000)))["status"], "pass")
        self.assertEqual(self.evaluate(comparison(repeat(300_000_000, 309_000_001)))["status"],
                         "regression")

    def test_higher_is_better_and_zero_is_valid(self):
        def score(a, b):
            return self.evaluate(comparison(repeat(a, b), relative=10_000, absolute=1,
                                          unit="milli_fps", better="higher"))["status"]
        self.assertEqual(score(1000, 990), "pass")
        self.assertEqual(score(1000, 989), "regression")
        self.assertEqual(score(0, 10), "pass")

    def test_strong_regression_diagnostic(self):
        result = self.evaluate(comparison(repeat(100_000_000, 108_000_000, 16)))
        orders = result["cases"][CASE]["orders"]
        self.assertEqual(result["status"], "regression")
        for order in pg.ORDERS:
            self.assertEqual(orders[order]["p_regression"], 1 / (2**16))
            self.assertEqual(orders[order]["median_paired_slowdown"], 8_000_000)

    def test_order_bias_is_inconclusive_not_pooled_away(self):
        result = self.evaluate(comparison(repeat(100_000_000, 90_000_000),
                                          repeat(100_000_000, 109_000_000)))
        self.assertEqual([result["cases"][CASE]["orders"][o]["status"] for o in pg.ORDERS],
                         ["pass", "regression"])
        self.assertEqual(result["status"], "inconclusive")

    def test_mixed_data_cannot_pass_even_when_median_is_fast(self):
        result = self.evaluate(comparison(repeat(100_000_000, 90_000_000, 8)
                                          + repeat(100_000_000, 110_000_000, 4)))
        self.assertEqual(result["status"], "inconclusive")

    def test_countevidence_does_not_require_unanimous_samples(self):
        case = repeat(100_000_000, 101_000_000, 15) + repeat(100_000_000, 150_000_000, 1)
        self.assertEqual(self.evaluate(comparison(case))["status"], "pass")

    def test_per_stratum_correction_across_all_cases(self):
        import copy
        case = repeat(100_000_000, 101_000_000, 11) + repeat(100_000_000, 150_000_000, 1)
        plan, run = comparison(case)
        self.assertEqual(self.evaluate((plan, run))["status"], "pass")
        for name in ("first-picture-av1", "seek-h264", "seek-hevc"):
            plan["cases"][name] = copy.deepcopy(plan["cases"][CASE])
            run["cases"][name] = copy.deepcopy(run["cases"][CASE])
        self.assertEqual(self.evaluate((plan, run))["status"], "inconclusive")

    def test_exact_candidate_and_baseline_markers_outrank_timing(self):
        for lane in ("candidate", "baseline"):
            for wrong in (1, False, "0"):
                with self.subTest(lane=lane, wrong=wrong):
                    plan, run = comparison(repeat(100, 0))
                    run["cases"][CASE]["pairs"][2][lane]["markers"]["frame_id"] = wrong
                    result = self.evaluate((plan, run))
                    self.assertEqual(result["status"], "correctness_failed")
                    self.assertIn(f"pairs[2].{lane}", result["cases"][CASE]["errors"][0])

    def test_failed_trials_are_kept_and_block(self):
        plan, run = comparison(repeat(100, 99))
        run["cases"][CASE]["pairs"][-1]["candidate"] = {"error": "timeout"}
        self.assertEqual(self.evaluate((plan, run))["status"], "correctness_failed")
        run["cases"][CASE]["pairs"].pop()
        with self.assertRaisesRegex(pg.Invalid, "report every planned pair"):
            self.evaluate((plan, run))

    def test_unplanned_skips_and_duplicate_rounds_invalid(self):
        for key, value in (("order", "BA"), ("round", 2), ("round", True)):
            with self.subTest(key=key, value=value):
                plan, run = comparison(repeat(100, 99))
                run["cases"][CASE]["pairs"][0][key] = value
                with self.assertRaisesRegex(pg.Invalid, "planned round"):
                    self.evaluate((plan, run))

    def test_reject_wrong_provenance(self):
        for key, value in (("plan_sha256", "f"*64), ("context_sha256", "f"*64),
                           ("baseline_sha256", "f"*64), ("candidate_sha256", BASE)):
            with self.subTest(k=key):
                plan, run = comparison(repeat(100, 99))
                run[key] = value
                with self.assertRaises(pg.Invalid):
                    self.evaluate((plan, run))
        plan, run = comparison(repeat(100, 99))
        run["cases"][CASE]["fixture_sha256"] = "f" * 64
        with self.assertRaisesRegex(pg.Invalid, "fixture digest"):
            self.evaluate((plan, run))

    def test_underpowered_or_unbalanced_plan_invalid(self):
        with self.assertRaisesRegex(pg.Invalid, "balanced"):
            self.evaluate(comparison(repeat(100, 99, n=11)))
        plan, run = comparison(repeat(100, 99))
        plan["cases"][CASE]["orders"][0] = "BA"
        with self.assertRaisesRegex(pg.Invalid, "balanced"):
            self.evaluate((plan, run))

    def test_no_missing_or_extra_cases(self):
        plan, run = comparison(repeat(100, 99))
        run["cases"]["unplanned"] = run["cases"].pop(CASE)
        with self.assertRaisesRegex(pg.Invalid, "run.cases"):
            self.evaluate((plan, run))

    def test_reject_non_integer_observations(self):
        for value in (-1, True, 0.1, "9"):
            with self.subTest(value=value):
                plan, run = comparison(repeat(100, 99))
                run["cases"][CASE]["pairs"][0]["candidate"]["value"] = value
                with self.assertRaisesRegex(pg.Invalid, "expected an integer"):
                    self.evaluate((plan, run))

    def test_json_reader_and_cli_return_codes(self):
        class Input:
            def __init__(self, data):
                self.data = data
            def open(self, mode):
                return io.BytesIO(self.data)

        for raw in (b'{"dup":1,"dup":2}', b'{"t":NaN}', b'{"t":2.7}', b'{"t":1e3}', b'\xff'):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                pg.read_json(Input(raw))
        plan, run = comparison(repeat(100_000_000, 107_000_000))
        raw = json.dumps(plan).encode("utf-8")
        run["plan_sha256"] = hashlib.sha256(raw).hexdigest()
        out = io.StringIO()
        with redirect_stdout(out):
            code = pg.write_result(Input(raw), Input(json.dumps(run).encode("utf-8")))
        self.assertEqual((code, json.loads(out.getvalue())["status"]), (1, "regression"))
        out = io.StringIO()
        with redirect_stdout(out):
            code = pg.write_result(Input(raw + b"\n"), Input(json.dumps(run).encode("utf-8")))
        self.assertEqual((code, json.loads(out.getvalue())["status"]), (2, "invalid"))


if __name__ == "__main__":
    unittest.main()
