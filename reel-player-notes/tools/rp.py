"""Drive the Reel player without touching the user's screen.

On Windows the app runs on a separate hidden desktop ("reelplayer"), so no window appears or takes
focus. Everything goes through the app's control channel (`--control <port>`): one JSON line per
command, one JSON line back. Adapted from SpotPlayer's tools/sp.py.

    python tools/rp.py start [--real] [-- extra args]   launch (fake mode unless --real)
    python tools/rp.py cmd '{"op": "state"}'            send one command, print the reply
    python tools/rp.py shot <file.png>                   screenshot to a file
    python tools/rp.py stop                              quit the app

As a module: `start()`, `cmd(op, **fields)`, `stop()`.
"""
import json
import os
import socket
import subprocess
import sys
import time
from pathlib import Path

if os.name == "nt":
    # Physical pixels everywhere (this machine runs at 250%).
    import ctypes
    ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))

ROOT = Path(__file__).resolve().parent.parent
TARGET = Path(os.environ.get("REEL_PLAYER_TARGET", "S:/cargo-target/reel-player-app"))
EXE = TARGET / "release" / ("reel-player.exe" if os.name == "nt" else "reel-player")
PORT = 7995
DESK = "reelplayer"


def _launch_hidden(argv, desk=None):
    """Windows: CreateProcess onto a hidden desktop. Elsewhere: a normal child process."""
    desk = desk or DESK
    if os.name != "nt":
        return subprocess.Popen(argv).pid
    import ctypes
    import ctypes.wintypes as W

    u32 = ctypes.WinDLL("user32", use_last_error=True)
    k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    u32.CreateDesktopW.restype = W.HANDLE
    u32.OpenDesktopW.restype = W.HANDLE
    h = u32.OpenDesktopW(desk, 0, False, 0x10000000) or u32.CreateDesktopW(desk, None, None, 0, 0x10000000, None)
    if not h:
        raise OSError(ctypes.get_last_error(), "open/create desktop")

    class STARTUPINFO(ctypes.Structure):
        _fields_ = [("cb", W.DWORD), ("lpReserved", W.LPWSTR), ("lpDesktop", W.LPWSTR), ("lpTitle", W.LPWSTR),
                    ("dwX", W.DWORD), ("dwY", W.DWORD), ("dwXSize", W.DWORD), ("dwYSize", W.DWORD),
                    ("dwXCountChars", W.DWORD), ("dwYCountChars", W.DWORD), ("dwFillAttribute", W.DWORD),
                    ("dwFlags", W.DWORD), ("wShowWindow", W.WORD), ("cbReserved2", W.WORD),
                    ("lpReserved2", ctypes.c_void_p), ("hStdInput", W.HANDLE), ("hStdOutput", W.HANDLE),
                    ("hStdError", W.HANDLE)]

    class PROCINFO(ctypes.Structure):
        _fields_ = [("hProcess", W.HANDLE), ("hThread", W.HANDLE), ("dwProcessId", W.DWORD), ("dwThreadId", W.DWORD)]

    si = STARTUPINFO()
    si.cb = ctypes.sizeof(si)
    si.lpDesktop = "WinSta0\\" + desk
    pi = PROCINFO()
    line = ctypes.create_unicode_buffer(subprocess.list2cmdline([str(a) for a in argv]))
    if not k32.CreateProcessW(None, line, None, None, False, 0, None, str(Path(argv[0]).parent), ctypes.byref(si), ctypes.byref(pi)):
        raise OSError(ctypes.get_last_error(), "CreateProcess")
    return pi.dwProcessId


def cmd(op, port=None, timeout=20.0, **fields):
    """Send one command and return the reply as a dict."""
    with socket.create_connection(("127.0.0.1", port or PORT), timeout=timeout) as s:
        s.sendall((json.dumps({"op": op, **fields}) + "\n").encode())
        buf = b""
        while not buf.endswith(b"\n"):
            chunk = s.recv(65536)
            if not chunk:
                break
            buf += chunk
    return json.loads(buf)


def start(fake=True, port=None, extra=(), wait=20.0, exe=None, desk=None):
    """Launch and wait until the control channel answers. Returns the pid."""
    port = port or PORT
    argv = [exe or EXE, "--control", str(port)] + (["--fake"] if fake else []) + list(extra)
    pid = _launch_hidden(argv, desk)
    deadline = time.time() + wait
    while time.time() < deadline:
        try:
            cmd("ping", port=port, timeout=1.0)
            return pid
        except OSError:
            time.sleep(0.1)
    raise TimeoutError(f"The Reel player didn't answer on port {port} within {wait:.0f} s")


def wait_for(pred, timeout=10.0, port=None):
    """Poll `state` until `pred(state)` is true; returns the last state."""
    deadline = time.time() + timeout
    state = cmd("state", port=port)
    while not pred(state) and time.time() < deadline:
        time.sleep(0.1)
        state = cmd("state", port=port)
    return state


def stop(port=None):
    try:
        return cmd("quit", port=port)
    except OSError:
        return None


if __name__ == "__main__":
    a = sys.argv[1:]
    if not a:
        sys.exit(__doc__)
    if a[0] == "start":
        extra = a[a.index("--") + 1:] if "--" in a else []
        print(start(fake="--real" not in a, extra=extra))
    elif a[0] == "cmd":
        req = json.loads(a[1])
        print(json.dumps(cmd(req.pop("op"), **req), indent=1, ensure_ascii=False))
    elif a[0] == "shot":
        print(json.dumps(cmd("screenshot", path=str(Path(a[1]).resolve()))))
    elif a[0] == "stop":
        print(stop())
    else:
        sys.exit(__doc__)
