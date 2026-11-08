#!/usr/bin/env python3
"""Measures kapygit in a real pseudo-terminal on the workspace from make-workspace.sh.

Usage: scripts/bench/measure.py <kapygit binary> <bench directory> [refresh seconds] [idle seconds]

Prints, for the kapygit process itself (Git children excluded): CPU during start-up, CPU and Git
processes while idle, CPU per cursor key, and peak memory. Git processes are counted with a
wrapper put first in PATH, so nothing outside the bench directory is touched.
"""
import fcntl, json, os, pty, select, struct, sys, termios, time

binary, bench = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
refresh = int(sys.argv[3]) if len(sys.argv) > 3 else 15
idle = float(sys.argv[4]) if len(sys.argv) > 4 else 46
ws, home, wrap = os.path.join(bench, "ws"), os.path.join(bench, "home"), os.path.join(bench, "wrap")
for path in (home, wrap):
    os.makedirs(path, exist_ok=True)
real_git = next(os.path.join(p, "git") for p in os.environ["PATH"].split(os.pathsep) if os.access(os.path.join(p, "git"), os.X_OK) and p != wrap)
log = os.path.join(bench, "git.log")
open(log, "w").close()
with open(os.path.join(wrap, "git"), "w") as script:
    script.write('#!/bin/sh\necho "${PWD##*/}\t$1 $2" >> "$KAPYGIT_BENCH_LOG"\nexec "%s" "$@"\n' % real_git)
os.chmod(os.path.join(wrap, "git"), 0o755)
config = os.path.join(home, "config.json")
json.dump({"version": 1, "target": "dev", "refreshSeconds": refresh, "repos": [os.path.join(ws, "repo%d" % i) for i in range(1, 41)]}, open(config, "w"))
env = dict(os.environ, HOME=home, XDG_CONFIG_HOME=home, TERM="xterm-256color", PATH=wrap + os.pathsep + os.environ["PATH"], KAPYGIT_BENCH_LOG=log)
pid, fd = pty.fork()
if pid == 0:
    os.chdir(ws)
    os.execve(binary, [binary, "--config", config], env)
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 140, 0, 0))

def pump(seconds):
    end = time.time() + seconds
    while time.time() < end:
        ready, _, _ = select.select([fd], [], [], max(0, end - time.time()))
        if ready:
            try:
                os.read(fd, 65536)
            except OSError:
                return

def cpu_ms():
    fields = open("/proc/%d/stat" % pid).read().rsplit(")", 1)[1].split()
    return (int(fields[11]) + int(fields[12])) * 1000 // os.sysconf("SC_CLK_TCK")

def spawns():
    return sum(1 for _ in open(log))

pump(3)
c0, s0 = cpu_ms(), spawns()
print("start-up (3 s): cpu %d ms, git processes %d" % (c0, s0))
pump(idle)
c1, s1 = cpu_ms(), spawns()
print("idle (%g s, refresh %d s): cpu %d ms, git processes %d" % (idle, refresh, c1 - c0, s1 - s0))
for _ in range(200):
    os.write(fd, b"j"); pump(0.005)
    os.write(fd, b"k"); pump(0.005)
pump(1)
c2 = cpu_ms()
print("400 cursor keys: cpu %d ms (%.2f ms per key)" % (c2 - c1, (c2 - c1) / 400))
peak = [line for line in open("/proc/%d/status" % pid) if line.startswith("VmHWM")][0].split()[1]
print("peak memory: %s kB" % peak)
counts = {}
for line in open(log):
    command = line.rstrip("\n").split("\t", 1)[-1]
    counts[command] = counts.get(command, 0) + 1
print("git processes by command:")
for command, count in sorted(counts.items(), key=lambda item: -item[1]):
    print("  %5d  %s" % (count, command))
os.write(fd, b"q")
pump(1)
try:
    os.kill(pid, 9)
except OSError:
    pass
