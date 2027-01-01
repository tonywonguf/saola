#!/bin/bash
# Tests switch-on.sh and switch-off.sh in a temporary home folder. Fakes of pkill, systemctl,
# setsid and sleep come first on PATH, so the test never touches the real Handy or its service.
set -u
here=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/fake" "$T/nojq" "$T/home/.local/share/com.pais.handy"
for c in pkill systemctl setsid sleep; do
  printf '#!/bin/bash\necho "%s $*" >>"%s/calls"\n' "$c" "$T" >"$T/fake/$c"
done
chmod +x "$T/fake/"*
for c in cat cp mv rm; do ln -s "$(command -v $c)" "$T/nojq/$c"; done
S=$T/home/.local/share/com.pais.handy/settings_store.json
B=$S.bak-handy-guard
failures=0
tools=$PATH

setup() {
  rm -f "$S" "$B"
  echo '{"settings":{"custom_words":["Foo"],"post_process_providers":[{"id":"custom","base_url":"http://localhost:11434/v1"}]}}' >"$S"
  chmod 600 "$S"
}
edit() { jq "$1" "$S" >"$T/edit" && cat "$T/edit" >"$S"; }
switch() {
  : >"$T/calls"
  HOME=$T/home PATH=$T/fake:$tools /bin/bash "$here/switch-$1.sh" >"$T/out" 2>&1
  echo $?
}
state() { jq -r '.settings | "\(.custom_words | join(",")) \(.post_process_providers[0].base_url)"' "$1"; }
check() {
  if [ "$2" = "$3" ]; then echo "ok   $1"; else
    echo "FAIL $1: expected '$3', got '$2'"
    failures=$((failures + 1))
  fi
}
on=" http://127.0.0.1:11436/v1"
before="Foo http://localhost:11434/v1"

echo "== the first run"
setup
check "exit code" "$(switch on)" "0"
check "settings" "$(state "$S")" "$on"
check "backup" "$(state "$B")" "$before"
check "private files stay private" "$(stat -c %a "$S" "$B" | tr '\n' ' ')" "600 600 "

echo "== a second run keeps the backup, switch-off.sh restores it"
edit '.settings.post_process_providers[0].base_url = "http://localhost:11436/v1"'
check "exit code" "$(switch on)" "0"
check "the address of an older version is corrected" "$(state "$S")" "$on"
check "backup" "$(state "$B")" "$before"
edit '.settings.custom_words = ["New"]'
check "exit code" "$(switch on)" "0"
check "a word that is added later stays" "$(state "$S")" "New$on"
check "exit code of switch-off.sh" "$(switch off)" "0"
check "settings after switch-off.sh" "$(state "$S")" "$before"

echo "== after switch-off.sh, a new run makes a new backup"
edit '.settings.custom_words += ["Bar"]'
check "exit code" "$(switch on)" "0"
check "backup" "$(state "$B")" "Foo,Bar http://localhost:11434/v1"

echo "== an error keeps the backup and does not stop Handy"
for why in "no settings" "broken settings" "no jq"; do
  setup
  cp "$S" "$B"
  case $why in
    "no settings") rm "$S" ;;
    "broken settings") echo '{broken' >"$S" ;;
    "no jq") tools=$T/nojq ;;
  esac
  check "$why: exit code" "$(switch on)" "1"
  check "$why: backup" "$(state "$B")" "$before"
  check "$why: calls" "$(cat "$T/calls")" ""
  tools=$PATH
done

echo
[ "$failures" -eq 0 ] && echo "all tests passed" || echo "$failures test(s) failed"
exit "$failures"
