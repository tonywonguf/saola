#!/usr/bin/env bash
# Count how often Handy's custom-word correction put a custom word into the text where the
# speech model heard something else. Compares Handy's raw text (history.db) with the model's own
# decode (transcribe.cpp research/out/<file>/full.out).
set -uo pipefail
out="$HOME/github/transcribe.cpp/research/out"
words="Claude Anthropic herdr tmux Ghostty Taskhive Taskwarrior Neovim LazyVim Parakeet HandyGlow"
while IFS=$'\t' read -r f raw _; do
  d="$out/${f%.wav}"
  [ -s "$d/full.out" ] || continue
  model=$(sed -n 's/^text: //p' "$d/full.out")
  for w in $words; do
    lw=${w,,}
    nh=$(grep -o -i -w "$w" <<<"$raw" | wc -l)
    nm=$(grep -o -i -w "$w" <<<"$model" | wc -l)
    [ "$nh" -gt "$nm" ] && printf '%s\t%s\t%s\n' "$lw" "$((nh - nm))" "$f"
  done
done < "$out/all.tsv" | awk -F'\t' '{ n[$1] += $2; c[$1]++ } END { for (w in n) printf "%-12s %3d insertions in %3d recordings\n", w, n[w], c[w] }' | sort -k2 -rn
echo "recordings checked: $(wc -l < "$out/all.tsv")"
