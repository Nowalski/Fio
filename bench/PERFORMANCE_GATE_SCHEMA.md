# Paired performance gate

The gate analyzes **previously recorded, matched baseline/candidate trials**. It does not run Fio,
prove a capture was genuine, or measure performance on a GitHub runner. Use this after functional
tests pass and before claiming a speed increase or approving a performance-sensitive release.

```sh
python -B -m unittest discover -s bench -p test_performance_gate.py
python -B bench/performance_gate.py plan.json observations.json
```

The first command is suitable for CI and uses synthetic data only. The second requires measurements
from a controlled machine. The output is one JSON object and the command exits:

| Code | Status | Meaning |
|---|---|---|
| 0 | pass | Every case gave convincing evidence of staying within its budget in **both** launch orders. This does not mean faster than the baseline. |
| 1 | regression | At least one case gave convincing evidence of exceeding its budget in **both** launch orders. |
| 2 | invalid | Bad or incomplete input, mismatched measurement context, wrong build/fixture identity, or too few planned pairs. |
| 3 | inconclusive | Sparse/noisy evidence or launch orders disagree. Do not turn this into a pass or a speed claim. |
| 4 | correctness_failed | At least one recorded trial failed or had incorrect exact result markers, irrespective of speed. |

Correctness failure outranks regression, then inconclusive. Other cases are still shown. Reports
use positive values for paired slowdowns, negative for speedups, irrespective of metric direction.
P-values and displayed medians are informational; classification uses exact integer/rational
arithmetic. The report retains plan, context, baseline and candidate digests for traceability.

## Collect a comparison

1. Choose an immutable known-good baseline, not whichever earlier run makes the candidate look
   good. Hash both exact runnable bundles, including runtime dependencies. A release ZIP hash
   is suitable when the captured extraction is checked against it; otherwise hash a sorted
   relative-path/file-digest manifest. Use identical settings unless the change explicitly
   requires a difference. Record differences in the report.
2. Write a plan *before* timing. List all intended cases, independent oracle markers, budgets,
   and a balanced, randomized AB/BA schedule. **A** = baseline; **B** = candidate. Use at least
   12 pairs per order (24 total) for each case; 16–24 per order is a better starting point for
   multiple cases. Do not treat frames from one run as independent pairs.
3. Save a local, sanitized context manifest including OS/hardware/driver, renderer or decoder
   mode, power state, capture method, fixture setup, warm/cold policy, and collector revision.
   Put its SHA-256 in the plan and run. For each pair keep the same conditions, release resources
   between trials, and use the declared order. If testing warm and cold starts, make them
   separate cases and actually apply the respective warm-up/cold-process protocol. Label what
   was cold; a fresh process does not prove cold disk, shader, or OS caches.
4. Record every planned trial, including timeouts or bad frames. Check *actual output* against
   an independent oracle: e.g. decode a synthetic frame ID from a captured player surface,
   or check both displayed lanes and expected PTS for a deterministic seek. A load event or
   player clock alone is not an adequate marker for first displayed picture. Report process
   startup, decoder/drop counters and visible playback as distinct metrics. Do not change
   the plan or discard samples in response to the measurements.
5. Keep raw timing/capture evidence locally. Report the conditions and measured improvement
   separately. Neither a pass nor a fast median proves superiority over other players, Windows
   builds, Linux/macOS, HDR outputs or devices. A gate result on synthetic sample data is not
   a player benchmark.

For frame-paced metrics, choose budgets that reflect the product and measurement resolution.
An illustrative starting policy for **first visible correct picture** is 3% or 8 ms, whichever
is larger, after a known-good repeatability run. That is not a universal SLA. Track visible startup,
paused seek correctness and latency, and continuous playback separately. To gate tail latency,
use an independently measured block statistic as the value for each observation, not 100 correlated
frames pretending to be 100 independent trials. Exact drop-count budgets or correctness markers
can guard zero-drop scenarios, where relevant.

## Input schema

UTF-8 JSON, no BOM, duplicate keys, floats, exponents, NaN or Infinity. Every object has exactly
the fields listed here. Unsigned numeric fields are JSON integers (not booleans or strings).
All digests are 64 lowercase hex characters. Files are limited to 16 MiB each. Case names, units
and marker names match the regular expression [a-z][a-z0-9_-]{0,47}.

### Plan: fio/performance-plan/v1

| Field | Type and meaning |
|---|---|
| schema | Exact string fio/performance-plan/v1. |
| baseline_sha256 | Approved exact baseline bundle or bundle-manifest digest. |
| context_sha256 | Capture-context manifest digest. |
| cases | Object of 1–16 unique case names to case specifications below. |

Each case specification:

| Field | Type and meaning |
|---|---|
| fixture_sha256 | Digest of exact fixture bytes, or fixture-manifest bytes for multi-file cases. |
| unit | Unit of both observation value and absolute budget, e.g. ns, bytes, milli_fps. |
| better | lower or higher. |
| relative_budget_ppm | Integer from 0 through 1,000,000. 30,000 ppm = 3%. |
| absolute_budget | Integer from 0 through 10^15 units. |
| expected | Object with 1–16 known marker names. Values are exact strings (1–160 printable characters), booleans, or integers with magnitude at most 10^15. |
| orders | Ordered list of AB or BA strings, with equal counts of each, 12–256 per order. |

### Observations: fio/performance-run/v1

| Field | Type and meaning |
|---|---|
| schema | Exact string fio/performance-run/v1. |
| plan_sha256 | SHA-256 of the exact plan *bytes*; even whitespace changes the digest. |
| baseline_sha256 | Same as the plan. |
| candidate_sha256 | Candidate bundle/manifest digest, distinct from the baseline. |
| context_sha256 | Same as the plan. |
| cases | Exactly the planned case names. |

Each case has fixture_sha256 (same as plan) and pairs (array, exactly the planned order and count).
Each pair has round (1-based sequential integer), order (AB or BA, matching that round in the plan),
baseline, and candidate. Each member is either an object with value (integer 0–10^15 in the
specified unit) plus markers (exact same names, types and values as expected), **or** a one-key
failure object with error equal to capture_failed, crash, no_output, timeout, or wrong_output.

For example, a single pair in a nanosecond timing case may look like:

```json
{
  "round": 1,
  "order": "AB",
  "baseline": {"value": 313000000, "markers": {"frame_id": 0, "presented": true}},
  "candidate": {"value": 308000000, "markers": {"frame_id": 0, "presented": true}}
}
```

A timed-out candidate is {"error": "timeout"}, not a duration of zero or an omitted pair.

## Statistical rule

For each pair compute the oriented slowdown: candidate − baseline for lower-is-better metrics,
baseline − candidate for higher-is-better metrics. A pair is in budget when its slowdown is at
most max(absolute_budget, baseline × relative_budget_ppm / 1,000,000). This condition is exact
even when a relative budget falls between units. Equal values are in budget.

Within each launch-order group, an exact one-sided binomial tail (probability 1/2 under the
boundary null) asks whether **more than half** the comparable trials are within budget, or above
it, respectively. Per-test alpha is 0.05 / (4 × case count), a conservative Bonferroni adjustment
for two directions in two order groups per case. Both groups must agree and clear that threshold
for a pass or a regression. This avoids averaging away warm-up/order differences. Wide variance
can give an inconclusive result even when the average looks fast.

The inference assumes trials in each order provide independent, representative paired
observations. Reordering rows after capture, optional stopping, repeated attempts until one
passes, sharing the same playback process unless that is the specified experiment, or changing
run conditions can violate the assumptions. Treat the gate as invalid then. If a result is
inconclusive, inspect the raw data and minimize sources of variance. Document every attempt;
if you redesign the experiment, use a new predeclared plan and fresh observations, and do not
discard the original result when reporting conclusions.

This guard does not control for unmeasured regimes, capture overhead, long-tail stalls not
included in the plan, or false provenance supplied by a collector. This is why correctness
tests, capture evidence, and a reproducible collection protocol still matter.
