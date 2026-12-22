#!/bin/sh
# Convert every sample ACD with both this crate and hutcheb/acd, and compare
# the L5X byte for byte (ExportDate aside).
#
#   scripts/compare-with-python.sh /path/to/hutcheb-acd-checkout [python]
#
# The Python side needs kaitaistruct, loguru and lxml installed.
set -eu
src=${1:?path to a hutcheb/acd checkout}
py=${2:-python3}
cargo build --release --quiet
out=$(mktemp -d)
status=0
for f in "$src"/resources/*.ACD; do
  b=$(basename "$f" .ACD)
  PYTHONPATH="$src" "$py" -c '
import sys
from loguru import logger; logger.remove()
from acd.api import load_acd
p = load_acd(sys.argv[1])
sys.stdout.write("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n" + p.to_xml())
' "$f" | sed -E 's/ExportDate="[^"]*"/ExportDate="X"/' > "$out/$b.py.L5X"
  ACD_QUIET=1 ACD_EXPORT_DATE=X target/release/acd l5x "$f" "$out/$b.rs.L5X"
  if cmp -s "$out/$b.py.L5X" "$out/$b.rs.L5X"; then
    echo "same      $b"
  else
    echo "DIFFERENT $b"
    status=1
  fi
done
exit $status
