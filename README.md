<picture>
  <source media="(prefers-color-scheme: dark)" srcset="website/banner-dark.png">
  <img src="website/banner-light.png" alt="PatioCNC" width="480">
</picture>

# PatioCNC

**From design to machining.**

PatioCNC is a modern, open-source design and CAM application for CNC routers. Create and import designs, generate toolpaths,
simulate machining operations, and export machine-specific G-code — all within a unified desktop workspace.

Built with Rust, PatioCNC combines an approachable design experience with precise machining control, a flexible CAM engine and
an extensible architecture.

It runs on Linux, macOS and Windows, and is free software under the GPL-3.0-or-later ([origins and credits](#project-origins)).
The [project page](https://jelmerv.github.io/PatioCNC/) shows what it does; this repository is the place for downloads, problems and the source.

## Overview

- **Design.** Draw shapes, text and layers with snapping, typed values and node editing, or import SVG, DXF, PDF, bitmaps and STL / OBJ
  models. Edit with booleans, offsets, fillets, trim and extend, arrays and nesting on the stock. Text stays editable and can
  follow an arc or the edge of a shape; a built-in single-line font draws with a pen or an engraving bit.
- **Toolpaths.** Profile, pocket, V-carve, drill, helical bore, inlay, 3D relief, pen drawing and photo V-carve, each with its own tool, depths
  and passes; rest machining, finishing passes, adaptive and trochoidal clearing, ramps, helical entry, tabs and lead-ins.
- **Simulation.** A 2D canvas and a simulated 3D view of the machined stock that replays the job, with background
  checks for cuts too deep, into the table or the clamps, outside the machine area, and rapids through material.
- **Manufacturing.** Machine profiles with their own post processor (GRBL, grblHAL, FluidNC, Mach3 / LinuxCNC, Marlin or a post
  package), tool libraries, tool racks for tool changers, and a printable setup sheet. Before the G-code is saved it is read back
  independently of the generator and checked against the planned moves and the tool changes.
- **Extensibility.** Post processors are packages (`post.toml`, with an optional `post.rhai` script for handlers that need
  logic; see [docs/posts/authoring.md](docs/posts/authoring.md)); machines are folders you can share as `.patiomachine` files;
  tool libraries and translations are plain files; `patio-gcode` writes G-code from the command line. The CAM core is a separate
  crate with no GUI dependency.
- **The workspace.** Light and dark themes in the PatioCNC colours with Inter and IBM Plex Mono built in, or the desktop's accent
  and fonts (Preferences → Appearance); millimetres or inches (decimals or fractions); English, Dutch, German, French, Spanish and Italian; a setup assistant, a
  quick tour and seven sample projects.

Every option is described in [docs/features.md](docs/features.md); what changed in each version is in [CHANGELOG.md](CHANGELOG.md).
Settings and machine lists of versions before 0.8.0 are not carried over; old projects open, and you choose their machine again.
See the [roadmap](ROADMAP.md) for priorities and the [documentation guide](docs/README.md) for contributors.

[![A sign made in PatioCNC from an empty board to the G-code (click to play the video)](website/showcase-poster.jpg)](website/showcase.mp4)

*From an empty board to G-code in about a minute ([video](website/showcase.mp4)): draw the outline and the screw holes, type a name, choose how each is cut, watch the job in 3D and export it.*

![Operations: the toolpaths of a rounded plate with a pocketed name and four drilled holes](website/screenshot-2d.png)
*Draw or import shapes, assign them to profile, pocket, V-carve, drill or inlay operations, and set the tool, depth, passes and options such as tabs, ramping and lead-in.*

![3D preview: the finished cut in light wood](website/screenshot-3d.png)
*3D preview, here in inches shown as fractions (millimetres, decimal inches and fractions are a setting): the job is replayed on the stock, so you can check the finished cut before sending the G-code to the machine.*

[![The 3D preview replaying a job (click to play the video)](website/demo-poster.jpg)](website/demo.mp4)

*The 3D preview replaying a job: the cutter follows the toolpath and the stock is carved as it goes ([full-quality video](website/demo.mp4)).*

## The desktop app

**Download:** [Get PatioCNC](https://jelmerv.github.io/PatioCNC/#downloads). Choose an AppImage for Linux, a disk image for macOS, and an installer (`.msi`) and a portable zip for Windows. PatioCNC is provided as it is: check the G-code and run it without cutting before you trust it on your machine. To build it yourself, see [Build from source](#build-from-source).

**Install on a Mac** (Apple silicon or Intel)

1. Download the `-macos.dmg` from the [official PatioCNC releases](https://github.com/JelmerV/PatioCNC/releases). You don't need Rust to run the app.
2. Open the disk image, drag PatioCNC into Applications, eject the disk image and open PatioCNC from Applications.
3. The app is [ad-hoc signed](docs/macos-notarization.md) and hasn't been notarized by Apple. If macOS can't verify the developer, first confirm the download came from the official release. If you trust it, open **System Settings → Privacy & Security** after the launch attempt and follow [Apple's Open Anyway instructions](https://support.apple.com/en-us/102445). Stop if macOS reports malware or a damaged app.

Help → About shows the version, licence, this repository and the upstream project, and buttons to open the config folder and copy version info for a bug report (version, system and kernel, desktop session, CPU and memory, window scale, graphics driver, config folder; no user or computer name).

A release build keeps a record of what you do in it and how long that takes (actions, tools, which part of the window was clicked, times and counts; never file names, drawings or text) in the config folder, to help fix bugs. PatioCNC never sends it: Help → Usage data shows it line by line and saves it as a file for you to send by hand. Turn it off in Preferences → Privacy. See [docs/user/usage-data.md](docs/user/usage-data.md).

### Build from source

PatioCNC needs Rust 1.95 or newer (the core crate and the command-line tool alone build with 1.89). The desktop app is Rust, but on Linux it links against OpenSSL, so the OpenSSL development files and `pkg-config` are needed; the core crate and the command-line tool need no C compiler. Install Rust from [rustup.rs](https://rustup.rs). Then, on any system:

    cargo run --release -p patiocnc-gui
    cargo run --release -p patiocnc-gui -- path/to/project.patio

Projects save as `.patio` files. The `.json`, `.putia` and `.putiacnc` projects of PutiaCNC still open in the GUI and command-line tool; Save writes such a project as a new `.patio` file and leaves the old one as it is. Projects of earlier PatioCNC versions do not open.

The program is called `patiocnc`. Your tool and machine libraries are stored per user (set `PATIOCNC_CONFIG_DIR` to use another folder). On its first start PatioCNC copies the setup of PutiaCNC (its machines, tool libraries, preferences and recovery snapshots) from PutiaCNC's folder when it finds one, and leaves that folder as it is.

#### Linux

- Install `pkg-config` and the OpenSSL development files (`libssl-dev` on Debian and Ubuntu, `openssl-devel` on Fedora); the window needs the usual X11 or Wayland and OpenGL libraries.
- Libraries are kept in `~/.config/patiocnc` (or `$XDG_CONFIG_HOME/patiocnc`).
- `packaging/install.sh` installs the build for your user: the program in `~/.local/bin`, a menu entry and the icons (`--uninstall` removes them). Run it on Wayland (Hyprland, Sway, GNOME): there the window cannot carry its own icon, so taskbars and launchers find it through the menu entry.

#### macOS

- Install Rust. No other libraries are needed.
- Libraries are kept in `~/Library/Application Support/PatioCNC`.

#### Windows

- Install the [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/) with the "Desktop development with C++" workload (the MSVC linker Rust uses), then Rust (the default MSVC toolchain). No other libraries are needed.
- Libraries are kept in `%APPDATA%\PatioCNC`.
- Release builds produce an `.msi` installer and a portable zip. The installer puts PatioCNC in the Start menu and in *Apps & features*,
  where it can be removed again. The zip is portable: unzip it and run `PatioCNC.exe`. Neither is code-signed, so SmartScreen may warn
  the first time ("More info" → "Run anyway"). Details: [`docs/windows.md`](docs/windows.md).

### Packaging (for maintainers)

- **Linux AppImage:** built by the release workflow (on Ubuntu 22.04, so it runs on any distribution with that glibc or newer); to build it by hand, run `packaging/build-appimage.sh`. It bundles `LICENSE` and `THIRD-PARTY-LICENSES.txt` (regenerate the latter with `cargo about generate --workspace about.hbs`) and needs a glibc as new as the machine that built it.
- **macOS disk image** (universal, Apple silicon and Intel): `packaging/build-dmg.sh` on a Mac.
- **Windows installer** (`.msi`, WiX Toolset v3 `candle`/`light`): `packaging/build-msi.sh` on Windows, with `packaging/windows/patiocnc.wxs` as the definition; the release workflow's `windows-msi` job builds it after the zip, with the Chocolatey package `wixtoolset` pinned at 3.14.1.
- **Windows zip** and the other release files are built by the GitHub Actions workflow in `.github/workflows/release.yml`. To release: bump the version (`Cargo.toml`, `gui/Cargo.toml`, `crates/patio-verify/Cargo.toml`, `Cargo.lock`), give `CHANGELOG.md` a `## <version>` section and the metainfo in `packaging/` a `<release>` entry for it on `main`, then run **Release builds** from the Actions tab (Run workflow, on `main`). It builds the four files (AppImage, macOS dmg, Windows zip, Windows MSI) and puts them on a **draft** release `v<version>` on that commit. The draft links to the installers above a collapsible section from `CHANGELOG.md`. Check the files and the notes, and click **Publish release** on the
releases page: publishing creates the tag. A failed build leaves only a draft to delete.
- [**Tag-first releases**](docs/engineering/releases.md) — After the same version updates, push `vX.Y.Z` from the prepared commit instead of running the workflow manually. This stages a private draft marked as a prerelease. Wait for all builds and verify the four downloads before publishing the preview. To promote it, edit the same release, clear the prerelease flag and mark it latest. Publishing and promotion refresh Pages from the default branch. If a tag build fails, inspect and remove any incomplete draft before rerunning all jobs. Keep safety and compatibility notices above `<!-- release-details -->` in the changelog.
- **Flatpak:** the [Flatpak workflow](.github/workflows/flatpak.yml) builds and smoke-tests the bundle. For a local
  build and Flathub preparation, see [docs/flatpak.md](docs/flatpak.md).
- The app icon is in `assets/` (`patiocnc.svg`, PNGs from 16 to 512 px, and `patiocnc.ico`, which is embedded in the Windows exe); the `.patio` document icon beside it (`patiocnc-document.ico`, `icons/patiocnc-document-*.png`) is what the installers register for project files. It is also set as the window icon on every platform. All of them, and the banners, favicons, social preview and web fonts in `website/`, are generated from [`assets/brand/`](assets/brand/README.md) by its scripts; never edit them by hand.
- `cargo run --release --example sign` builds a sample sign and times toolpath generation and the 3D replay.
- The example projects are written by programs, so they can be made again: `cargo run --example demo_projects` sets the lettering
  of the screenshot projects (`docs/screenshot-projects/`) in the bundled Inter SemiBold, and `examples/gallery.rs` writes the
  gallery's projects (`website/gallery/`; usage in its first lines).

## Languages

Choose English, Italian, Dutch, German, French or Spanish under File → Preferences → Language. The default follows the system language. The G-code and its comments are always English. To add a language or fix a translation, see [docs/translating.md](docs/translating.md): you edit one file and need no Rust.

## Command line

    cargo run --release --bin patio-gcode -- project.patio [--machine <folder>] [--imperial] [-o out.nc]
    cargo run --release --bin patio-gcode -- --check-post <folder | post.toml | builtin:grbl>
    cargo run --release --bin patio-gcode -- usage bundle.zip… [--csv <folder>] [--actions <file>]

The project's machine decides the post (a built-in, or the machine's own `post.toml`, which the project carries). `--machine`
uses the machine in a folder (`machine.json`, and `post.toml` for a post of its own) instead; `-o` without an extension takes the
post's. `--check-post` lints a post and prints the test program it writes ([docs/posts/authoring.md](docs/posts/authoring.md)).
`usage` reads usage bundles people sent and prints the standard reports ([docs/engineering/usage-reports.md](docs/engineering/usage-reports.md)).

---

# patiocnc-core

The workspace has three crates: **`patiocnc-core`** (the repository root, `src/`), the calculation core described below, which has
no GUI dependency and also builds the command-line tool; **`patio-verify`** (`crates/patio-verify/`), the dependency-free neutral
side of the independent G-code checks (the IR, the move record, motion timing); and **`patiocnc-gui`** (`gui/`), the desktop app,
built with egui/eframe (OpenGL).

The calculation core of PatioCNC, in Rust: project model, geometry and G-code generation.
It turns a project into a program of events (the IR) that the machine's post processor writes as G-code; its output is pinned by
golden files and read back by an independent G-code verifier. How the parts fit: [architecture](docs/architecture/README.md).

## What's in it

| File | Purpose |
|---|---|
| `src/model.rs` | Data model (serde). Reads and writes the project files (`"app": "patio-cnc"`). |
| `src/clip.rs` | Polygon geometry on `i_overlay` (pure Rust): even-odd union, booleans, round-join offset, thinning, area. |
| `src/toolpath/` | Profile (outside / inside / on line), pocket, V-carve, drill, bore, inlay pocket and plug, 3D relief, rest machining, tabs, ramping, tool shapes, tool changes, units, work zero / Z zero, time estimate. |
| `src/svg.rs` | SVG import into closed and open shapes. |
| `src/bitmap.rs` | Bitmap import: threshold, trace outlines and holes into closed shapes. |
| `src/dxf.rs` | ASCII DXF import (lines, arcs, circles, polylines, splines, blocks). |
| `src/relief.rs` | 3D relief: height field from images and STL / OBJ models, roughing, finishing and detail passes. |
| `src/reliefshapes.rs` | Relief from shapes: closed shapes to a height map (flat, rounded, dome, slope profiles; holes by nesting). |
| `src/grblsettings.rs` | Reads a Grbl `$$` dump into a machine profile. |
| `src/sim.rs` | Height-field material-removal simulation used by the 3D preview. |
| `crates/patio-verify/src/program.rs`, `src/post/` | The IR (`Program`, `Event`, re-exported as `patiocnc_core::program`) and the post processors: the engine, the package format, the five built-ins. |
| `src/machines/`, `src/toolnum.rs` | Machine folders and `.patiomachine`; tool numbers and length offsets from the rack. |
| `crates/patio-verify/src/{verify,crosscheck,replay}.rs` | The independent read-back of the written G-code, the motion cross-check and the 3D replay (core's `src/verify.rs`, `src/crosscheck.rs`, `src/replay.rs` are facades that add the app's language and the project). |
| `src/bin/patio-gcode.rs` | Command line: `patio-gcode project.patio [--machine <folder>] [--imperial] [-o out.nc]`, `patio-gcode --check-post <post>` |
| `src/i18n.rs`, `locales/` | The interface in other languages: texts go through `tr(...)`, translations are `locales/<code>.json`. See [docs/translating.md](docs/translating.md). |
| `tests/golden.rs` | Golden tests: snapshots of the generator's own output, and the matrix of every built-in post (`tests/golden/`). |
| `tests/data/` | The test projects, nine with their reference G-code and time estimate. |

Also in the core: SVG, DXF and PDF import (`src/svg.rs`, `src/dxf.rs`, `src/imports/pdf.rs`), shape helpers (`src/shapes/`), tool and machine libraries (`src/toollib.rs`, `src/machines/`) and the height-field simulation behind the 3D preview (`src/sim.rs`).

## Build and test

Needs Rust 1.95 or newer.

    cargo test
    cargo run --release --bin patio-gcode -- tests/data/tabs.project.json -o tabs.nc

If `cargo` fails with "Permission denied" running a build script, your project folder is on a
no-exec mount. Build elsewhere: `CARGO_TARGET_DIR=/tmp/patio-target cargo test`.

## Golden tests

Each snapshot scenario in `tests/data` has `NAME.project.json` (a saved project), `NAME.snapshot.nc` (the reviewed
G-code) and `NAME.snapshot.json` (units, time estimate). The test regenerates the G-code and compares it with the
snapshot: same lines, coordinates within 0.0011 mm.

The [post matrix](tests/golden/README.md) is byte-exact. Use `UPDATE_SNAPSHOTS=1` for scenario snapshots or `UPDATE_GOLDEN=1` for the matrix only for an intentional output change. Review every line of `git diff -- tests/data tests/golden` and justify every change in the commit. See [verification policy](docs/engineering/testing-and-performance.md).


## Notes

- Lengths are millimetres, feeds are mm/min, loop points are integers in 1/1000 mm.
- G-code numbers are formatted to match the reference output exactly (fixed decimals, shortest form for integers).
- Repeated offsets (pocket rings, V-carve rings) offset the previous ring by one step instead of offsetting the original
  shape by a growing distance.

## Trademarks and bit data

Amana Tool, Bosch, CMT, Diablo, Freud and Whiteside are trademarks of their owners. PatioCNC is not affiliated with or endorsed by
them; the names are used only to say which bits the ready-made library entries match. The libraries hold part numbers and dimensions
taken from the makers' published catalogs, booklets and web pages. The feeds, speeds and notes are the author's own conservative
starting values, not the makers' recommendations. If you are a rights holder and want a library or a bit removed or corrected,
open an issue in [this repository](https://github.com/JelmerV/PatioCNC/issues).

## Project origins

PatioCNC began as a fork of PutiaCNC by tonyrh ([github.com/tonyrh/putiacnc](https://github.com/tonyrh/putiacnc)) and has
since become a project of its own. Compared with upstream PutiaCNC it adds:

- **A post processor per machine.** Each machine picks the post that writes its G-code: one of the built-ins (GRBL, grblHAL, FluidNC,
  Mach3 / LinuxCNC, Marlin) or a post package of its own (`post.toml`: capabilities, number formats, words and a template per event;
  see [docs/posts/authoring.md](docs/posts/authoring.md)). A post's settings (line numbers, arcs, your start and end code, and any the
  post declares) are set per machine, and **Test post** shows the program the post writes and what it found.
- **A tool rack.** A machine with a tool changer has a rack: which tool sits in which slot (`T`) and its length offset register
  (`H`). The program writes them, and the export checks them (a slot used twice, a tool not in the rack, a tool change without its
  offset) before anything is saved.
- **The TX-35 tool changer** as a ready machine folder (`examples/machines/tx35/`), compared line by line with the G-code its VCarve
  post writes, with safe tool changes (`M5` before `M06`, the first move after a change across, then down).
- **Machines as files.** A machine is a folder (`machine.json`, and `post.toml` for a post of its own); `.patiomachine` exports and
  imports one, with a preview of what it holds before it is imported.
- **Stronger export checks.** The G-code is read back independently of the generator and the post: the moves must be the program's
  (the motion cross-check), and a tool changer's program must change tools safely.
- **The command line.** `patio-gcode` writes a project with its machine's post, with `--machine <folder>` to use another machine and
  `--check-post` to lint a post (see [Command line](#command-line)).
- The G-code tab and the 3D preview point at the same step: click a line, the preview goes there.

PatioCNC opens PutiaCNC's projects and, on its first start, copies PutiaCNC's setup (see [Build from source](#build-from-source)).
Matching upstream's behaviour or file formats is not a goal; the project's history is in [Git history](docs/README.md#history).

## License

PatioCNC is free software, released under the GNU General Public License v3.0 or later. See `LICENSE`. This fork builds on the work
of tonyrh and the upstream PutiaCNC ([github.com/tonyrh/putiacnc](https://github.com/tonyrh/putiacnc)).
