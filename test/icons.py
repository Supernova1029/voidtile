"""Helpers for the tray part of desktop_test.py.

icons.py taskbar LOG   stands in for the taskbar of Windows
icons.py icon LOG      a program with an icon next to the clock
icons.py quiet LOG     the same, but it doesn't send it again when it is asked to
icons.py many LOG      one with 14 icons
icons.py named LOG     one whose icon has a name, which it uses without its window later

Both write what they get to LOG. The icon also asks where the taskbar and its
own icon are, when it gets the message 0x8001, and removes it with 0x8002.
"""
import ctypes, struct, sys
from ctypes import wintypes as w

user, shell, shlw, kernel = (ctypes.WinDLL(n, use_last_error=True) for n in ("user32", "shell32", "shlwapi", "kernel32"))
user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
Proc = ctypes.WINFUNCTYPE(ctypes.c_ssize_t, ctypes.c_void_p, w.UINT, ctypes.c_size_t, ctypes.c_ssize_t)
user.DefWindowProcW.argtypes, user.DefWindowProcW.restype = [ctypes.c_void_p, w.UINT, ctypes.c_size_t, ctypes.c_ssize_t], ctypes.c_ssize_t
user.CreateWindowExW.argtypes, user.CreateWindowExW.restype = [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD] + [ctypes.c_int] * 4 + [ctypes.c_void_p] * 4, ctypes.c_void_p
shlw.SHLockShared.argtypes, shlw.SHLockShared.restype = [ctypes.c_void_p, w.DWORD], ctypes.c_void_p
shlw.SHUnlockShared.argtypes = [ctypes.c_void_p]
user.LoadIconW.argtypes, user.LoadIconW.restype = [ctypes.c_void_p, ctypes.c_void_p], ctypes.c_void_p
role, log = sys.argv[1], open(sys.argv[2], "a", buffering=1)
newbar = user.RegisterWindowMessageW("TaskbarCreated")


class Class(ctypes.Structure):
    _fields_ = [("style", w.UINT), ("proc", Proc), ("a", ctypes.c_int), ("b", ctypes.c_int)] + [(n, ctypes.c_void_p) for n in ("module", "icon", "cursor", "back", "menu")] + [("name", w.LPCWSTR)]


class Parcel(ctypes.Structure):
    _fields_ = [("kind", ctypes.c_size_t), ("size", w.DWORD), ("data", ctypes.c_void_p)]


class Icon(ctypes.Structure):
    _fields_ = [("size", w.DWORD), ("window", ctypes.c_void_p), ("id", w.UINT), ("flags", w.UINT), ("callback", w.UINT), ("icon", ctypes.c_void_p), ("tip", w.WCHAR * 128), ("state", w.DWORD), ("mask", w.DWORD),
                ("info", w.WCHAR * 256), ("version", w.UINT), ("title", w.WCHAR * 64), ("look", w.DWORD), ("own", ctypes.c_ubyte * 16), ("large", ctypes.c_void_p)]


class Place(ctypes.Structure):
    _fields_ = [("size", w.DWORD), ("window", ctypes.c_void_p), ("id", w.UINT), ("own", ctypes.c_ubyte * 16)]


class Bar(ctypes.Structure):
    _fields_ = [("size", w.DWORD), ("window", ctypes.c_void_p), ("callback", w.UINT), ("edge", w.UINT), ("area", w.RECT), ("l", ctypes.c_ssize_t)]


def notify(what, **more):
    one = Icon(window=window, id=7, callback=0x501, **more)
    if role == "named":
        one.flags |= 0x20
        one.own[:] = range(1, 17)
        if what == 1:
            one.window = None
    one.size = ctypes.sizeof(one)
    log.write(f"notify {what} {shell.Shell_NotifyIconW(what, ctypes.byref(one))}\n")


def add():
    if role == "many":
        for n in range(14):
            one = Icon(window=window, id=20 + n, callback=0x501, flags=7, icon=user.LoadIconW(None, 32512 + n % 5), tip="One of many")
            one.size = ctypes.sizeof(one)
            shell.Shell_NotifyIconW(0, ctypes.byref(one))
        return
    notify(0, flags=7, icon=user.LoadIconW(None, 32516), tip="A test")
    notify(4, version=4)


@Proc
def proc(window, message, wp, lp):
    if role == "taskbar" and message == 0x4A:
        one = Parcel.from_address(lp)
        raw = struct.unpack(f"<{min(one.size, 60) // 4}I", ctypes.string_at(one.data, min(one.size, 60) // 4 * 4))
        log.write(f"got {one.kind} {raw[1] if one.kind == 1 else raw[10] if one.kind == 0 else ''}\n")
        if one.kind == 0 and raw[10] == 5:
            room = shlw.SHLockShared(raw[12] | raw[13] << 32, raw[14])
            ctypes.memmove(room + 12, struct.pack("<5i", 3, 11, 22, 33, 44), 20)
            shlw.SHUnlockShared(room)
        if one.kind == 1 and raw[1] == 0:
            global known
            known, before = True, known
            return 0 if before else 1  # as Windows does with one that it has
        return 1
    global gone
    if (role == "quiet" or gone) and message == newbar:
        return 0
    if role != "taskbar":
        if message == newbar:
            add()
        elif message == 0x501:
            log.write(f"click {lp & 0xffff:x} {lp >> 16}\n")
        elif message == 0x8001:
            bar = Bar()
            bar.size = ctypes.sizeof(bar)
            answer = shell.SHAppBarMessage(5, ctypes.byref(bar))
            log.write(f"taskbar {answer} {bar.edge} {bar.area.left} {bar.area.top} {bar.area.right} {bar.area.bottom}\n")
            place, area = Place(window=window, id=7), w.RECT()
            place.size = ctypes.sizeof(place)
            shell.Shell_NotifyIconGetRect(ctypes.byref(place), ctypes.byref(area))
            log.write(f"place {area.left} {area.top} {area.right} {area.bottom}\n")
        elif message == 0x8002:
            gone = True
            notify(2)
        elif message == 0x8003:
            notify(1, flags=7, icon=user.LoadIconW(None, 32514), tip="Changed")
    if message == 2:
        user.PostQuitMessage(0)
    return user.DefWindowProcW(window, message, wp, lp)


known = gone = False
name = "Shell_TrayWnd" if role == "taskbar" else "FWICON" if role == "icon" else "FW" + role
kind = Class(proc=proc, name=name)
user.RegisterClassW(ctypes.byref(kind))
window = user.CreateWindowExW(0x88, name, "", 0x80000000, 0, 0, 1, 1, None, None, None, None)
log.write("ready\n")
if role != "taskbar":
    add()
message = w.MSG()
while user.GetMessageW(ctypes.byref(message), None, 0, 0) > 0:
    user.DispatchMessageW(ctypes.byref(message))
