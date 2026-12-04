# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
"""A command run under a memory cap, and stopped before the machine runs out.

Exporting a large model can take tens of gigabytes for a few minutes, and an export step in a `docker build` has no
memory limit of its own. This runs the command, watches what it and its children hold and what the machine has left,
and stops it when either line is crossed, saying which:

    python capped.py [--memory 45] [--keep-free 10] -- python export.py ...

--memory is the most the command's processes may hold together, in GB of resident memory; --keep-free the least
the whole machine must keep available, in GB (the command isn't started below it). It watches twice a second, so it
is a guard, not a wall: where a wall is possible (`docker run --memory=45g --memory-swap=45g`), use both.
"""
import argparse
import os
import signal
import subprocess
import sys
import time

GB = 1 << 30


def available():
    with open("/proc/meminfo") as f:
        for line in f:
            if line.startswith("MemAvailable:"):
                return int(line.split()[1]) * 1024
    return None


def held(root):
    """The resident memory of `root` and every process below it, in bytes."""
    parent, resident = {}, {}
    for entry in os.listdir("/proc"):
        if not entry.isdigit():
            continue
        try:
            with open(f"/proc/{entry}/status") as f:
                fields = dict(line.split(":", 1) for line in f if ":" in line)
        except OSError:
            continue  # it ended meanwhile
        parent[int(entry)] = int(fields.get("PPid", "0").strip() or 0)
        resident[int(entry)] = int(fields.get("VmRSS", "0 kB").split()[0]) * 1024
    total, family = 0, {root}
    grew = True
    while grew:
        grew = False
        for pid, above in parent.items():
            if above in family and pid not in family:
                family.add(pid)
                grew = True
    for pid in family:
        total += resident.get(pid, 0)
    return total


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--memory", type=float, default=45, help="GB the command may hold")
    parser.add_argument("--keep-free", type=float, default=10, help="GB the machine must keep available")
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    if not command:
        parser.error("no command to run")

    free = available()
    if free is not None and free < args.keep_free * GB:
        sys.exit(f"capped: the machine has {free / GB:.1f} GB available, under the {args.keep_free:g} GB to keep: not started")
    child = subprocess.Popen(command, start_new_session=True)
    peak, why = 0, None
    while child.poll() is None:
        now, free = held(child.pid), available()
        peak = max(peak, now)
        if now > args.memory * GB:
            why = f"it held {now / GB:.1f} GB, over its {args.memory:g} GB"
        elif free is not None and free < args.keep_free * GB:
            why = f"the machine had {free / GB:.1f} GB available, under the {args.keep_free:g} GB to keep (it held {now / GB:.1f} GB)"
        if why:
            os.killpg(child.pid, signal.SIGKILL)
            child.wait()
            sys.exit(f"capped: stopped: {why}")
        time.sleep(0.5)
    print(f"capped: it held {peak / GB:.1f} GB at most", file=sys.stderr)
    sys.exit(child.returncode if child.returncode >= 0 else 1)


if __name__ == "__main__":
    main()
