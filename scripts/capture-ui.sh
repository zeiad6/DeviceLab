#!/usr/bin/env bash
# Capture the operator console from a running `devicelab serve`.
#
# Usage:
#   devicelab serve --db /tmp/opencode/console/lab.db \
#                   --reports /tmp/opencode/console/reports &
#   scripts/capture-ui.sh
#
# Every file is a real screenshot of the served page against a real database;
# there are no mock-ups. Requires Chromium (set CHROME to override).
#
# `--force-prefers-reduced-motion` matters: the page's entrance animation is
# driven by real time, not virtual time, so a screenshot catches it at ~10%
# opacity and the whole page looks washed out. The reduced-motion media query
# is a real code path (it also makes the counters jump to their final value),
# so the captures show what a reduced-motion user actually sees.
# `--run-all-compositor-stages-before-draw` keeps the capture off the first frame.
set -euo pipefail

BASE="${BASE:-http://127.0.0.1:7717}"
OUT="${OUT:-docs/assets/screenshots}"
CHROME="${CHROME:-/usr/local/bin/chromium}"
SIZE="${SIZE:-1440,940}"

command -v "$CHROME" >/dev/null 2>&1 || { echo "chromium not found: $CHROME" >&2; exit 1; }
mkdir -p "$OUT"

capture() {
  local name="$1" url="$2"
  local target="$OUT/$name.png"
  rm -f "$target"
  "$CHROME" \
    --headless=new --no-sandbox --disable-gpu --hide-scrollbars \
    --run-all-compositor-stages-before-draw --force-prefers-reduced-motion \
    --force-device-scale-factor=1 --window-size="$SIZE" \
    --virtual-time-budget=12000 \
    --screenshot="$target" "$url" >/dev/null 2>&1
  local bytes
  bytes=$(stat -c %s "$target" 2>/dev/null || echo 0)
  if [ "$bytes" -lt 12000 ]; then
    echo "FAILED $name: only ${bytes} bytes" >&2
    exit 1
  fi
  echo "captured $name.png (${bytes} bytes)"
}

capture dashboard-dark      "$BASE/?theme=dark#/overview"
capture dashboard-light     "$BASE/?theme=light#/overview"
capture reports-dark        "$BASE/?theme=dark#/reports"
capture catalogue-dark      "$BASE/?theme=dark#/catalogue"
capture benchmarks-dark     "$BASE/?theme=dark#/benchmarks"
capture languages-dark      "$BASE/?theme=dark#/languages"
capture about-dark          "$BASE/?theme=dark#/about"
capture diagnostic-dark     "$BASE/?theme=dark#/diagnostic"
capture dashboard-arabic    "$BASE/?theme=dark&locale=ar#/overview"
capture catalogue-arabic    "$BASE/?theme=dark&locale=ar#/catalogue"
capture dashboard-french    "$BASE/?theme=light&locale=fr#/overview"
capture dashboard-japanese  "$BASE/?theme=dark&locale=ja#/overview"

echo "done: $OUT"
