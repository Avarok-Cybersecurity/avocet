#!/bin/sh
# seed.sh <target>: the seeds, and every input that ever found a bug, as the target's first inputs.
set -eu
target="${1:?usage: seed.sh <target>}"
cd "$(dirname "$0")"
mkdir -p "corpus/$target"
for from in "seeds/$target" "regressions/$target"; do
  [ -d "$from" ] || continue
  find "$from" -type f -size -256k | while IFS= read -r file; do
    cp "$file" "corpus/$target/$(printf '%s' "$file" | tr -c 'A-Za-z0-9._-' '_')"
  done
done
echo "$target: $(find "corpus/$target" -type f | wc -l | tr -d ' ') inputs"
