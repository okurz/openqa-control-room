#!/bin/sh
set -eu
cd "$(dirname "$0")/.."

cargo build --release -p ocr-game

rec_dir="${TMPDIR:-/tmp}/openqa-control-room-trailer"
rm -rf "$rec_dir"
mkdir -p "$rec_dir" data/video

./target/release/control-room-game \
	--record "$rec_dir" \
	--data ./data \
	--judgments /dev/null \
	--window 1920x1080

ffmpeg -y -hide_banner -loglevel warning \
	-framerate 30 -i "$rec_dir/frame_%06d.ppm" \
	-i "$rec_dir/audio.wav" \
	-c:v libopenh264 -b:v 4M -maxrate 6M -bufsize 8M \
	-pix_fmt yuv420p \
	-c:a aac -b:a 160k -ar 44100 -ac 2 \
	-movflags +faststart -shortest \
	data/video/control-room-trailer.mp4

frames_dir="/tmp/opencode/trailer-frames"
rm -rf "$frames_dir"
mkdir -p "$frames_dir"
index=1
for timestamp in 4 14 26 39 48 55 64 70; do
	ffmpeg -y -hide_banner -loglevel error \
		-ss "$timestamp" \
		-i data/video/control-room-trailer.mp4 \
		-frames:v 1 \
		"$frames_dir/frame_$(printf '%02d' "$index")_${timestamp}s.png"
	index=$((index + 1))
done

rm -rf "$rec_dir"
ls -lh data/video/control-room-trailer.mp4
