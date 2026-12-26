"""Sample a running Basis process tree on Linux, without recording file names."""
import argparse
import json
import time
from pathlib import Path


def counters(pid):
    proc = Path("/proc") / str(pid)
    # comm may itself contain spaces and closing parentheses.
    fields = (proc / "stat").read_bytes().rsplit(b") ", 1)[1].split()
    ticks = int(fields[11]) + int(fields[12])
    io = dict(line.split(": ") for line in (proc / "io").read_text().splitlines())
    pss = next(line for line in (proc / "smaps_rollup").read_text().splitlines()
               if line.startswith("Pss:"))
    return int(fields[19]), (ticks, int(io["read_bytes"]), int(io["write_bytes"])), int(pss.split()[1])


def snapshot(pid):
    pending = [pid]
    seen = set()
    result = {}
    memory = skipped = 0
    while pending:
        current = pending.pop()
        if current in seen:
            continue
        seen.add(current)
        try:
            start, values, pss = counters(current)
            result[current, start] = values
            memory += pss
            for children in (Path("/proc") / str(current) / "task").glob("*/children"):
                try:
                    pending.extend(map(int, children.read_text().split()))
                except FileNotFoundError:
                    continue
        except (OSError, StopIteration, IndexError, KeyError, ValueError):
            if current == pid:
                raise SystemExit("Cannot sample the main process. Check PID and permissions.")
            skipped += 1
    return result, memory, skipped


def measure(pid, seconds):
    import os
    elapsed_ticks = os.sysconf("SC_CLK_TCK")
    previous, peak, missing = snapshot(pid)
    root = next(key for key in previous if key[0] == pid)
    peak_count = len(previous)
    totals = [0, 0, 0]
    start = time.monotonic()
    while (left := seconds - (time.monotonic() - start)) > 0:
        time.sleep(min(left, 1))
        current, memory, skipped = snapshot(pid)
        if root not in current:
            raise SystemExit("The main process changed during measurement.")
        peak = max(peak, memory)
        peak_count = max(peak_count, len(current))
        missing += skipped
        for key, values in current.items():
            for i, (value, last) in enumerate(zip(values, previous.get(key, values))):
                totals[i] += max(0, value - last)
        previous = current
    duration = time.monotonic() - start
    return {
        "seconds": round(duration, 2),
        "cpu_percent_one_core": round(100 * totals[0] / elapsed_ticks / duration, 2),
        "peak_pss_mib": round(peak / 1024, 2),
        "read_kib": totals[1] / 1024,
        "write_kib": totals[2] / 1024,
        "peak_process_count": peak_count,
        "missed_child_samples": missing,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", type=int)
    parser.add_argument("--seconds", type=int, default=30)
    args = parser.parse_args()
    if args.pid <= 0 or args.seconds <= 0:
        parser.error("PID and duration must be positive.")
    print(json.dumps(measure(args.pid, args.seconds), indent=2))
