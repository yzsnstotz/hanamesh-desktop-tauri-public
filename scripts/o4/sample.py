#!/usr/bin/env python3
"""Sample one isolated O4 desktop process tree at a fixed interval.

RSS is the sum of ``ps -o rss`` values (KiB, shared pages may be counted more
than once). CPU is the instantaneous ``ps -o %cpu`` value where one fully used
core is 100%. Selection is recursive descendants of the supplied roots plus
processes whose command contains the isolated profile path.
"""

from __future__ import annotations

import argparse
import csv
import datetime
import os
import re
import subprocess
import time
from pathlib import Path


ProcessRow = tuple[int, int, int, float, str]


def process_group(command: str) -> str:
    if "guardian.js" in command or "launcher.js" in command:
        return "app-guardian"
    if "vibe-trading" in command or "uvicorn" in command or "python" in command:
        return "app-vibe"
    if "dsh/lib/bin.js" in command or "@deepseek-ai/dsh/lib/bin.js" in command:
        return "dsh-node"
    if ".app/Contents/MacOS/" in command:
        return "main"
    if "WebKit" in command:
        return "webkit"
    if "pnpm" in command:
        return "pnpm"
    if "node" in command:
        return "node-child"
    return "other"


def read_processes() -> list[ProcessRow]:
    output = subprocess.run(
        ["ps", "-axo", "pid=,ppid=,rss=,%cpu=,command="],
        check=False,
        capture_output=True,
        text=True,
    ).stdout
    rows: list[ProcessRow] = []
    for line in output.splitlines():
        parts = line.split(None, 4)
        if len(parts) == 5:
            rows.append((int(parts[0]), int(parts[1]), int(parts[2]), float(parts[3]), parts[4]))
    return rows


def descendants(rows: list[ProcessRow], roots: set[int]) -> set[int]:
    selected = set(roots)
    changed = True
    while changed:
        changed = False
        for pid, parent, *_ in rows:
            if pid not in selected and parent in selected:
                selected.add(pid)
                changed = True
    return selected


def selected_pids(
    rows: list[ProcessRow],
    roots: set[int],
    isolated_path: str,
    excluded_roots: set[int] | None = None,
) -> set[int]:
    selected = descendants(rows, roots)
    for pid, _parent, _rss, _cpu, command in rows:
        if isolated_path and isolated_path in command:
            selected.add(pid)
    excluded = descendants(rows, excluded_roots or set())
    return selected - excluded


def host_memory() -> tuple[str, str]:
    swap_text = subprocess.run(
        ["sysctl", "-n", "vm.swapusage"], check=False, capture_output=True, text=True
    ).stdout
    match = re.search(r"used = ([0-9.]+)M", swap_text)
    swap = match.group(1) if match else ""
    vm_text = subprocess.run(["vm_stat"], check=False, capture_output=True, text=True).stdout
    match = re.search(r"Pages free:\s+(\d+)", vm_text)
    free = str(int(match.group(1)) * 16384 // 1048576) if match else ""
    return swap, free


def sample(args: argparse.Namespace) -> None:
    output = Path(args.output)
    output.parent.mkdir(parents=True, exist_ok=True)
    new_file = not output.exists()
    roots = {int(value) for value in args.roots.split(",") if value}
    deadline = time.monotonic() + args.duration
    with output.open("a", newline="", encoding="utf-8") as handle:
        writer = csv.writer(handle)
        if new_file:
            writer.writerow(
                [
                    "ts_utc",
                    "scenario",
                    "round",
                    "group",
                    "pid_count",
                    "rss_kb_sum",
                    "cpu_pct_sum",
                    "swap_used_mb",
                    "mem_free_mb",
                    "note",
                ]
            )
        while time.monotonic() < deadline:
            rows = read_processes()
            by_pid = {row[0]: row for row in rows}
            wanted = selected_pids(rows, roots, args.isolated_path, {os.getpid()})
            grouped: dict[str, list[float]] = {}
            for pid in wanted:
                row = by_pid.get(pid)
                if row is None:
                    continue
                _pid, _parent, rss, cpu, command = row
                totals = grouped.setdefault(process_group(command), [0, 0, 0.0])
                totals[0] += 1
                totals[1] += rss
                totals[2] += cpu
            stamp = datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
            swap, free = host_memory()
            aggregate = [0, 0, 0.0]
            for name, values in sorted(grouped.items()):
                writer.writerow(
                    [stamp, args.scenario, args.round, name, int(values[0]), int(values[1]), round(values[2], 1), swap, free, args.note]
                )
                aggregate[0] += values[0]
                aggregate[1] += values[1]
                aggregate[2] += values[2]
            writer.writerow(
                [stamp, args.scenario, args.round, "TOTAL", int(aggregate[0]), int(aggregate[1]), round(aggregate[2], 1), swap, free, args.note]
            )
            handle.flush()
            time.sleep(args.interval)


def parser() -> argparse.ArgumentParser:
    result = argparse.ArgumentParser()
    result.add_argument("scenario")
    result.add_argument("round")
    result.add_argument("roots", help="comma-separated root PIDs")
    result.add_argument("duration", type=float)
    result.add_argument("interval", type=float)
    result.add_argument("--isolated-path", required=True)
    result.add_argument("--output", required=True)
    result.add_argument("--note", default="")
    return result


if __name__ == "__main__":
    sample(parser().parse_args())
