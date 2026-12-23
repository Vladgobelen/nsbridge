#!/bin/sh
cd "$(dirname "$0")" || exit 1
OUT="nspanel_dump.txt"
rm -f "$OUT"

find Cargo.toml build.sh src -type f | sort | while IFS= read -r f; do
  printf "=== FILE: %s ===\n\`\`\`\n" "$f" >> "$OUT"
  cat "$f" >> "$OUT"
  printf "\n\`\`\`\n\n" >> "$OUT"
done
