#!/usr/bin/env bash
# One-time preparation of a Linux checkout for an agent's edit, build and test loop: the system libraries the app needs,
# cargo-nextest, the crates, and a build of every test target and of the check and Clippy metadata, so the first focused
# command after an edit only rebuilds what changed.
#
#   bash scripts/agent-setup.sh            # from anywhere, or as a cloud environment's setup script (root or a sudo user)
#
#   AGENT_SETUP_SKIP_APT=1      the libraries are installed already, or there is no root/sudo (the build then needs them)
#   AGENT_SETUP_SKIP_NEXTEST=1  do not install cargo-nextest (only the pre-PR `cargo nextest run` needs it)
#   AGENT_SETUP_SKIP_BUILD=1    stop after the libraries, nextest and `cargo fetch`
#
# Safe to run again and after an interruption: packages already installed are not touched, nextest is installed only when
# missing (its release binary when there is one for the machine), and Cargo rebuilds nothing that is up to date (a second
# run on a prepared checkout takes seconds). It uses the build profile in Cargo.toml, the same as CI's, and no flags or
# environment of its own, so what it builds is what the commands in AGENTS.md reuse. Never interactive: apt runs with
# DEBIAN_FRONTEND=noninteractive and -y.
set -euo pipefail
cd "$(dirname "$0")/.."

say() { printf 'agent-setup: %s\n' "$*"; }
die() { printf 'agent-setup: error: %s\n' "$*" >&2; exit 1; }

command -v cargo >/dev/null || die "cargo is not on PATH. Install Rust (https://rustup.rs, 1.95 or newer) and run this again."

# What scripts/shot.sh needs to run the app, on top of the build libraries in .github/ci/install-linux-deps.sh.
extra=(libxkbcommon-x11-0 xvfb imagemagick)
# The packages to look for: the build libraries (read from install-linux-deps.sh, the one list) and the extra ones.
mapfile -t build_pkgs < <(sed -n 's/\\$//; /apt-get install/,/"\$@"/p' .github/ci/install-linux-deps.sh \
  | tr ' ' '\n' | grep -E '^[a-z0-9][a-z0-9.+-]+$' | grep -vE '^(sudo|apt-get|install|no-install-recommends)$')
(( ${#build_pkgs[@]} >= 5 )) || die "could not read the package list from .github/ci/install-linux-deps.sh"

if [[ -n ${AGENT_SETUP_SKIP_APT:-} ]]; then
  say "skipping the system libraries (AGENT_SETUP_SKIP_APT)"
elif ! command -v dpkg-query >/dev/null; then
  say "no dpkg (not Debian/Ubuntu): install the libraries in .github/ci/install-linux-deps.sh yourself"
else
  missing=()
  for p in "${build_pkgs[@]}" "${extra[@]}"; do
    dpkg-query -W -f='${Status}' "$p" 2>/dev/null | grep -q 'install ok installed' || missing+=("$p")
  done
  if (( ${#missing[@]} == 0 )); then
    say "system libraries: all installed"
  else
    say "system libraries missing: ${missing[*]}"
    if [[ $(id -u) -eq 0 ]]; then
      sudo() { "$@"; }   # install-linux-deps.sh calls sudo; as root it is not needed (and often not installed)
      export -f sudo
    elif ! sudo -n true 2>/dev/null; then
      die "installing them needs root or password-less sudo. Install them (sudo bash .github/ci/install-linux-deps.sh ${extra[*]}) or rerun with AGENT_SETUP_SKIP_APT=1."
    fi
    export DEBIAN_FRONTEND=noninteractive
    # An earlier run interrupted during an install leaves dpkg half-configured; finish that first.
    sudo dpkg --configure -a
    bash .github/ci/install-linux-deps.sh "${extra[@]}"
  fi
fi

# The release binary of the newest cargo-nextest, from the project's GitHub releases: seconds instead of the minutes that
# compiling it takes. Fails (and the caller compiles it) on another platform, without curl, or when the download fails.
install_prebuilt_nextest() {
  local triple version bin url tmp
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) triple=x86_64-unknown-linux-gnu ;;
    Linux-aarch64) triple=aarch64-unknown-linux-gnu ;;
    *) return 1 ;;
  esac
  command -v curl >/dev/null || return 1
  version=$(cargo search cargo-nextest --limit 1 2>/dev/null | sed -n 's/^cargo-nextest = "\([0-9][0-9.]*\)".*/\1/p')
  [[ -n $version ]] || return 1
  bin=${CARGO_HOME:-$HOME/.cargo}/bin
  mkdir -p "$bin"
  url=https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-$version/cargo-nextest-$version-$triple.tar.gz
  # Into a temporary folder first: a binary that does not run here (musl, an old glibc) or half a download must not land in
  # Cargo's bin folder, where `cargo install` would then refuse to write over it.
  tmp=$(mktemp -d) || return 1
  if curl -fsSL --retry 2 "$url" | tar -xz -C "$tmp" cargo-nextest && "$tmp/cargo-nextest" nextest --version >/dev/null 2>&1; then
    install -m 755 "$tmp/cargo-nextest" "$bin/cargo-nextest"
    rm -rf "$tmp"
    cargo nextest --version >/dev/null 2>&1
  else
    rm -rf "$tmp"
    return 1
  fi
}

if [[ -n ${AGENT_SETUP_SKIP_NEXTEST:-} ]]; then
  say "skipping cargo-nextest (AGENT_SETUP_SKIP_NEXTEST)"
elif cargo nextest --version >/dev/null 2>&1; then
  say "cargo-nextest: $(cargo nextest --version 2>/dev/null | head -n 1)"
elif install_prebuilt_nextest; then
  say "cargo-nextest: $(cargo nextest --version 2>/dev/null | head -n 1) (prebuilt)"
else
  say "no prebuilt cargo-nextest for this machine: building it (cargo install --locked, a few minutes, once)"
  cargo install cargo-nextest --locked
fi

cargo fetch --locked
if [[ -n ${AGENT_SETUP_SKIP_BUILD:-} ]]; then
  say "skipping the build (AGENT_SETUP_SKIP_BUILD)"
  exit 0
fi
# Every test target of the workspace (the core's library and bins, the integration and i18n binaries, the GUI's tests).
cargo test --workspace --locked --no-run
# cargo check and cargo clippy keep their own metadata: build both, so the first of each after an edit is quick.
cargo check --workspace --locked --quiet
cargo clippy --workspace --all-targets --locked --quiet
say "ready. While editing use the focused commands in AGENTS.md (\"The agent loop\"); before a PR run the full gate once."
