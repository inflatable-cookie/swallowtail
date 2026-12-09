import csv

# assertions.py reads `re` from this shared namespace, so it is not unused.
import re  # noqa: F401
import sys
from collections import Counter

with open(sys.argv[1], newline="", encoding="utf-8") as feature_file:
    rows = list(csv.DictReader(feature_file))

if len(rows) != 17:
    raise SystemExit("provider solution feature matrix must contain exactly 17 rows")

providers = [row["provider"] for row in rows]
if providers != sorted(providers, key=str.casefold):
    raise SystemExit("provider solution feature matrix must be sorted by provider")

expected = Counter(
    {
        "Caller-supplied": 12,
        "Yes": 3,
        "Session-negotiated": 1,
        "Partial": 1,
    }
)
actual = Counter(row["model_catalog"] for row in rows)
if actual != expected:
    raise SystemExit(
        f"provider solution model_catalog dispositions changed: {dict(actual)}"
    )
