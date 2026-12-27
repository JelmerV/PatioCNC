#!/usr/bin/env bash
# Regenerate WiX v3's two 96 dpi bitmaps from the first-launch artwork.
# Run from the repository root with ImageMagick 6. The right side stays clear for live dialog text.
set -euo pipefail
out=packaging/windows
mark=assets/icons/patiocnc-mark-mask-256.png
convert -size 493x312 xc:white -fill '#205c4e' -draw 'rectangle 0,0 161,311' \
    \( "$mark" -resize x62 -channel RGB -fill white -colorize 100 +channel \) -geometry +24+34 -composite \
    -fill '#45b892' -draw 'polygon 57,34 76,34 76,53' \
    -fill white -draw 'roundrectangle 10,161 151,251 5,5' \
    \( assets/brand/name-plate.png -resize 136x86 \) -geometry +13+165 -composite \
    -alpha off -type TrueColor -depth 8 -strip "BMP3:$out/dialog.bmp"
convert -size 493x58 xc:white \
    \( "$mark" -resize x36 -channel RGB -fill '#205c4e' -colorize 100 +channel \) -geometry +446+11 -composite \
    -fill '#45b892' -draw 'polygon 466,11 476,11 476,21' \
    -alpha off -type TrueColor -depth 8 -strip "BMP3:$out/banner.bmp"
