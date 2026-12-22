#!/usr/bin/env bash
# Builds "mockup | Android | PWA" images for the chat states in states.tsv from one Android E2E run.
set -euo pipefail

usage() {
  echo "usage: $0 <run-id> [--out DIR] [--pwa DIR] [--mockup DIR] [--states a,b,c] [--video]" >&2
  exit 2
}
die() { echo "triples: $*" >&2; exit 1; }

here=$(cd "$(dirname "$0")" && pwd)
repo=gnoviawan/troupe
font=/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf
height=1600
label_h=56
gap=24
blank_w=720

[ $# -ge 1 ] || usage
run_id=$1
shift
out=$PWD/chat-triples-$run_id
pwa_dir=/root/mobile-research/chat-audit/pwa
mockup_dirs=("$here/../mockup" /root/termul/_bmad-output/ux-mobile-android/mockup/shots)
only=""
video=0
while [ $# -gt 0 ]; do
  case $1 in
    --out) out=${2:?--out needs a dir}; shift 2 ;;
    --pwa) pwa_dir=${2:?--pwa needs a dir}; shift 2 ;;
    --mockup) mockup_dirs=("${2:?--mockup needs a dir}" "${mockup_dirs[@]}"); shift 2 ;;
    --states) only=${2:?--states needs a list}; shift 2 ;;
    --video) video=1; shift ;;
    *) usage ;;
  esac
done

command -v gh >/dev/null || die "gh is not installed"
command -v ffmpeg >/dev/null || die "ffmpeg is not installed"
[ -f "$font" ] || die "font $font is missing (needed for labels)"

states_tsv=$here/states.tsv
rows=$(awk -F'\t' -v OFS='\t' 'NR > 1 { for (i = 1; i <= 4; i++) if ($i == "") $i = "-"; print }' "$states_tsv")
if [ -n "$only" ]; then
  IFS=, read -ra wanted <<<"$only"
  for s in "${wanted[@]}"; do
    grep -qxF "$s" < <(cut -f1 <<<"$rows") || die "unknown state '$s' (see $states_tsv)"
  done
  rows=$(awk -F'\t' -v list="$only" 'BEGIN { n = split(list, w, ","); for (i = 1; i <= n; i++) keep[w[i]] = 1 } $1 in keep' <<<"$rows")
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/shots" "$tmp/labels" "$out"
out=$(cd "$out" && pwd)

echo "downloading android-e2e-screenshots of run $run_id" >&2
# The merged artifact exists once the run's summary job ran; before that, each shard uploaded its
# own android-e2e-screenshots-shard-<n> with the same layout below shard-<n>/.
if ! gh run download "$run_id" -R "$repo" -n android-e2e-screenshots -D "$tmp/shots" 2>/dev/null; then
  echo "no merged artifact yet; downloading android-e2e-screenshots-shard-*" >&2
  gh run download "$run_id" -R "$repo" -p 'android-e2e-screenshots-shard-*' -D "$tmp/per-shard" ||
    die "could not download android-e2e-screenshots for run $run_id"
  for d in "$tmp"/per-shard/android-e2e-screenshots-shard-*; do
    mv "$d" "$tmp/shots/shard-${d##*-shard-}"
  done
fi

find_android() {
  local hit
  for hit in "$tmp"/shots/shard-*/"$1"; do
    [ -f "$hit" ] && { echo "$hit"; return; }
  done
  return 0
}
find_mockup() {
  local d
  for d in "${mockup_dirs[@]}"; do
    [ -f "$d/$1.png" ] && { (cd "$d" && echo "$PWD/$1.png"); return; }
  done
  return 0
}
find_pwa() {
  [ -f "$pwa_dir/$1" ] && echo "$pwa_dir/$1"
  return 0
}

# Appends one labelled panel to the ffmpeg args and filter graph. A missing source becomes a blank panel.
add_panel() {
  local idx=$1 title=$2 name=$3 path=$4 last=$5 src
  local lf=$tmp/labels/$idx.txt
  if [ "$name" = "-" ]; then
    printf '%s: none' "$title" >"$lf"
  else
    printf '%s: %s' "$title" "$name" >"$lf"
    [ -n "$path" ] || printf ' (missing)' >>"$lf"
  fi
  if [ -n "$path" ]; then
    args+=(-i "$path")
    src="[$idx:v]scale=-2:$height:flags=lanczos"
  else
    args+=(-f lavfi -i "color=c=0x282828:s=${blank_w}x$height:d=1")
    src="[$idx:v]drawtext=fontfile=$font:text='no capture':fontcolor=0xc8c8c8:fontsize=34:x=(w-tw)/2:y=(h-th)/2"
  fi
  local right=$gap
  [ "$last" = 1 ] && right=0
  graph+="$src,format=rgb24,pad=iw+$right:ih+$label_h:0:$label_h:white,drawtext=fontfile=$font:textfile=$lf:fontcolor=black:fontsize=24:x=10:y=16[p$idx];"
}

index=$out/index.tsv
printf 'state\tmockup\tandroid\tpwa\toutput\n' >"$index"
while IFS=$'\t' read -r state mock android pwa; do
  [ -n "$state" ] || continue
  mock_path=""; android_path=""; pwa_path=""
  [ "$mock" = "-" ] || mock_path=$(find_mockup "$mock")
  [ "$android" = "-" ] || android_path=$(find_android "$android")
  [ "$pwa" = "-" ] || pwa_path=$(find_pwa "$pwa")
  args=(); graph=""
  add_panel 0 mockup "$mock" "$mock_path" 0
  add_panel 1 Android "$android" "$android_path" 0
  add_panel 2 PWA "$pwa" "$pwa_path" 1
  graph+="[p0][p1][p2]hstack=inputs=3"
  png=$out/$state.png
  ffmpeg -nostdin -hide_banner -loglevel error -y "${args[@]}" -filter_complex "$graph" -frames:v 1 "$png" ||
    die "ffmpeg failed for $state"
  android_src=none
  [ -z "$android_path" ] || android_src="run $run_id ${android_path#"$tmp"/shots/}"
  printf '%s\t%s\t%s\t%s\t%s\n' "$state" "${mock_path:-none}" "$android_src" "${pwa_path:-none}" "$png" >>"$index"
  echo "$state: $png" >&2
done <<<"$rows"

if [ "$video" = 1 ]; then
  mkdir -p "$tmp/logs"
  echo "downloading android-e2e-logs of run $run_id" >&2
  gh run download "$run_id" -R "$repo" -n android-e2e-logs -D "$tmp/logs" 2>/dev/null ||
    gh run download "$run_id" -R "$repo" -p 'android-e2e-logs-shard-*' -D "$tmp/logs" ||
    die "could not download android-e2e-logs for run $run_id"
  found=0
  # Merged: shard-<n>/chat-states/*.mp4; per shard: the Maestro output under chat-states/maestro/.
  while IFS= read -r mp4; do
    cp "$mp4" "$out/"
    found=1
    echo "video: $out/$(basename "$mp4")" >&2
  done < <(find "$tmp/logs" -path '*chat-states*' -name '*.mp4')
  [ "$found" = 1 ] || echo "no chat-states/*.mp4 in run $run_id" >&2
fi

echo "wrote $index" >&2
