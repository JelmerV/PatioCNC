# PatioCNC documentation

See [contributor workflows and skills](../AGENTS.md). Start with the [product](product/README.md), [architecture](architecture/README.md) or [roadmap](../ROADMAP.md). For a change, follow the [development loop](engineering/development.md). For file formats, see [compatibility](legacy.md), [setup recovery](user/recovery.md) and [usage data](user/usage-data.md). For measurements, see [benchmark evidence](reference/benchmarks/README.md).

| Path | What | For |
|---|---|---|
| [`features.md`](features.md) | Every feature and option of the program, one page per area (`features/`) | users |
| [`windows.md`](windows.md) | The Windows installer: what it installs, how to remove it, that it is unsigned, how it is built | Windows users, maintainers |
| [`controllers.md`](controllers.md) | What Smoothieware and Duet / RepRapFirmware expect, the gaps against the post manifest, and future golden cases; a research page, nothing run on hardware | post authors |
| [`posts/authoring.md`](posts/authoring.md) | Writing a post package: the manifest keys, templates, `--check-post` | post authors |
| [`reference/cli-json.md`](reference/cli-json.md) | `patio-gcode inspect` and `validate`: the JSON report's fields, codes and exit statuses | script and agent authors |
| [`testing.md`](testing.md) | The tests and the golden files | contributors |
| [`screenshots.md`](screenshots.md) | Screenshots without a screen: `scripts/shot.sh`, the sweep and every screenshot switch | contributors |
| [`engineering/rust-standards.md`](engineering/rust-standards.md) | Rust engineering standards: formatting, visibility, error handling, safety, dependencies | contributors |
| [`engineering/testing-and-performance.md`](engineering/testing-and-performance.md) | Verification gates, golden immutability, reproducible benchmarks, PR evidence checklist | contributors |
| [`engineering/toolpath-hunt.md`](engineering/toolpath-hunt.md) | What a systematic search found in the generated toolpaths, ranked by danger, with the settings that trigger each finding, and the harness that looks for them | contributors, maintainers |
| [`engineering/inlay-fit.md`](engineering/inlay-fit.md) | Why an inlay did not close, the shape the pocket and the plug get, what the tools cannot do, the targets and the fit test | contributors, maintainers |
| [`engineering/interface.md`](engineering/interface.md) | Interface standards: the permanent visual, layout, interaction and CAM rules for the desktop app, and where their values live | contributors |
| [`engineering/usage-reports.md`](engineering/usage-reports.md) | Reading usage bundles people send: `patio-gcode usage`, the reports and what they answer | maintainers |
| [`engineering/sprint.md`](engineering/sprint.md) | Autonomous sprint integration branches, review record format, `check-sprint.py`, resumability and runtime adapters | contributors, maintainers |
| [`engineering/lessons.md`](engineering/lessons.md), [`engineering/lessons-native-curves.md`](engineering/lessons-native-curves.md) | What the sprints taught that the code and plans do not say: pitfalls, measurements, open items, process | contributors |
| [`plans/groups-and-layers.md`](plans/groups-and-layers.md), [`plans/groups-and-layers-later.md`](plans/groups-and-layers-later.md) | Groups in groups, layers and selection: decisions and contracts, and the open ideas and known limits | contributors |
| [`translating.md`](translating.md) | Adding or fixing a language | translators |
| [`flatpak.md`](flatpak.md) | The Flatpak: what it contains, the sandbox, how to build it by hand | users, maintainers |
| [`arm64.md`](arm64.md) | Running on a 64-bit Raspberry Pi: what was tried, what is unknown, the options for shipping an ARM64 build | contributors, maintainers |
| [`macos-notarization.md`](macos-notarization.md) | How the macOS dmg would be signed with a Developer ID and notarized, what that costs, and the ad-hoc fallback | maintainers |

[Publishing PatioCNC](engineering/releases.md) covers version tags, drafts, public previews and promotion. [Pages](../.github/workflows/pages.yml) deploys the [static website](../website/index.html) on release publication and promotion or by [manual dispatch](engineering/website.md).

## History

The workspace plan (layout, user flows with the audit's numbers, research, pictures) was carried out and removed. What lasts is in
the [interface standards](engineering/interface.md), the [product page](product/README.md) and the [lessons](engineering/lessons.md);
the plan is in the [tree at a8a635f](https://github.com/JelmerV/PatioCNC/tree/a8a635f330acf126f0446bfcf2cf240a1c6bc3d7/docs/plans):

```sh
git fetch --depth=1 origin a8a635f330acf126f0446bfcf2cf240a1c6bc3d7
git show a8a635f330acf126f0446bfcf2cf240a1c6bc3d7:docs/plans/workspace.md   # and workspace-layout, -flows, -research
```

Sprint logs are working records. When a sprint has merged, its lasting lessons go to the [lessons pages](engineering/lessons.md), its
decisions stay in its plan, and the logs leave the tree. The logs of the sprints up to native curves (CAM foundations, diagnostics,
verification, Ext 6, Chamfer, the workspace audit, foundations and editor, native curves) are in the
[tree at 01a5ea8](https://github.com/JelmerV/PatioCNC/tree/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog):

```sh
git fetch --depth=1 origin 01a5ea807eddd4b05d5a471d344f3b2041995732
git ls-tree -r --name-only 01a5ea807eddd4b05d5a471d344f3b2041995732 docs/devlog
```


[Pre-migration tree](https://github.com/JelmerV/PatioCNC/tree/687b9fd7bc12af22955f4b18b79ab21db092ee7c/docs/devlog) including original specs, decisions and logs. The current plans are self-contained; open the archive only for background. From any clone, shallow ones included:

```sh
git fetch --depth=1 origin 687b9fd7bc12af22955f4b18b79ab21db092ee7c   # needed once in a shallow clone; about 2 s
git show 687b9fd7bc12af22955f4b18b79ab21db092ee7c:docs/devlog/README.md
git ls-tree -r --name-only 687b9fd7bc12af22955f4b18b79ab21db092ee7c docs/devlog
```
