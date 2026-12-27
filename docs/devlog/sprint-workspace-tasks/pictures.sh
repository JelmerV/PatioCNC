#!/bin/bash
# Pictures of every state U4a, U4b and U4c touch: light and dark, 1354x640, text scale 1 and 1.5.
#   pictures.sh BINARY OUTDIR [JOBS]     run from the repository root; one virtual screen per job, from :91 up
# Run it on the merged main before a package and on the package's head: the file names are the same, so the two folders compare.
set -u
bin=$1; out=$2; jobs=${3:-5}
mkdir -p "$out"
D=tests/data
# name|project|seconds|environment
states=$(cat <<S
checks-list|$D/tx35_two_tools.project.json|7|PATIOCNC_SHOW_CHECKS=1 PATIOCNC_STEP=operations PATIOCNC_OP=1
checks-notice-ops|$D/tx35_two_tools.project.json|7|PATIOCNC_STEP=operations PATIOCNC_OP=1
checks-clamp-ops|$D/holder_clamp.json|9|PATIOCNC_STEP=operations PATIOCNC_OP=1
checks-clamp-list|$D/holder_clamp.json|9|PATIOCNC_SHOW_CHECKS=1
checks-none|docs/screenshot-projects/sign-mm.project.json|8|PATIOCNC_SHOW_CHECKS=1
checks-export-review|$D/holder_clamp.json|9|PATIOCNC_SHOW_EXPORT=1
preview-summary|$D/two_ops_toolchange.project.json|7|PATIOCNC_STEP=export PATIOCNC_PLAY=0.5
preview-summary-clamp|$D/holder_clamp.json|9|PATIOCNC_STEP=export PATIOCNC_PLAY=0.24
preview-gcode|$D/two_ops_toolchange.project.json|6|PATIOCNC_TAB_GCODE=1
preview-notes|$D/two_ops_toolchange.project.json|6|PATIOCNC_TAB_NOTES=1
preview-export-window|$D/tx35_two_tools.project.json|7|PATIOCNC_SHOW_EXPORT=1
design|$D/outside_holes.project.json|5|
operations|$D/two_ops_toolchange.project.json|6|PATIOCNC_STEP=operations PATIOCNC_OP=1
tool-offset|$D/outside_holes.project.json|5|PATIOCNC_SHOW_OFFSET=1 PATIOCNC_SELECT=0
tool-corners|$D/outside_holes.project.json|5|PATIOCNC_SHOW_CORNERS=1 PATIOCNC_SELECT=0
tool-combine|$D/outside_holes.project.json|5|PATIOCNC_SHOW_COMBINE=1 PATIOCNC_SELECT=0,1
tool-clean|$D/outside_holes.project.json|5|PATIOCNC_SHOW_CLEAN=1
tool-nest|$D/outside_holes.project.json|5|PATIOCNC_SHOW_NEST=1 PATIOCNC_SELECT_ALL=1
tool-fingers|$D/outside_holes.project.json|5|PATIOCNC_SHOW_FINGERS=1
tool-box|$D/outside_holes.project.json|5|PATIOCNC_SHOW_BOX=dogbone
tool-fitjoints|$D/outside_holes.project.json|5|PATIOCNC_SHOW_FITJOINTS=1 PATIOCNC_SELECT_ALL=1
tool-align|$D/outside_holes.project.json|5|PATIOCNC_SHOW_ALIGN=1 PATIOCNC_SELECT_ALL=1
S
)
one() { # display theme font line
  IFS='|' read -r name project wait env <<<"$4"
  local args=() v
  for v in $env; do args+=(-e "$v"); done
  [ "$3" = 1 ] || args+=(-e PATIOCNC_FONT_SIZE=22)
  SHOT_DISPLAY=":$1" scripts/shot.sh -w 1354x640 -c 0,0,1354,640 -t "$2" -s "$wait" -b "$bin" "${args[@]}" \
    -o "$out/$name-$2-x$3.png" "$project" >/dev/null || echo "FAILED $name $2 x$3"
}
all=$(for theme in light dark; do for font in 1 1.5; do while read -r l; do [ -n "$l" ] && echo "$theme $font $l"; done <<<"$states"; done; done)
for ((j = 0; j < jobs; j++)); do
  awk -v j=$j -v n="$jobs" 'NR % n == j' <<<"$all" | while read -r theme font line; do one $((91 + j)) "$theme" "$font" "$line" </dev/null; done &
done
wait
echo "$(ls "$out" | wc -l) of $(wc -l <<<"$all") pictures in $out"
