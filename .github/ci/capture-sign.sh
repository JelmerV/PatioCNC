#!/usr/bin/env bash
set -euo pipefail

if [[ $RUNNER_OS == Linux && ${CI_SIGN_XVFB:-} != 1 ]]; then
  export CI_SIGN_XVFB=1 LIBGL_ALWAYS_SOFTWARE=1 WINIT_UNIX_BACKEND=x11
  unset WAYLAND_DISPLAY XDG_SESSION_TYPE
  exec xvfb-run -a -s '-screen 0 1920x1080x24 -nolisten tcp' bash "$0" "$@"
fi

case "$1" in
  2d)
    project="$PWD/docs/screenshot-projects/sign-mm.project.json"
    export PATIOCNC_THEME=dark PATIOCNC_STEP=operations PATIOCNC_OP=3
    ;;
  3d)
    project="$PWD/docs/screenshot-projects/sign-in.project.json"
    export PATIOCNC_THEME=light PATIOCNC_OP=1 PATIOCNC_STEP=export PATIOCNC_PLAY=1.0 PATIOCNC_FRACTIONS=1
    ;;
  *)
    printf 'Unknown sign capture: %s\n' "$1" >&2
    exit 2
    ;;
esac

bin=target/release/patiocnc
platform=macos
if [[ $RUNNER_OS == Linux ]]; then platform=linux; fi
out="shots/$platform-$1.png"
log="shots/log-$platform-$1.png.txt"
export PATIOCNC_WIN=1876x1077 PATIOCNC_HIDE=machine,toolpaths PATIOCNC_SKIP_SETUP=1
export PATIOCNC_CONFIG_DIR
PATIOCNC_CONFIG_DIR=$(mktemp -d)
# The update status would appear in the picture.
printf '%s\n' '{"update_check": false}' > "$PATIOCNC_CONFIG_DIR/settings.json"
cleanup() {
  if [[ -n ${pid:-} ]]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  fi
  rm -rf "$PATIOCNC_CONFIG_DIR"
}
trap cleanup EXIT

fail() {
  printf '::error::%s\n' "$1" >&2
  cat "$log" >&2
  rm -f "$out"
  exit 1
}

rm -f "$out"
"$bin" "$project" > "$log" 2>&1 &
pid=$!
sleep 20
kill -0 "$pid" 2>/dev/null || fail "PatioCNC exited before the $1 capture"

if [[ $RUNNER_OS == Linux ]]; then
  import -window root "$out" || fail "Could not capture $1"
  if [[ $(convert "$out" -format %k info:) -le 1 ]]; then
    fail "The $1 picture is a single colour"
  fi
else
  screencapture -x "$out" || fail "Could not capture $1"
fi
[[ -s $out ]] || fail "The $1 capture produced no picture"
