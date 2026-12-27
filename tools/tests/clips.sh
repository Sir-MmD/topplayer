#!/bin/bash
# Make the clips that the window tests use. Usage: clips.sh FOLDER
set -eu
cd "$1"
make() { local out=$1; shift; [ -s "$out" ] || ffmpeg -nostdin -v error -y "$@" "$out"; }
ten='-pix_fmt yuv420p10le -c:v libx265 -preset fast -x265-params log-level=error:crf=6'
pq='setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc:range=tv'
hlg='setparams=color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc:range=tv'
make "Plain.mkv" -f lavfi -i "testsrc2=s=1280x720:r=30:d=20" -f lavfi -i "sine=d=20" -c:v libx264 -c:a aac
# Eight gray bars. Their PQ values stand for 0, 1, 10, 50, 203, 600, 1000 and 4000 nits.
make "HDR bars.mkv" -f lavfi -i "nullsrc=s=1280x720:r=24:d=20,format=yuv420p10le,geq=lum='st(0,floor(X/160));if(eq(ld(0),0),64,if(eq(ld(0),1),195,if(eq(ld(0),2),328,if(eq(ld(0),3),450,if(eq(ld(0),4),573,if(eq(ld(0),5),673,if(eq(ld(0),6),723,855)))))))':cb=512:cr=512,$pq" $ten
make "HDR 180 LR.mkv" -f lavfi -i "testsrc2=s=1920x960:r=30:d=20,format=yuv420p10le,$pq" $ten
make "HLG.mkv" -f lavfi -i "testsrc2=s=1280x720:r=30:d=20,format=yuv420p10le,$hlg" $ten
