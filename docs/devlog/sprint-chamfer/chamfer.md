# Chamfer build

Base 3d57ef2 (main after PR #223). One PR, as Jelmer prefers fewer, bigger PRs. Scope: the Chamfer operation, its card and the order warnings around it. No change to `src/toolpath/input.rs` or the op cache key.

## Decisions (Jelmer, 2026-12-18)

- C1, overrun: keep it safe, but run the tip 1 to 2 mm deeper when the V-bit allows, because the edge comes out cleaner. The tool then ends deeper and further out, so the reach checks count that extra reach. The overrun belongs on the side another operation clears anyway (pocket, outline, bore).
- C2, order: clear first, then chamfer, and warn when a Chamfer runs out of order. A part cannot be freed and then chamfered: a Chamfer after a profile that cuts its part loose gets a warning. A Chamfer after an outline that keeps tabs or an onion skin is fine.
- Cut loose: any profile that frees its part (through, no holding tabs, no onion skin) always warns, because that is never wanted.

## What was built

- `OpKind::Chamfer` with Width (the depth setting), Side (outside or inside), and an Advanced "Deeper by" overrun (auto 1 mm, at most 2 mm). A new Chamfer takes the widest-angle V-bit and a 1 mm width.
- Strategy `src/toolpath/strategy/chamfer.rs`: from the cone geometry it solves the tip offset `p` and depth `D = h + e`, so the cone meets the top at the edge offset by the width. The automatic overrun is lowered in 0.05 mm steps until it fits the cone length, the flutes, the stock and, inside, the shape. Notes explain a lowered or absent overrun, a non-cone tool and a width the bit cannot reach. Tabs are off; passes repeat the same path deeper.
- Checks (`src/checks/sequence.rs`, id `sequence`): Part cut loose, Chamfer out of order, Chamfer cuts past the cleared side (the band the tool reaches beyond the edge, not cleared to depth `D` by an earlier op).
- GUI card, operation button and icon; 31 strings in nl, de and it.
- Model plan row M22 records the two new wire keys (`side`, `overrun`), which re-pin the `arch_settings_keys` lists and the fixture fingerprint.

## Evidence

On the candidate commit (see the PR head), in the cloud container with the CI environment:

- `cargo test --lib`: all pass, including the new chamfer geometry and defaults tests.
- `cargo test --test integration`: all pass; `chamfer::` runs 8 tests, `golden::` includes the new `opt-chamfer` case.
- `cargo test --test i18n`: pass. `patio-i18n check nl|de|it`: no stale or missing entries.
- `cargo test -p patiocnc-gui`: 585 pass, 6 ignored.
- `cargo clippy --locked --workspace --all-targets -- -D warnings`, `cargo nextest run --locked --workspace --no-fail-fast`, `cargo fmt --all -- --check`: see the PR description for the results on the head SHA.
- `check-sizes.py` and `check-docs.py`: no problems.
- Golden drift: one new case, `tests/golden/opt-chamfer/` (30 files). No existing snapshot changed.
- Fixture fingerprint in `src/toolpath/cache/tests.rs` re-pinned: the two new optional keys are hashed as skipped fields. The op key is unchanged.
- Skipped: the shared-process `cargo test --workspace` run (CI never does it) and the shot sweep; the card was inspected in a headless screenshot.

Owed before claiming a clean edge: an air cut and a scrap cut with Jelmer. Simulation is not machine validation.
