#!/usr/bin/env bash
# For one custom word, print what the speech model heard where Handy wrote that word.
# Usage: custom-word-examples.sh WORD
set -uo pipefail
out="$HOME/github/transcribe.cpp/research/out"
w=$1
while IFS=$'\t' read -r f raw _; do
  d="$out/${f%.wav}"
  [ -s "$d/full.out" ] || continue
  grep -q -i -w "$w" <<<"$raw" || continue
  model=$(sed -n 's/^text: //p' "$d/full.out")
  nh=$(grep -o -i -w "$w" <<<"$raw" | wc -l); nm=$(grep -o -i -w "$w" <<<"$model" | wc -l)
  [ "$nh" -gt "$nm" ] || continue
  # Show the words around each place, from both texts.
  grep -o -i -E "(\S+ ){0,3}$w( \S+){0,3}" <<<"$raw" | sed 's/^/  handy: /'
  printf '  model: %s\n\n' "$(cut -c1-220 <<<"$model")"
done < "$out/all.tsv"
