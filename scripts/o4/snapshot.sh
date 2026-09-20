#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -ne 1 ]; then
  printf 'usage: %s <output-file>\n' "$0" >&2
  exit 64
fi

output=$1
mkdir -p "$(dirname "$output")"
tmp_output=$(mktemp "${output}.tmp.XXXXXX")
trap 'rm -f "$tmp_output"' EXIT

default_paths="$HOME/.dsh:$HOME/Library/Application Support/io.github.hairyf.deepseek-harness-desktop:$HOME/.dsh.dev"
paths=${O4_SNAPSHOT_PATHS:-$default_paths}

IFS=: read -r -a roots <<<"$paths"
for root in "${roots[@]}"; do
  if [ ! -e "$root" ] && [ ! -L "$root" ]; then
    printf '%s MISSING\n' "$root" >>"$tmp_output"
    continue
  fi
  find "$root" -exec stat -f '%m %z %HT %N' {} + | LC_ALL=C sort >>"$tmp_output"
done

mv "$tmp_output" "$output"
trap - EXIT
