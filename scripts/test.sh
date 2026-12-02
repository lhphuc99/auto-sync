#!/usr/bin/env bash
# Run tests by file (PPM passes the task's test files) or the whole suite.
#   crates/<crate>/tests/<name>.rs  -> cargo test -p <crate> --test <name>
#   ui/<path>.test.ts               -> (cd ui && bun test <path>)
set -uo pipefail
cd "$(dirname "$0")/.."
status=0

run() { echo "+ $*"; "$@" || status=1; }

if [ "$#" -eq 0 ]; then
  run cargo test --workspace --quiet
  if [ -f ui/package.json ] && [ -n "$(find ui/src -name '*.test.ts*' 2>/dev/null | head -1)" ]; then
    (cd ui && { [ -d node_modules ] || bun install --silent; } && echo "+ bun test" && bun test) || status=1
  fi
  exit $status
fi

for f in "$@"; do
  case "$f" in
    crates/*/tests/*.rs)
      crate=$(echo "$f" | cut -d/ -f2)
      name=$(basename "$f" .rs)
      run cargo test --quiet -p "$crate" --test "$name"
      ;;
    ui/*.test.ts|ui/*.test.tsx)
      rel=$(echo "$f" | sed 's|^ui/||')
      (cd ui && { [ -d node_modules ] || bun install --silent; } && echo "+ bun test ./$rel" && bun test "./$rel") || status=1
      ;;
    *)
      echo "test.sh: don't know how to run $f" >&2
      status=1
      ;;
  esac
done
exit $status
