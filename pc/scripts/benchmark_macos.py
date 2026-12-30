"""Measure an existing macOS application including its attributed WebKit helpers.

LaunchServices gives a GUI app its own responsible PID. A shell-launched
executable may share responsibility with the shell, in which case this tool
refuses to guess. No window changes, process arguments or content are needed.
"""
import argparse
import ctypes
import json
import statistics
import subprocess
import sys
import time
from pathlib import Path


class Darwin:
    def __init__(self):
        self.lib = ctypes.CDLL("/usr/lib/libSystem.B.dylib")
        ratio = (ctypes.c_uint32 * 2)()
        if self.lib.mach_timebase_info(ratio) or not ratio[1]:
            raise RuntimeError("Mach clock is unavailable")
        self.seconds = ratio[0] / ratio[1] / 1e9

    def owner(self, pid):
        return self.lib.responsibility_get_pid_responsible_for_pid(pid)

    def coalition(self, pid):
        # PROC_PIDCOALITIONINFO first field is the resource coalition.
        buf = (ctypes.c_uint64 * 5)()
        if self.lib.proc_pidinfo(pid, 20, 0, buf, ctypes.sizeof(buf)) == ctypes.sizeof(buf):
            return buf[0]
        return None

    def usage(self, pid):
        # Darwin rusage_info_v2 begins with a 16-byte UUID. Start ticks
        # distinguish new processes reusing a PID from previous samples.
        buf = (ctypes.c_uint64 * 20)()
        if self.lib.proc_pid_rusage(pid, 2, buf) != 0:
            return None
        return buf[10], (buf[2] + buf[3]) * self.seconds, buf[8], buf[9], buf[5]


def processes():
    raw = subprocess.check_output(["/bin/ps", "-axo", "pid=,ppid=,comm="], text=True)
    result = {}
    for line in raw.splitlines():
        row = line.strip().split(None, 2)
        if len(row) == 3:
            result[int(row[0])] = int(row[1]), Path(row[2]).name
    return result


def members(rows, pid, darwin):
    coalition = darwin.coalition(pid)
    if pid not in rows or not coalition or darwin.owner(pid) != pid:
        raise RuntimeError("Expected a running, independently launched macOS app")
    owned = {pid}
    for candidate, (_, name) in rows.items():
        if name.startswith("com.apple.WebKit.") and darwin.owner(candidate) == pid:
            if darwin.coalition(candidate) != coalition:
                if darwin.usage(candidate) is None:
                    continue
                raise RuntimeError("Inconsistent WebKit ownership")
            owned.add(candidate)
    while True:
        children = {key for key, (parent, _) in rows.items() if parent in owned}
        if children <= owned:
            return owned
        owned.update(children)


def sample(darwin, pid, birth):
    rows = processes()
    result = {}
    for process in members(rows, pid, darwin):
        usage = darwin.usage(process)
        if not usage:
            continue
        start, cpu, rss, footprint, wakes = usage
        name = rows[process][1]
        kind = ("app" if process == pid else "webkit" if name.startswith("com.apple.WebKit.")
                else "node" if name.lower() == "node" else "other")
        result[(process, start)] = kind, cpu, rss, footprint, wakes
    if (pid, birth) not in result:
        raise RuntimeError("Application has exited or its PID was reused")
    return time.monotonic(), result


def summarize(series):
    elapsed = series[-1][0] - series[0][0]
    if elapsed <= 0:
        raise ValueError("At least two distinct samples are required")
    cpu = changes = wakes = 0
    for (_, prior), (_, current) in zip(series, series[1:]):
        changes += len(prior.keys() ^ current.keys())
        for key in prior.keys() & current.keys():
            cpu += current[key][1] - prior[key][1]
            wakes += current[key][4] - prior[key][4]

    def median_mib(index):
        return round(statistics.median(
            sum(row[index] for row in sample.values()) / 1048576 for _, sample in series), 2)

    return dict(seconds=round(elapsed, 2), samples=len(series),
                cpuOneCorePct=round(100 * cpu / elapsed, 3),
                rssMiB=median_mib(2), footprintMiB=median_mib(3),
                interruptWakeupsPerSec=round(wakes / elapsed, 2), processChanges=changes,
                **{kind: statistics.median(sum(v[0] == kind for v in data.values())
                                           for _, data in series)
                   for kind in ("app", "webkit", "node", "other")})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", type=int)
    parser.add_argument("seconds", nargs="?", type=int, default=1800)
    args = parser.parse_args()
    if sys.platform != "darwin" or args.pid <= 1 or not 2 <= args.seconds <= 86400:
        parser.error("Requires macOS, an application PID and a duration of 2–86400 seconds")
    darwin = Darwin()
    process = darwin.usage(args.pid)
    if process is None:
        parser.error("Cannot sample this process")
    history = [sample(darwin, args.pid, process[0])]
    end = history[0][0] + args.seconds
    while history[-1][0] < end:
        time.sleep(max(0.001, min(1.0, end - time.monotonic())))
        history.append(sample(darwin, args.pid, process[0]))
    print(json.dumps(summarize(history), indent=2))


if __name__ == "__main__":
    main()
