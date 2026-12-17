# Session 1B · Persistence and CAM foundations

## Work contracts

Base `origin/main` at `12234c4a6615c6a38edb50cc6e18b51a2e76df32` (#196).
The starting checkout was #195 (`4ba180acc7d8356ef2f8137728bc68b8ec98925f`).
PRs stay open for maintainer review. No hardware runs, golden updates, GUI changes,
new strategies or R4.1 implementation. Ext 6 and the UX audit remain separate.

1. **R4.0, A1 and focused R5.2**, branch `ai/cam-foundations-characterization`.
   Own this log and tests in cache, step_down, bore and vcarve_flat.
   Require unchanged output, independent replay, negative controls and measured baselines.
2. **Ext 8.4**, branch `ai/cam-foundations-air`. Own the model air decision,
   settings resolution, pipeline initial height, summary, setup sheet, G1 tests and legacy notes.
   Preserve both the wire field and the in-memory dry-run override.
3. **Automatic relief depth**, branch `ai/cam-foundations-relief-air`.
   Own relief preparation and its regression. Isolate any change to unsafe heights.

## Persistence reconciliation

The [previous report](../sprint-2026-12-17/persistence.md) left the version refusal
wording and C01 open. On the merged tree, `persistence::load_project_with_report`
and `compat` own the report, dialect detection and air conversion. Version 2
and the refusal naming both versions and recommending a newer reader are in
`persistence/mod.rs` (including a header probe on decode failure).
`validate_and_normalize` runs ID normalization before reference repair.
`project_for_save`, `to_wire` and `save_to` own file export. The config
set-aside tests, marker lint and M17 shape alias tests remain in place.
No second migration or wording change. G11's machine-index restore asymmetry
and G13's null-type message stay as recorded in [legacy](../../legacy.md).

G1 distinguishes imported projects (first lift Z5, operation rapid Z15, floor Z7
for 3 mm depth) from constructed jobs with the override (first lift Z15).
Dropping the latter also makes an unflagged operation cut at Z−3. Removing the
public override requires a caller migration decision. Inferring it from all
operations being flagged would change the first lift of saved projects.

## Stage contract and remaining gaps

| Stage | Inputs, order and observable result |
|---|---|
| Resolve and start | Expand cutting geometry, normalize a machine copy and resolve post capabilities first. Work zero translates XY, top Z is 0 or thickness minus origin height. The initial lift and spindle/tool ordering depend on the post. Rack numbers and H offsets are machine-specific. |
| Prepare | Resolve contours, role tools held to limits, settings, stock, safe height, air, units, selected tabs, applicable alternative cutters and height map. Hash serialized input plus language, excluding PlanEnv. Parallel misses may finish out of order. Completed preparations survive a sibling error. |
| Plan and emit | Consume results in operation order, reporting the first failure. V-carve additionally keys raw and normalized travel, holder, clamps, stock and motion. Plans include the exact incoming XYZ bits. Passes, links and dressups produce OpPath items. Em assigns roles, changes tools and emits events, moves and timing. |
| Finish and render | Append operation notes to job notes. Rebuild V-carve arc guards even on hits. Render with current post, properties, units and numbering, recording line-to-event sources. Append speed-cap and verifier notes. Retiming adds the acceleration delta. |
| Verify and replay | Match ordered motion against independent final-text facts. Check ATC sequencing separately. Bore can emit native split arcs while estimates use 0.01 mm chords. Replay reconstructs stock coordinates from rounded words. Compare signed sweep, pitch and endpoints rather than move counts. Source maps alone cannot prove geometry. |

No new missing serialized strategy input identified. Stale marks compare operation
IDs, order and combined prepare/plan fingerprints. Stock, machine or job edits mark
all old operations. The exact incoming XYZ belongs to the plan memo only. An
upstream edit can therefore change downstream travel even if its own fingerprint
stays current. Keep export tied to the current complete job.

The existing V-carve optimization suite supplies rectangle and circle oracles,
thin arms, islands, disjoint paths, fallback, clamps, link hazards, arc guarding
and negative controls. Flat and budget tests cover no-room and refusal cases.
Additional replay checks exercise zero wall stock and both tools. These sampled
checks cannot certify continuous coverage or real machine clearance.

## R4.1 handoff

- Extend GenError and Note in place. Retain string wrappers, ordering, operation
  identity, tool role and source errors. Distinguish cancellation, empty work,
  invalid input, geometry, post and verification failures. The summary's fixed
  10 mm wording does not describe deep lifts. Coordinate translated text separately.
- Check cancellation inside long planning loops (including relief), ordering,
  links, clearing, dressups, rendering and verification. Check again before
  publication and after verification/retiming. Today a cancellation during the
  last two stages can still return success. Measure external calls separately.
- Cache complete successes only. Both inserts follow successful computation
  without an intervening flag check. Preserve completed sibling entries and
  deterministic note order. Exercise stage-controlled cancellation, retry on
  the same cache, replaced GUI jobs, lost workers and export after failure.
  The GUI drops the superseded receiver. A failed replacement clears old output.
- Preserve half-away ties and binary decimal behavior. Bound public precision
  before indexing the 40-digit buffer (40 reads past the end, large scaled
  values can overflow u128 earlier). Nonfinite passthrough is not validation.

## Evidence and disposition

- [#200](https://github.com/JelmerV/PatioCNC/pull/200) adds characterization.
  The A1 replay check failed on three discarded mutations of the starting tree.
  Removing the cap reached 2.222 mm instead of 2. Skipping the first clearing
  layer reached 1 mm against a 0.6 mm limit. Removing clearance padding changed
  the nearest margin outside 0.040 ± 0.004 mm. The Bore control reverses a G3
  without changing its endpoints or source map and requires readback rejection.
  A test post cancels during render, then alternates real and air jobs on one cache.
- [#201](https://github.com/JelmerV/PatioCNC/pull/201) (head when this was written: `596ef516`; see the PR for
  what landed) shares the air decision. G1 primes a real-cut cache and checks reopened dry runs
  including the 8 mm lift threshold.
- [#202](https://github.com/JelmerV/PatioCNC/pull/202) (head when this was written: `8a4a2032`) addresses
  an actual dry run cutting stock. For the pyramid scaled to 12 mm, automatic
  depth on and stored depth 1 mm, replay reached Z−2. Applying the established
  2 mm air margin to the effective depth gives Z2 and retract Z19. Retain any
  greater existing lift. This changes previously unsafe air programs only.
  **Checks owner follow-up** — `checks::Kind::ZTravel` compares stock plus
  ordinary safe height (17 mm here) against travel. It can miss even the
  19 mm above-stock retract. Verify actual machine headroom independently.

All three target main independently. Suggested review order is #200, #201,
#202. The safety fix can land first. Exact head checks are recorded on each PR.

## Release baseline

Linux x86_64, AMD EPYC 9V74, two CPU quota, rustc 1.100.1, locked release
with LTO at #196, RAYON_NUM_THREADS=2. Shared cloud host with concurrent
builds. Compare trends only. No cycle-time or machine validation claims.

Build with `cargo build --locked --release --bin patio-gcode --example bench_baseline`.
Run `target/release/patio-gcode tests/data/NAME.project.json` five times with an
empty isolated PATIOCNC_CONFIG_DIR. Hash stdout including the CLI summary.
Child user plus system CPU in ms (median and range) includes startup and I/O.
A sixth run with PATIOCNC_NO_CACHE=1 matched every hash. Each CLI run builds a fresh cache, so this
compares a cold cache with a disabled one, not warm hits.

| Project | Bytes | CPU ms | SHA-256 |
|---|---:|---:|---|
| outside_holes | 13163 | 7.72 (7.07–26.14) | `947aab5f3674a89fabfe41a8e2298413f04fd1334bbb62c42f9d8717e7e44247` |
| tx35_two_tools | 5871 | 6.4 (5.98–6.96) | `1cb4ec631367d6362d1d18051974196c22dc1a463f728a78ca1888a0487f305f` |
| vcarve_circle | 98388 | 661.77 (616.6–684.41) | `78d3901b8a371c2592a75c45e9c0f05ba6b384e7db33ca5af84e38e92bd9dd23` |
| oval_sign_phase5 | 721010 | 1671.64 (1485.38–1825.28) | `0c7c658b869a3d1579ae91d245e5ea22df5757fe92a071bd7dc59e5c700ff327` |
| relief-ledges | 403157 | 41.15 (34.64–48.72) | `b78f7d400eab53cf7af5fbc96db8f67ebe747f312671ad587ad6d17cf792684d` |

Run `target/release/examples/bench_baseline --only NAME --runs 5 --json NAME.json`
separately for each row. Times are wall ms (median / IQR).
Grid overrides to three runs. Readback is an additional verify, crosscheck
and replay. The runner skips this extra pass on grid. RSS is process high water.

| Name | Cold | Warm | Readback | Moves | Bytes | Peak KiB | Prepare / plan bytes |
|---|---:|---:|---:|---:|---:|---:|---:|
| large-relief | 499.05 / 111.53 | 5.78 / 2.44 | 2.36 / 0.97 | 7225 | 111527 | 14396 | 175409 / 312188 |
| complex-vcarve | 3294.31 / 1226.33 | 70.74 / 32.29 | 60.04 / 41.90 | 33215 | 755190 | 49080 | 1974144 / 1330504 |
| grid-5k | 1807.77 / 216.04 | 1638.22 / 553.06 | — | 505000 | 12481297 | 301036 | 3840256 / 20800371 |

| Name | Fixture SHA-256 | Program SHA-256 |
|---|---|---|
| large-relief | `3831d75de18c0c1ddd610633336af18efa98164761f60073654475e8fb4f8f53` | `5ea99958563074d11da3ce66dce8ca4862fac53c2f80cc14547ae296978e8c68` |
| complex-vcarve | `940f9daa3d04ef45c3c67999db791cda5fc09e7528c4787d041555471b996676` | `2f2698d49da353c2143b3b2cd39ba33174f49cf4f0e408ac5adbfa961594fdab` |
| grid-5k | `7075c78e96743f73bdd49161015836639a580c2a08606b83cb033be0d9af5ca6` | `46eec7c7b12b6d23f0b7e3dabfe2edfe43520fc36e26bf9babb6825d009890be` |

Every unchanged warm run hit all preparations and plans (1, 4 and 1).
The stock runner cancelled all five relief jobs 8 ms after launch. Signal
to join took 4.47 ms median, 5.63 ms p95, 24.87 ms maximum.

### Locating the slow stages

A separate local probe reused the runner's fixtures and release library. To
repeat, loop five times per fixture, using a fresh `Cache::with_budget(256 << 20, 0)`
twice and then a fresh `Cache::new()` twice. Time `generate_cached` on calls
1, 2 and 4, verify cache counters and compare SHA-256 of every program.
Run `readback_ms` separately on call 4. Then call `measure_cancellation`
with each fixture's data and 20 runs (record the input name because the helper
hardcodes its label). All 60 requests returned Cancelled. The runner uses
the sorted sample at floor(0.95 × (n−1)).

| Fixture | Cold / prepare hit only / both hits (median ms) | Extra readback ms | Cancel p50 / p95 / max ms |
|---|---:|---:|---:|
| Complex V-carve | 3913 / 1633 / 84 | 82 | 2.61 / 23.87 / 41.97 |
| Large relief | 702 / 5.92 / 5.78 | 1.74 | 0.44 / 8.08 / 30.23 |
| Grid 5k | 1373 / 1193 / 649 | 608 | 8.82 / 98.72 / 158.12 |

All program hashes matched the table above. The biggest costs avoided by
cache hits are V-carve preparation and planning, then relief preparation.
Grid still spends substantial time after both hits, with independent reading
and replay alone taking hundreds of milliseconds. These differences are
indicators under contention, not isolated stage timings. Profile grid emission,
rendering and verification separately before optimizing. Its slowest cancellation
exceeded 100 ms. An early signal does not bound late-stage latency.
