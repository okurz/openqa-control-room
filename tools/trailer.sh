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

ffmpeg -y -hide_banner -loglevel error \
	-i data/video/control-room-trailer.mp4 \
	-vf "fps=1/6,scale=480:270,tile=4x3:padding=4:margin=4" \
	-frames:v 1 \
	"$frames_dir/contact_sheet.png"

for spec in "ignition:4" "fires:17" "states:59.5"; do
	name="${spec%%:*}"
	timestamp="${spec##*:}"
	ffmpeg -y -hide_banner -loglevel error \
		-ss "$timestamp" \
		-i data/video/control-room-trailer.mp4 \
		-frames:v 1 \
		"$frames_dir/room_${name}_${timestamp}s.png"
done

rm -rf "$rec_dir"
ls -lh data/video/control-room-trailer.mp4 "$frames_dir"
