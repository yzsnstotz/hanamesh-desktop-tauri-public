#!/usr/bin/env python3
"""Remove a known sampler-self process group from an O4 metrics CSV.

The raw file remains immutable evidence. For every timestamp this tool requires
exactly one named group and one TOTAL row, then subtracts the group from TOTAL.
"""

from __future__ import annotations

import argparse
import csv
from collections import defaultdict
from pathlib import Path
from typing import TextIO


KEY_FIELDS = ("ts_utc", "scenario", "round")
NUMERIC_FIELDS = ("pid_count", "rss_kb_sum", "cpu_pct_sum")


def correct(source: TextIO, output: TextIO, remove_group: str) -> None:
    reader = csv.DictReader(source)
    if reader.fieldnames is None:
        raise ValueError("metrics CSV has no header")
    rows = list(reader)
    if not rows:
        raise ValueError("metrics CSV must contain exactly one removable group per sample")
    grouped = defaultdict(list)
    for row in rows:
        grouped[tuple(row[field] for field in KEY_FIELDS)].append(row)

    removed_by_key = {}
    for key, sample_rows in grouped.items():
        removed = [row for row in sample_rows if row["group"] == remove_group]
        totals = [row for row in sample_rows if row["group"] == "TOTAL"]
        if len(removed) != 1:
            raise ValueError(f"sample {key!r} must contain exactly one {remove_group!r} row")
        if len(totals) != 1:
            raise ValueError(f"sample {key!r} must contain exactly one TOTAL row")
        removed_by_key[key] = removed[0]

    writer = csv.DictWriter(output, fieldnames=reader.fieldnames, lineterminator="\n")
    writer.writeheader()
    for row in rows:
        if row["group"] == remove_group:
            continue
        if row["group"] == "TOTAL":
            key = tuple(row[field] for field in KEY_FIELDS)
            removed = removed_by_key[key]
            row = dict(row)
            row["pid_count"] = str(int(row["pid_count"]) - int(removed["pid_count"]))
            row["rss_kb_sum"] = str(int(row["rss_kb_sum"]) - int(removed["rss_kb_sum"]))
            corrected_cpu = float(row["cpu_pct_sum"]) - float(removed["cpu_pct_sum"])
            row["cpu_pct_sum"] = f"{max(corrected_cpu, 0.0):.1f}"
            suffix = f"derived: sampler-self {remove_group} removed"
            row["note"] = f"{row['note']}; {suffix}" if row["note"] else suffix
        writer.writerow(row)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--remove-group", required=True)
    args = parser.parse_args()
    with args.input.open(newline="", encoding="utf-8") as source:
        with args.output.open("w", newline="", encoding="utf-8") as output:
            correct(source, output, args.remove_group)


if __name__ == "__main__":
    main()
