"""Time the release build on generated folders. No Shell registrations required."""
from pathlib import Path
import argparse
import csv
import ctypes as C
from ctypes import wintypes as W
from contextlib import contextmanager
import os
import statistics
import subprocess
import sys
import tempfile
import time

if sys.platform != "win32" or C.sizeof(C.c_void_p) != 8:
    raise SystemExit("Use 64-bit Python on Windows.")

U = C.WinDLL("user32", use_last_error=True)
K = C.WinDLL("kernel32", use_last_error=True)
H, D = W.HANDLE, W.DWORD

def winapi(fn, result, *args):
    fn.restype, fn.argtypes = result, args
    return fn

find = winapi(U.FindWindowExW, H, H, H, W.LPCWSTR, W.LPCWSTR)
visible = winapi(U.IsWindowVisible, W.BOOL, H)
owner = winapi(U.GetWindowThreadProcessId, D, H, C.POINTER(D))
post = winapi(U.PostMessageW, W.BOOL, H, D, W.WPARAM, W.LPARAM)
send = winapi(U.SendMessageTimeoutW, W.LPARAM, H, D, W.WPARAM, W.LPARAM, D, D, C.POINTER(C.c_size_t))

class Counters(C.Structure):
    _fields_ = [("size", D), ("faults", D)] + [
        (k, C.c_size_t) for k in
        "peak working peak_paged paged peak_pool pool commit peak_commit private".split()
    ]

def memory(pid):
    h = winapi(K.OpenProcess, H, D, W.BOOL, D)(0x0410, False, pid)
    if not h:
        raise C.WinError(C.get_last_error())
    try:
        m = Counters()
        m.size = C.sizeof(m)
        if not winapi(K.K32GetProcessMemoryInfo, W.BOOL, H, C.c_void_p, D)(h, C.byref(m), m.size):
            raise C.WinError(C.get_last_error())
        return round(m.working / 2**20, 2), round(m.private / 2**20, 2)
    finally:
        winapi(K.CloseHandle, W.BOOL, H)(h)

def mine(h, pid):
    actual = D()
    return owner(h, C.byref(actual)) and actual.value == pid

def window(pid):
    h = None
    while (h := find(None, h, "ExplorerNative", None)):
        if mine(h, pid) and visible(h):
            return h

def item_count(h):
    view = None
    while (view := find(h, view, "SysListView32", None)):
        count = C.c_size_t()
        if visible(view) and send(view, 0x1004, 0, 0, 2, 500, C.byref(count)):
            return count.value

def environment(root):
    env = os.environ.copy()
    for key in ("APPDATA", "LOCALAPPDATA", "USERPROFILE", "OneDrive", "TEMP"):
        p = root / key
        p.mkdir(parents=True, exist_ok=True)
        env[key] = str(p)
    env["TMP"] = env["TEMP"]
    return env

@contextmanager
def opened(exe, folder, count, env):
    start = time.perf_counter()
    p = subprocess.Popen([str(exe), "--new-window", str(folder)], env=env, cwd=exe.parent)
    try:
        while time.perf_counter() - start < 25:
            if p.poll() is not None:
                raise RuntimeError("The test process exited without a window.")
            h = window(p.pid)
            if h and item_count(h) == count:
                yield p, h, round((time.perf_counter() - start) * 1000, 1)
                return
            time.sleep(.005)
        raise TimeoutError("The list did not reach its expected size.")
    finally:
        if p.poll() is None:
            h = window(p.pid)
            if h and mine(h, p.pid):
                post(h, 0x0010, 0, 0)
            try:
                p.wait(8)
            except subprocess.TimeoutExpired:
                p.terminate()
                p.wait(8)
                raise
        if p.returncode:
            raise RuntimeError("The generated test window exited abnormally.")

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("--rounds", default=7, type=int, choices=range(3, 21))
    parser.add_argument("--output", type=Path, default=Path("explorer-samples.csv"))
    args = parser.parse_args()
    exe = args.exe.resolve(strict=True)
    if exe.name.lower() not in ("explorer native.exe", "rust-explorer.exe"):
        parser.error("Pass your own Explorer Native build.")
    rows = []
    sizes = [100, 1000, 5000]
    with tempfile.TemporaryDirectory(prefix="native-bench-") as root:
        base = Path(root)
        for size in sizes:
            folder = base / str(size)
            folder.mkdir()
            for i in range(size):
                (folder / f"Sample {i:05}.txt").write_bytes(b"Generated fixture\n")
        for run in range(args.rounds + 1):
            order = sizes[run % len(sizes):] + sizes[:run % len(sizes)]
            for size in order:
                env = environment(base / f"profile-{run}-{size}")
                with opened(exe, base / str(size), size, env) as (p, h, ms):
                    time.sleep(1.0)
                    if item_count(h) != size:
                        raise AssertionError("Unexpected item count after settling")
                    ws, commit = memory(p.pid)
                if run:
                    rows.append((size, run, ms, ws, commit))
    with args.output.open("x", encoding="utf-8", newline="") as out:
        writer = csv.writer(out, lineterminator="\n")
        writer.writerow(["items", "round", "ready_ms", "working_set_mib", "private_commit_mib"])
        writer.writerows(rows)
    for size in sizes:
        medians = [statistics.median(r[i] for r in rows if r[0] == size) for i in (2, 3, 4)]
        print(size, "items, median ms, working set MiB, private commit MiB", *medians)

if __name__ == "__main__":
    main()
