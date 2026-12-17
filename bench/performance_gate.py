#!/usr/bin/env python3
"""Gate paired Fio observations against a predeclared practical budget."""
import argparse
import hashlib
import json
import re
import sys
from fractions import Fraction
from math import comb
from pathlib import Path
from statistics import median

PLAN = "fio/performance-plan/v1"
RUN = "fio/performance-run/v1"
VERSION = "fio/performance-result/v1"
LIMIT = 16 * 1024 * 1024
MAX_VALUE = 10**15
SCALE = 1_000_000
ORDERS = ("AB", "BA")
MIN_PER_ORDER = 12
MAX_PER_ORDER = 256
EXIT = {"pass": 0, "regression": 1, "invalid": 2, "inconclusive": 3, "correctness_failed": 4}
FAILURES = ("capture_failed", "crash", "no_output", "timeout", "wrong_output")


class Invalid(ValueError):
    """The plan or observations do not establish a valid comparison."""


def require(condition, message):
    if not condition:
        raise Invalid(message)


def fields(obj, names, where):
    require(isinstance(obj, dict) and obj.keys() == set(names.split()),
            f"{where}: expected exactly {names}")


def uint(value, maximum, where):
    require(type(value) is int and 0 <= value <= maximum,
            f"{where}: expected an integer from 0 to {maximum}")


def digest(value, where):
    require(isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value),
            f"{where}: expected a lowercase SHA-256")


def slug(value):
    return isinstance(value, str) and re.fullmatch(r"[a-z][a-z0-9_-]{0,47}", value)


def marks(value, where):
    require(isinstance(value, dict) and 1 <= len(value) <= 16,
            f"{where}: expected 1–16 exact markers")
    for key, observed in value.items():
        require(slug(key), f"{where}: invalid marker name")
        require(type(observed) in (str, bool, int), f"{where}.{key}: expected scalar marker")
        if type(observed) is int:
            require(-MAX_VALUE <= observed <= MAX_VALUE, f"{where}.{key}: integer out of range")
        if type(observed) is str:
            require(1 <= len(observed) <= 160 and observed.isprintable(),
                    f"{where}.{key}: expected printable marker, 1–160 characters")


def matches(a, b):
    return a.keys() == b.keys() and all(type(a[k]) is type(v) and a[k] == v for k, v in b.items())


def read_json(path):
    def unique(pairs):
        obj = dict(pairs)
        require(len(obj) == len(pairs), "Duplicate JSON key")
        return obj

    def reject_number(value):
        raise Invalid(f"Invalid JSON number: {value[:32]}")

    with path.open("rb") as stream:
        raw = stream.read(LIMIT + 1)
    require(len(raw) <= LIMIT, "Input exceeds 16 MiB")
    return json.loads(raw.decode("utf-8"), object_pairs_hook=unique, parse_constant=reject_number,
                      parse_float=reject_number), hashlib.sha256(raw).hexdigest()


def validate_plan(plan):
    fields(plan, "schema baseline_sha256 context_sha256 cases", "plan")
    require(plan["schema"] == PLAN, "Unsupported plan schema")
    digest(plan["baseline_sha256"], "plan.baseline_sha256")
    digest(plan["context_sha256"], "plan.context_sha256")
    cases = plan["cases"]
    require(isinstance(cases, dict) and 1 <= len(cases) <= 16, "Plan needs 1–16 cases")
    for name, case in cases.items():
        require(slug(name), "Invalid case name")
        where = f"plan.cases.{name}"
        fields(case, "fixture_sha256 unit better relative_budget_ppm absolute_budget expected orders", where)
        digest(case["fixture_sha256"], f"{where}.fixture_sha256")
        require(slug(case["unit"]), f"{where}.unit: expected a short unit such as ns")
        require(case["better"] in ("lower", "higher"), f"{where}.better: expected lower or higher")
        uint(case["relative_budget_ppm"], SCALE, f"{where}.relative_budget_ppm")
        uint(case["absolute_budget"], MAX_VALUE, f"{where}.absolute_budget")
        marks(case["expected"], f"{where}.expected")
        orders = case["orders"]
        require(isinstance(orders, list) and all(o in ORDERS for o in orders)
                and MIN_PER_ORDER <= orders.count("AB") == orders.count("BA") <= MAX_PER_ORDER,
                f"{where}.orders: predeclare a balanced AB/BA order with 12–256 pairs per order")


def observation(raw, expected, where):
    if isinstance(raw, dict) and raw.keys() == {"error"}:
        require(raw["error"] in FAILURES, f"{where}: unknown failure code")
        return None, f"{where}: {raw['error']}"
    fields(raw, "value markers", where)
    uint(raw["value"], MAX_VALUE, f"{where}.value")
    marks(raw["markers"], f"{where}.markers")
    if not matches(raw["markers"], expected):
        return None, f"{where}: exact correctness markers do not match the plan"
    return raw["value"], None


def upper_tail(successes, n):
    """Exact one-sided binomial tail under p=1/2; comparisons remain integer/rational."""
    return Fraction(sum(comb(n, j) for j in range(successes, n + 1)), 1 << n)


def assess(plan, plan_sha256, data):
    validate_plan(plan)
    fields(data, "schema plan_sha256 baseline_sha256 candidate_sha256 context_sha256 cases", "run")
    require(data["schema"] == RUN, "Unsupported run schema")
    for key in ("baseline_sha256", "candidate_sha256", "context_sha256", "plan_sha256"):
        digest(data[key], f"run.{key}")
    require(data["plan_sha256"] == plan_sha256, "Run does not match the exact plan bytes")
    require(data["baseline_sha256"] == plan["baseline_sha256"], "Run used a different baseline")
    require(data["candidate_sha256"] != data["baseline_sha256"], "Candidate equals baseline")
    require(data["context_sha256"] == plan["context_sha256"], "Run context does not match the plan")
    fields(data["cases"], " ".join(plan["cases"]), "run.cases")
    # Four one-sided declarations per case (two orders, two directions).
    alpha = Fraction(1, 20 * 4 * len(plan["cases"]))
    cases = {}
    for name, spec in plan["cases"].items():
        raw = data["cases"][name]
        where = f"run.cases.{name}"
        fields(raw, "fixture_sha256 pairs", where)
        require(raw["fixture_sha256"] == spec["fixture_sha256"], f"{where}: fixture digest differs")
        pairs = raw["pairs"]
        require(isinstance(pairs, list) and len(pairs) == len(spec["orders"]),
                f"{where}: report every planned pair, including failed trials")
        strata = {order: [] for order in ORDERS}
        errors = []
        for i, (pair, order) in enumerate(zip(pairs, spec["orders"]), 1):
            label = f"{where}.pairs[{i - 1}]"
            fields(pair, "round order baseline candidate", label)
            require(type(pair["round"]) is int and pair["round"] == i and pair["order"] == order,
                    f"{label}: expected planned round {i}, order {order}")
            a, a_err = observation(pair["baseline"], spec["expected"], f"{label}.baseline")
            b, b_err = observation(pair["candidate"], spec["expected"], f"{label}.candidate")
            if a_err or b_err:
                errors.extend(error for error in (a_err, b_err) if error)
                continue
            delta = (b - a) if spec["better"] == "lower" else (a - b)
            budget = max(SCALE * spec["absolute_budget"], a * spec["relative_budget_ppm"])
            strata[order].append((delta, delta * SCALE <= budget))
        if errors:
            cases[name] = {"status": "correctness_failed", "failed_trials": len(errors),
                           "errors": errors[:8]}
            continue
        by_order = {}
        for order, rows in strata.items():
            n = len(rows)
            inside = sum(within for _, within in rows)
            p_pass, p_regression = upper_tail(inside, n), upper_tail(n - inside, n)
            by_order[order] = {
                "pairs": n,
                "within_budget": inside,
                "median_paired_slowdown": median(delta for delta, _ in rows),
                "p_pass": float(p_pass),
                "p_regression": float(p_regression),
                "status": "pass" if p_pass <= alpha else (
                    "regression" if p_regression <= alpha else "inconclusive"),
            }
        statuses = {s["status"] for s in by_order.values()}
        cases[name] = {
            "status": statuses.pop() if len(statuses) == 1 else "inconclusive",
            "unit": spec["unit"],
            "orders": by_order,
        }
    statuses = {case["status"] for case in cases.values()}
    outcome = next((status for status in ("correctness_failed", "regression", "inconclusive")
                    if status in statuses), "pass")
    return {"schema": VERSION, "status": outcome, "plan_sha256": plan_sha256,
            "baseline_sha256": data["baseline_sha256"], "candidate_sha256": data["candidate_sha256"],
            "context_sha256": data["context_sha256"], "per_test_alpha": float(alpha), "cases": cases}


def write_result(plan_path, run_path):
    try:
        plan, sha = read_json(plan_path)
        run, _ = read_json(run_path)
        result = assess(plan, sha, run)
    except (OSError, ValueError, RecursionError) as err:
        result = {"schema": VERSION, "status": "invalid", "error": str(err)}
    print(json.dumps(result, sort_keys=True, indent=2, allow_nan=False))
    return EXIT[result["status"]]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plan", type=Path)
    parser.add_argument("observations", type=Path)
    args = parser.parse_args(argv)
    return write_result(args.plan, args.observations)


if __name__ == "__main__":
    sys.exit(main())
