# ARM64 (Raspberry Pi)

This page records what is known about running PatioCNC on a 64-bit Raspberry Pi, what was actually tried, and what a
maintainer would have to do to ship a build. Nothing has been run on a Raspberry Pi: no ARM64 binary has been produced,
installed or tested. The open item in [product follow-ups](plans/product.md) ("Raspberry Pi / ARM64 Linux") stays open.

## What ARM64 Linux means here

A 64-bit Raspberry Pi OS on a Pi 4 or a Pi 5. Raspberry Pi OS is Debian-based and comes in 64-bit and 32-bit images; the
64-bit one is the one meant here. Pi 3 and 32-bit armv7 (Pi 2, Zero, the original Pi) are borderline: they have the
software, but less memory and a much slower processor, and nothing here was checked against them.

Two parts of the program could plausibly run there:

- the `patiocnc_core` crate and the `patio-gcode` command-line tool: no windowing, no graphics stack, only files in and
  G-code out;
- the egui desktop app (`gui/`, binary `patiocnc`): the same core plus a window, which brings OpenGL, X11 or Wayland and
  fonts with it.

## What was tried

| Command | Result |
|---|---|
| `cargo check -p patiocnc-core --target aarch64-unknown-linux-gnu` | passes: the core crate type-checks for ARM64 |
| `cargo check -p patiocnc-gui --target aarch64-unknown-linux-gnu` | fails in the `openssl-sys` build script (openssl-sys 0.9.117): `pkg-config` finds the host's OpenSSL, and this container has no aarch64 OpenSSL headers |
| `cargo build -p patiocnc-core --bin patio-gcode --target aarch64-unknown-linux-gnu` | fails at the link step: no `aarch64-linux-gnu` cross toolchain and no target sysroot in this container, and no root access to install one |

What that means: the core crate type-checks for `aarch64-unknown-linux-gnu`, so it holds no architecture-specific code
and a native build on a Pi should work. The GUI does not get that far: the build stops in `openssl-sys`, before any GUI
code is compiled, because the OpenSSL development files for the target are missing. Linking was not possible here at all:
without a cross toolchain and a target sysroot, `rust-lld` cannot find `-lc`, `-lrt`, `-lpthread`, `-lm` or `-ldl`. So
no ARM64 binary was produced, and none was run.

## What the desktop app needs on a Pi

- OpenGL 3.3 or OpenGL ES 3: eframe is built with the `glow` renderer (`eframe` 0.38, features `glow`, `x11`,
  `wayland`). Mesa's V3D driver on the Pi 4 and Pi 5 provides GLES 3.1.
- X11 or Wayland, with the XKBcommon libraries, because both windowing features are enabled; the app also uses `x11rb`
  and `wayland-client` directly.
- fontconfig, for `fontdb` and the default fonts.
- the OpenSSL development files for the target, for `native-tls` (pulled in by `ureq`); this is what stopped the GUI
  check above. `Cargo.lock` contains `openssl`, `openssl-sys` and `openssl-probe`.
- the usual build tools of a 64-bit Raspberry Pi OS: a C compiler and `pkg-config`.

Performance is a caveat, not a measurement: a Pi 4 or a Pi 5 may be slow with big toolpaths, and the 3D preview (which
renders the toolpath in OpenGL) is the part most likely to struggle. Nothing here was timed.

## The options

### Build on a real Pi

`cargo build --release -p patiocnc-gui` on a Pi with a 64-bit OS, using the Pi's own OpenSSL and Mesa packages. It needs
nothing but the Pi and the sources. It would prove that the app builds and runs there, and give the first real
performance figures. It proves nothing about anyone else's Pi, and it does not produce an artefact for other people.

### Cross-build for `aarch64-unknown-linux-gnu` in CI

It needs a cross toolchain (`aarch64-linux-gnu-gcc` and the matching `libc`) and the target's OpenSSL headers in the
image, or a container built for it. On top of that the release workflow would need a Linux-ARM job: `.github/workflows/release.yml`
today builds the AppImage on Ubuntu 22.04, the dmg on a Mac and the zip/MSI on `windows-latest`, and has no Linux-ARM job.
That workflow is `workflow_dispatch`-only and belongs to the testing and CI sprint, so the job is not added here. It would
prove that an ARM64 binary can be produced reproducibly. It would not prove that it runs well on a Pi, nor that its
OpenGL and font stack are right.

### Ship the command-line side first

The `patio-gcode` CLI and the core crate are the part that already type-checks for ARM64. This route needs only a Rust
toolchain, no graphics stack and no OpenSSL of its own beyond the target's, so it is the cheapest thing to get onto a Pi.
It would prove that projects open and G-code is written on ARM64. It would not give anyone the window, the 2D/3D canvas
or the preview.

## What is still unknown

- The app's speed on a Pi 4 and on a Pi 5 with a real project.
- Whether the 3D preview is usable at all on a Pi.
- How the OpenSSL dependency should be packaged for the target: a system OpenSSL for the target architecture, or a
  vendored build.
- Whether the release artefact should be a `.deb`, an AppImage or a plain binary for ARM64.
- Whether Pi 3 and 32-bit armv7 are worth supporting.

Each of these is unknown, not assumed.

## Sources

- [Raspberry Pi documentation: the operating system](https://github.com/raspberrypi/documentation/blob/master/documentation/asciidoc/computers/os/rpi-os-introduction.adoc):
  Raspberry Pi OS is Debian-based, and is available in 64-bit and 32-bit versions for the models named above.
- [Raspberry Pi documentation: the Raspberry Pi models](https://github.com/raspberrypi/documentation/blob/master/documentation/asciidoc/computers/raspberry-pi.adoc):
  the model line-up, from the original Pi to the Pi 5.
- [Rust platform support](https://doc.rust-lang.org/nightly/rustc/platform-support.html): `aarch64-unknown-linux-gnu` is a
  tier 2 target with host tools.
- [`aarch64-unknown-linux-gnu` target notes](https://doc.rust-lang.org/nightly/rustc/platform-support/aarch64-unknown-linux-gnu.html):
  the target's requirements and notes.
- [Mesa: V3D](https://docs.mesa3d.org/drivers/v3d.html): the GLES 3.1 driver on the Pi 4 and Pi 5, with VC4 handling
  the display.
- [`egui_glow`'s shader version selection](https://github.com/emilk/egui/blob/0.38.0/crates/egui_glow/src/shader_version.rs):
  the renderer asks for desktop GL or GLES from the driver's GLSL version string.
- [`openssl-sys` documentation](https://docs.rs/openssl-sys/0.9.117/openssl_sys/): what the build script needs from
  `pkg-config` and the system OpenSSL.
- [rustup: cross-compilation](https://rust-lang.github.io/rustup/cross-compilation.html): the target and linker
  requirements for building for another architecture.
- [Debian `libssl-dev` for arm64](https://packages.debian.org/bookworm/arm64/libssl-dev/): the OpenSSL development
  package Raspberry Pi OS (Debian-based) provides for the target.

The raspberrypi.com documentation pages return 403 to `curl` (the site refuses scripted requests), so the same documents
are cited from their source repository on GitHub, which returns 200.

## Not verified

- No Raspberry Pi was involved: nothing was built, installed or run on ARM64 hardware.
- No ARM64 binary was produced: the link step never succeeded, for want of a cross toolchain and a target sysroot.
- The GUI was never compiled for ARM64: the `openssl-sys` check stopped the build first.
- Every performance statement is an expectation, not a measurement.
