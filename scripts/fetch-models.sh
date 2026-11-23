#!/bin/bash
# Downloads the saola models and makes sure that each SHA-256 value is correct.
#
# usage: scripts/fetch-models.sh [--dry-run] [ID ...]
#
# With no ID, the script downloads all models in models/MANIFEST.tsv.
# Files go to $SAOLA_MODELS (default ~/.local/share/saola/models).
# A file that is already there with the correct SHA-256 value is skipped.
set -euo pipefail
cd "$(dirname "$0")/.."
REPO=${SAOLA_REPO:-tonywonguf/saola}
TAG=${SAOLA_MODELS_TAG:-models-v1}
DEST=${SAOLA_MODELS:-$HOME/.local/share/saola/models}
DRY=0
want=()
for a in "$@"; do
  case "$a" in
    --dry-run) DRY=1 ;;
    -h | --help)
      sed -n '2,8p' "$0"
      exit 0
      ;;
    *) want+=("$a") ;;
  esac
done

sha_ok() { [ -f "$1" ] && [ "$(sha256sum "$1" | cut -d' ' -f1)" = "$2" ]; }

download() { # file url_upstream
  local f=$1 up=$2 tmp="$DEST/.$1.part"
  if command -v gh >/dev/null && gh release download "$TAG" --repo "$REPO" \
    --pattern "$f" --output "$tmp" --clobber 2>/dev/null; then
    :
  elif curl -fsSL -o "$tmp" "https://github.com/$REPO/releases/download/$TAG/$f"; then
    :
  elif [ "$up" != "-" ] && curl -fsSL -o "$tmp" "$up"; then
    echo "  release not available, used the upstream file"
  else
    rm -f "$tmp"
    echo "  could not download $f" >&2
    return 1
  fi
  mv "$tmp" "$DEST/$f"
}

mkdir -p "$DEST"
fail=0
while IFS=$'\t' read -r id file sha bytes license upstream; do
  case "$id" in '#'* | '') continue ;; esac
  if [ ${#want[@]} -gt 0 ] && ! printf "%s\n" "${want[@]}" | grep -qxF "$id"; then continue; fi
  echo "== $id ($file, $((bytes / 1000000)) MB, $license)"
  if sha_ok "$DEST/$file" "$sha"; then
    echo "  already there"
  elif [ "$DRY" = 1 ]; then
    echo "  would download to $DEST/$file"
  else
    download "$file" "$upstream" || {
      fail=1
      continue
    }
    if sha_ok "$DEST/$file" "$sha"; then
      echo "  SHA-256 is correct"
    else
      rm -f "$DEST/$file"
      echo "  SHA-256 is not correct. The file is erased." >&2
      fail=1
      continue
    fi
  fi
  case "$file" in
    *.tar.gz) [ "$DRY" = 1 ] || tar -xzf "$DEST/$file" -C "$DEST" ;;
  esac
done <models/MANIFEST.tsv
[ "$DRY" = 1 ] || cp -r models/licenses "$DEST/"
exit $fail
