"""Tests voidtile.exe with real windows, on an invisible desktop of their own.

The windows and the taskbar that you see are not touched. Run it with:
python test/desktop_test.py [folder for pictures]

The parts don't depend on each other. Each has its own desktop, windows and
settings, so they run at the same time.
"""
import concurrent.futures
import ctypes, json, os, pathlib, re, shutil, struct, subprocess, sys, tempfile, time, traceback, zlib
from ctypes import wintypes as w

here = pathlib.Path(__file__).resolve().parent
exe = pathlib.Path(os.environ.get("VOIDTILE_EXE", here.parent / "target" / "release" / "voidtile.exe"))
pictures = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else None
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
PARTS = ("tiling", "fresh", "early", "lids", "bar", "settings", "ending", "crowd", "crowd2", "spaces", "special", "guest", "guest2", "whole", "dwindle", "game", "game2", "before", "leave", "mouse", "glide", "race", "files", "stubborn", "shutdown", "own", "options", "toggle", "tray", "quick", "shell", "talk", "panels", "panels2", "random1", "random2", "random3", "random4")
if len(sys.argv) < 3:
    where = str(pictures) if pictures else ""
    # Not all at once: with too many desktops Windows itself gets slow. The long ones go first.
    order = sorted(PARTS, key=lambda part: not part.startswith(("random", "panels", "crowd")))
    run_part = lambda part: subprocess.run([sys.executable, __file__, where, part], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
    with concurrent.futures.ThreadPoolExecutor(int(os.environ.get("AT_ONCE", 16))) as pool:
        done = dict(zip(order, pool.map(run_part, order)))
    bad = 0
    for part in PARTS:
        print(f"== {part}\n{done[part].stdout}", end="")
        bad += done[part].returncode != 0
    print("All fine." if not bad else f"{bad} of {len(PARTS)} parts failed.")
    sys.exit(bad > 0)
part = sys.argv[2]
pictures = pathlib.Path(sys.argv[1]) if sys.argv[1] else None

user, kernel, gdi, dwm, psapi = (ctypes.WinDLL(n, use_last_error=True) for n in ("user32", "kernel32", "gdi32", "dwmapi", "psapi"))
ntdll = ctypes.WinDLL("ntdll")
user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
for f in (user.CreateDesktopW, user.GetForegroundWindow, user.FindWindowW, user.GetDC, gdi.CreateCompatibleDC, gdi.CreateCompatibleBitmap, gdi.SelectObject, kernel.OpenProcess):
    f.restype = ctypes.c_void_p
user.CreateDesktopW.argtypes = [w.LPCWSTR, w.LPCWSTR, ctypes.c_void_p, w.DWORD, w.DWORD, ctypes.c_void_p]
user.SetThreadDesktop.argtypes = user.CloseDesktop.argtypes = [ctypes.c_void_p]
for f in (user.GetWindowRect, user.GetClientRect):
    f.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
user.PostMessageW.argtypes = [ctypes.c_void_p, w.UINT, ctypes.c_size_t, ctypes.c_ssize_t]
for f in (user.SetForegroundWindow, user.IsWindow, user.IsZoomed, user.IsWindowVisible, user.IsIconic, user.IsZoomed, user.GetWindowTextLengthW):
    f.argtypes = [ctypes.c_void_p]
user.NotifyWinEvent.argtypes = [w.DWORD, ctypes.c_void_p, w.LONG, w.LONG]
user.SetWindowPos.argtypes = [ctypes.c_void_p, ctypes.c_void_p] + [ctypes.c_int] * 4 + [w.UINT]
user.SetWindowLongPtrW.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_ssize_t]
user.GetWindowLongPtrW.argtypes = [ctypes.c_void_p, ctypes.c_int]
user.GetWindowLongPtrW.restype = ctypes.c_ssize_t
user.GetWindow.argtypes = [ctypes.c_void_p, w.UINT]
user.GetWindow.restype = ctypes.c_void_p
user.ShowWindow.argtypes = [ctypes.c_void_p, ctypes.c_int]
user.GetWindowTextW.argtypes = [ctypes.c_void_p, w.LPWSTR, ctypes.c_int]
user.FindWindowW.argtypes = [w.LPCWSTR, w.LPCWSTR]
user.PrintWindow.argtypes = [ctypes.c_void_p, ctypes.c_void_p, w.UINT]
gdi.CreateCompatibleDC.argtypes = [ctypes.c_void_p]
gdi.CreateCompatibleBitmap.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int]
gdi.SelectObject.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
gdi.GetDIBits.argtypes = [ctypes.c_void_p, ctypes.c_void_p, w.UINT, w.UINT, ctypes.c_void_p, ctypes.c_void_p, w.UINT]
dwm.DwmGetWindowAttribute.argtypes = [ctypes.c_void_p, w.DWORD, ctypes.c_void_p, w.DWORD]
kernel.TerminateProcess.argtypes = kernel.WaitForSingleObject.argtypes = [ctypes.c_void_p, w.UINT]
kernel.OpenProcess.argtypes = [w.DWORD, w.BOOL, w.DWORD]

NAME = f"voidtiletest{part}{os.getpid()}"
desktop = user.CreateDesktopW(NAME, None, None, 0, 0x10000000, None)
assert desktop, ctypes.get_last_error()
assert user.SetThreadDesktop(desktop), ctypes.get_last_error()


class Startup(ctypes.Structure):
    _fields_ = [("cb", w.DWORD), ("a", w.LPWSTR), ("desktop", w.LPWSTR), ("title", w.LPWSTR), ("rest", w.DWORD * 8), ("b", w.WORD), ("c", w.WORD), ("d", ctypes.c_void_p), ("handles", ctypes.c_void_p * 3)]


class Process(ctypes.Structure):
    _fields_ = [("process", ctypes.c_void_p), ("thread", ctypes.c_void_p), ("id", w.DWORD), ("tid", w.DWORD)]


def start(*command):
    s, p = Startup(desktop=NAME), Process()
    s.cb = ctypes.sizeof(s)
    line = ctypes.create_unicode_buffer(subprocess.list2cmdline([str(c) for c in command]))
    assert kernel.CreateProcessW(None, line, None, None, False, 0x08000000, None, None, ctypes.byref(s), ctypes.byref(p)), ctypes.get_last_error()
    return p


def windows():
    found = {}

    @ctypes.WINFUNCTYPE(w.BOOL, ctypes.c_void_p, ctypes.c_void_p)
    def each(window, _):
        text = ctypes.create_unicode_buffer(200)
        user.GetWindowTextW(window, text, 200)
        if text.value.startswith("FWTEST"):
            found[text.value[7:]] = window
        return True

    user.EnumDesktopWindows(ctypes.c_void_p(desktop), each, None)
    return found


def seen(window):
    r = w.RECT()
    dwm.DwmGetWindowAttribute(window, 9, ctypes.byref(r), 16)
    return r.left, r.top, r.right, r.bottom


def outer(window):
    r = w.RECT()
    user.GetWindowRect(window, ctypes.byref(r))
    return r.left, r.top, r.right, r.bottom


failed = 0




def check(what, ok, more=""):
    global failed
    failed += not ok
    print("pass " if ok else "FAIL ", what, "" if ok else more)
    if not ok and main():
        user.PostMessageW(main(), 0x8005, 0, 0)
        time.sleep(0.3)
        report = pathlib.Path(str(state) + ".txt")
        if report.exists():
            print("      " + report.read_text(encoding="utf-8").replace("\n", "\n      "))


def wait(test, seconds=6):
    end = time.time() + seconds
    while time.time() < end:
        if test():
            return True
        time.sleep(0.05)
    return False


def picture(window, name):
    if not pictures:
        return
    r = w.RECT()
    user.GetClientRect(window, ctypes.byref(r))
    wide, high = r.right, r.bottom
    screen = user.GetDC(None)
    dc = gdi.CreateCompatibleDC(screen)
    bitmap = gdi.CreateCompatibleBitmap(screen, wide, high)
    gdi.SelectObject(dc, bitmap)
    user.PrintWindow(window, dc, 1)
    head = ctypes.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, wide, -high, 1, 32, 0, 0, 0, 0, 0, 0) + b"\0" * 16)
    raw = ctypes.create_string_buffer(wide * high * 4)
    gdi.GetDIBits(dc, bitmap, 0, high, raw, head, 0)
    data = bytearray(raw.raw)
    data[0::4], data[2::4], data[3::4] = data[2::4], data[0::4], b"\xff" * (wide * high)
    rows = b"".join(b"\0" + bytes(data[y * wide * 4:(y + 1) * wide * 4]) for y in range(high))
    part = lambda kind, body: struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    (pictures / name).write_bytes(b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", wide, high, 8, 6, 0, 0, 0)) + part(b"IDAT", zlib.compress(rows)) + part(b"IEND", b""))


def memory(process_id):
    class Counters(ctypes.Structure):
        _fields_ = [("cb", w.DWORD), ("faults", w.DWORD)] + [(n, ctypes.c_size_t) for n in ("peak", "working", "a", "b", "c", "d", "page", "peakpage", "private", "privateworking")] + [("shared", ctypes.c_uint64)]
    handle = kernel.OpenProcess(0x1000, False, process_id)
    c = Counters()
    c.cb = ctypes.sizeof(c)
    psapi.GetProcessMemoryInfo(ctypes.c_void_p(handle), ctypes.byref(c), c.cb)
    return c.privateworking / 2**20, c.private / 2**20


folder = pathlib.Path(tempfile.mkdtemp(prefix="voidtile-test-"))
conf = folder / "voidtile.conf"
# All settings and shortcuts written out, so that the tests can change any of them.
default = "$mod = CTRL ALT\n" + "\n".join((here.parent / "conf" / name).read_text(encoding="utf-8") for name in ("standard.conf", "shortcuts.conf"))
default += "special = chat, exe:discord.exe, Discord\nbind = SUPER, D, togglespecialworkspace, chat\n"
settings_text = default.replace("delay = 120", "delay = 10")
if part in ("tiling", "bar", "crowd", "spaces", "game2", "random2", "random4"):
    settings_text = settings_text.replace("layout = dwindle", "layout = follow")
conf.write_text(settings_text, encoding="utf-8")
state = folder / "before.json"
os.environ.update(VOIDTILE_ONLY="FWTEST", VOIDTILE_STATE=str(state))


def drawing(name, sky, ground):  # a wallpaper, as a plain BMP
    wide, high = 320, 180
    rows = b""
    for y in range(high):
        for x in range(wide):
            sun = (x - 230) ** 2 + (y - 70) ** 2 < 900
            hill = y > 120 + 18 * ((x // 40) % 2) + (x % 40) // 4
            r, g, b = (250, 220, 170) if sun else ground if hill else [min(255, c + y // 3) for c in sky]
            rows += bytes((b, g, r))
    data = struct.pack("<2sIHHIIiiHHIIiiII", b"BM", 54 + len(rows), 0, 0, 54, 40, wide, -high, 1, 24, 0, len(rows), 0, 0, 0, 0) + rows
    (folder / "pictures").mkdir(exist_ok=True)
    (folder / "pictures" / name).write_bytes(data)
    return folder / "pictures" / name


if part in ("shell", "panels", "panels2", "look", "first", "quick"):
    os.environ["VOIDTILE_WALLPAPER"] = str(drawing("1 dusk.bmp", (70, 30, 90), (40, 20, 60)))
    os.environ["VOIDTILE_WALLPAPER"] = os.environ.get("LOOK_WALL", os.environ["VOIDTILE_WALLPAPER"])
    drawing("2 forest.bmp", (30, 70, 50), (10, 40, 20))
    drawing("3 paper.bmp", (190, 170, 150), (220, 190, 170))
python = pathlib.Path(sys.executable).with_name("pythonw.exe")
# The sizes are those of real programs: Discord, Firefox and Terminal. D and F
# start maximized.
crowd = ("A|480x103", "B|161x243", "C|480x103", "D|816x508|max", "E|663x120", "F|161x243|max", "G|450x120")
names = "ABCDEFG" if part.startswith("crowd") else "ABC"
opened = [start(python, here / "windows.py", *(f"FWTEST {n}" for n in (crowd if part.startswith("crowd") else names)))]
main = lambda: user.FindWindowW("voidtile.main", None)
bar = lambda: user.FindWindowW("voidtile.bar", None)
settings = lambda: user.FindWindowW("voidtile.settings", None)
read = lambda: conf.read_text(encoding="utf-8")
write = lambda text: conf.write_text(text, encoding="utf-8")
area = lambda n: (lambda r: (r[2] - r[0]) * (r[3] - r[1]))(seen(all_[n]))
centre = lambda n: (seen(all_[n])[0] + seen(all_[n])[2]) // 2
places = lambda: {n: seen(h) for n, h in all_.items() if user.IsWindow(h)}
biggest = lambda: max("ABC", key=area)


def apart():
    r = list(places().values())
    return all(a is b or a[2] <= b[0] or b[2] <= a[0] or a[3] <= b[1] or b[3] <= a[1] for a in r for b in r)


def front(n):  # an invisible desktop has no window in front, so say which
    user.PostMessageW(main(), 0x8004, 0, all_[n])


BINDS = [line for line in default.splitlines() if line.startswith("bind =")]


def key(words):  # as if the first shortcut with these words was pressed
    user.PostMessageW(main(), 0x0312, next(i for i, line in enumerate(BINDS) if words in line), 0)


def run():
    opened.append(start(exe, "-config", conf))
    check("starts", wait(main))
    check("tiles the windows", wait(lambda: sum(area(n) for n in "ABC") > 0.95 * 1580 * 832 and apart()), places())
    return opened[-1]


LATE = """
import ctypes, sys, time
from ctypes import wintypes as w
u, k = ctypes.WinDLL("user32"), ctypes.WinDLL("kernel32")
P = ctypes.c_void_p
u.DefWindowProcW.argtypes = [P, w.UINT, ctypes.c_size_t, ctypes.c_ssize_t]; u.DefWindowProcW.restype = ctypes.c_ssize_t
PROC = ctypes.WINFUNCTYPE(ctypes.c_ssize_t, P, w.UINT, ctypes.c_size_t, ctypes.c_ssize_t)
class C(ctypes.Structure): _fields_ = [("style", w.UINT), ("proc", PROC), ("a", ctypes.c_int), ("b", ctypes.c_int), ("inst", P), ("icon", P), ("cursor", P), ("back", P), ("menu", w.LPCWSTR), ("name", w.LPCWSTR)]
proc = PROC(lambda h, m, a, b: u.DefWindowProcW(h, m, a, b))
c = C(proc=proc, name="FwLate", back=6); u.RegisterClassW(ctypes.byref(c))
u.CreateWindowExW.restype = P; u.CreateWindowExW.argtypes = [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD] + [ctypes.c_int] * 4 + [P] * 4
u.ShowWindow.argtypes = [P, ctypes.c_int]
h = u.CreateWindowExW(0, "FwLate", sys.argv[1], 0x00CF0000, 300, 200, *(eval(sys.argv[5]) if len(sys.argv) > 5 else (640, 400)), None, None, None, None)
m, end = w.MSG(), time.time() + float(sys.argv[2])
how, busy = (int(sys.argv[3]), len(sys.argv) > 4) if len(sys.argv) > 3 else (5, False)
while time.time() < end:  # it gets ready, as real programs do
    while not busy and u.PeekMessageW(ctypes.byref(m), None, 0, 0, 1): u.DispatchMessageW(ctypes.byref(m))
    time.sleep(0.001)
u.ShowWindow(h, how)
if busy: time.sleep(0.15)
while u.GetMessageW(ctypes.byref(m), None, 0, 0) > 0: u.DispatchMessageW(ctypes.byref(m))
"""


def test_fresh():
    """A new window has to be in its place when it comes up, not after that."""
    run()
    late = folder / "late.py"
    late.write_text(LATE, encoding="utf-8")
    for n, ready in (("D", 0.12), ("E", 0.12), ("F", 0)):
        front("A")
        time.sleep(0.6)
        opened.append(start(python, late, f"FWTEST {n}", ready))
        h, end = None, time.time() + 8
        while time.time() < end and not (h and user.IsWindowVisible(h)):
            h = h or windows().get(n)
            time.sleep(0.0005)
        began, path = time.perf_counter(), []
        while time.perf_counter() - began < 1.2:
            now = seen(h)
            if not path or path[-1][1] != now:
                path.append((time.perf_counter() - began, now))
            time.sleep(0.0005)
        last = path[-1]
        print(f"      {n}: {len(path)} places, still after {last[0] * 1000:.0f} ms", [(round(t * 1000), p) for t, p in path][:4])
        all_[n] = h
        check(f"{n} comes up in its place" if ready else f"{n} gets there quickly", last[0] < (0.04 if ready else 0.15), path)
    said = pathlib.Path(str(state) + ".did")
    count = lambda what: said.read_text(encoding="utf-8").split("\n").count(what) if said.exists() else 0
    for n, how, more in (("G", 3, ()), ("H", 3, ("busy",)), ("I", 5, ("busy",))):
        user.PostMessageW(all_["F"], 0x10, 0, 0) if n == "G" else user.PostMessageW(all_["E" if n == "H" else "G"], 0x10, 0, 0)
        time.sleep(0.8)
        front("A")
        time.sleep(0.4)
        before = count("veil"), count("unveil")
        opened.append(start(python, late, f"FWTEST {n}", 0.1, how, *more))
        words = {"G": "one that opens maximized", "H": "one that is busy as well", "I": "a busy one"}[n]
        check(f"{words} is hidden at first", wait(lambda: count("veil") > before[0], 8))
        h = all_[n] = windows().get(n)
        began, ok = time.perf_counter(), []
        while time.perf_counter() - began < 1.5 and count("unveil") == before[1]:
            time.sleep(0.001)
        took = time.perf_counter() - began
        check(f"{words} is shown when it is in its place", took < 0.6 and not user.IsZoomed(h) and seen(h)[2] - seen(h)[0] < 1000, (round(took, 2), seen(h)))
        print(f"      {n}: hidden for {took * 1000:.0f} ms")
        time.sleep(0.7)
        check(f"{words} stays there", wait(apart) and count("veil") == before[0] + 1, places())
    opened.append(start(python, late, "FWTEST J", 0.1, 5, "busy", "(502, 121)"))  # Firefox begins like this
    check("one that begins as a strip gets a place", wait(lambda: "J" in windows() and user.IsWindowVisible(windows()["J"]), 8))
    all_["J"] = windows()["J"]
    time.sleep(1)
    front("J")
    time.sleep(0.4)
    key("togglefloating")
    check("and later a size that makes sense", wait(lambda: outer(all_["J"])[2] - outer(all_["J"])[0] > 1000 and outer(all_["J"])[3] - outer(all_["J"])[1] > 500), outer(all_["J"]))
    user.PostMessageW(all_["J"], 0x10, 0, 0)
    time.sleep(0.6)
    opened.append(start(python, late, "FWTEST K", 0.1, 5, "busy", "(1400, 600)"))  # over the right edge, as the next Notepad
    check("one over the edge of the screen gets a place", wait(lambda: "K" in windows() and user.IsWindowVisible(windows()["K"]), 8))
    all_["K"] = windows()["K"]
    time.sleep(1)
    front("K")
    time.sleep(0.4)
    ours = outer(all_["K"])
    key("togglefloating")
    check("and comes back within it", wait(lambda: (lambda r: r[2] - r[0] == 1400 and r[3] - r[1] == 600 and r[0] >= -10 and r[2] <= 1610)(outer(all_["K"]))), outer(all_["K"]))
    user.PostMessageW(all_["K"], 0x10, 0, 0)
    time.sleep(0.6)
    size = (ours[2] - ours[0], ours[3] - ours[1])
    opened.append(start(python, late, "FWTEST L", 0.1, 5, "busy", str(size)))  # the size of its tile, but somewhere else
    check("one that saved the size of its tile gets a place", wait(lambda: "L" in windows() and user.IsWindowVisible(windows()["L"]), 8))
    all_["L"] = windows()["L"]
    time.sleep(1)
    front("L")
    time.sleep(0.4)
    key("togglefloating")
    check("and then a size that makes sense", wait(lambda: outer(all_["L"])[2] - outer(all_["L"])[0] == 1120), (size, outer(all_["L"])))
    user.PostMessageW(all_["L"], 0x10, 0, 0)
    time.sleep(0.6)
    front("D")
    time.sleep(0.6)
    key("togglefloating")
    check("and D floats at the size that the program gave it", wait(lambda: outer(all_["D"]) == (300, 200, 940, 600)), outer(all_["D"]))


def test_tiling():
    run()
    front("A")
    for n in "CAB":
        front(n)
        check(f"{n} grows when it gets the focus", wait(lambda: area(n) == max(area(m) for m in "ABC") and apart()), places())
    was = centre("B")
    key("SHIFT, left" if was > 800 else "SHIFT, right")
    check("movewindow changes sides", wait(lambda: abs(centre("B") - was) > 150 and apart()), (was, centre("B")))
    time.sleep(0.5)  # until they stand still, or this looks at the wrong side
    key("$mod, right" if centre("B") < centre("A") else "$mod, left")
    check("movefocus goes to a neighbour", wait(lambda: area("B") < max(area("A"), area("C"))))
    time.sleep(0.3)
    big = biggest()
    size = area(big)
    key("minus")
    check("resize makes it smaller", wait(lambda: area(big) < size))
    key("togglefloating")
    check("togglefloating gives the old size back", wait(lambda: outer(all_[big]) == before[big]), (outer(all_[big]), before[big]))
    key("togglefloating")
    check("and tiles it again", wait(lambda: area(big) > min(area(n) for n in "ABC") and apart()), (big, places()))
    used, reserved = memory(opened[-1].id)
    print(f"      memory: {used:.1f} MB in RAM, {reserved:.1f} MB reserved")


def test_own():
    """What voidtile has in the place of the parts of Windows."""
    global BINDS
    BINDS = BINDS + [line for line in (here.parent / "conf" / "shell.conf").read_text(encoding="utf-8").splitlines() if line.startswith("bind =")]
    did = pathlib.Path(str(state) + ".did")
    said = lambda what: wait(lambda: did.exists() and what in did.read_text(encoding="utf-8"))
    tell = lambda code, shift=0: user.PostMessageW(main(), 0x8000 + 19, code, shift)
    chooser = lambda: user.FindWindowW("voidtile.switcher", None)

    def report():
        file = pathlib.Path(str(state) + ".txt")
        file.unlink(missing_ok=True)
        user.PostMessageW(main(), 0x8005, 0, 0)
        wait(file.exists, 2)
        time.sleep(0.03)
        return file.read_text(encoding="utf-8") if file.exists() else ""

    last = lambda: re.findall(r"([ABC]): [^\n]*front true", report())
    run()
    for n in "CAB":  # so the order is B, A, C
        front(n)
        time.sleep(0.25)
    key("ALT, tab, switch, next")
    check("Alt+Tab shows the windows", wait(chooser))
    time.sleep(0.4)
    screen("own-switcher.png")
    tell(0)
    check("letting go takes the one before", wait(lambda: not chooser() and last() == ["A"]), last())
    key("ALT, tab, switch, next")
    tell(0)
    check("quickly, too, and without showing it", wait(lambda: last() == ["B"]) and not chooser(), last())
    key("ALT, tab, switch, next")
    key("ALT, tab, switch, next")
    wait(chooser)
    tell(9)
    tell(9, 1)
    tell(0)
    check("twice takes the third", wait(lambda: last() == ["C"]), last())
    key("ALT SHIFT, tab, switch, previous")
    tell(0)
    check("and with Shift the last", wait(lambda: last() == ["A"]), last())
    key("ALT, tab, switch, next")
    tell(0x1B)
    time.sleep(0.3)
    check("Escape changes nothing", not chooser() and last() == ["A"], last())
    front("B")
    time.sleep(0.2)
    key("SUPER SHIFT, 2, movetoworkspace")
    time.sleep(0.4)
    key("SUPER, 1, workspace")
    time.sleep(0.5)
    front("A")
    key("SUPER, tab, switch, all")
    check("Win+Tab stays open", wait(chooser))
    tell(0)
    time.sleep(0.4)
    check("also when the key is let go", bool(chooser()))
    screen("own-all.png")
    user.PostMessageW(user.FindWindowW("voidtile.dark", None), 0x0202, 0, 100 << 16 | 100)
    check("a click beside it closes it", wait(lambda: not chooser()))
    key("SUPER, tab, switch, all")
    wait(chooser)
    wide = outer(chooser())
    for _ in range(3):
        if user.IsWindowVisible(all_["B"]) or not chooser():
            break
        tell(0x27)
        time.sleep(0.1)
        if "B" in "".join(last()):
            break
    # B was used before A, so it is the second one
    if chooser():
        tell(0x25), tell(0x25)
        tell(0x0D)
    check("Enter goes to another workspace", wait(lambda: user.IsWindowVisible(all_["B"]) and not user.IsWindowVisible(all_["A"])), (wide, report()))
    key("SUPER, 1, workspace")
    time.sleep(0.5)
    key("SUPER, tab, switch, all")
    wait(chooser)
    gone = all_["C"]
    order = 2 if last() == ["A"] else 1
    for _ in range(3):
        tell(0x27)
    tell(0x1B)
    for words, name, photo in (("SUPER, super, panel, start", "start", "own-start.png"), ("SUPER, A, panel, quick", "quick", "own-quick.png"), ("SUPER, N, panel, news", "news", "own-news.png"), ("SUPER, X, panel, session", "session", "own-session.png")):
        key(words)
        check(f"{name} opens", wait(lambda: panel(name)))
        time.sleep(0.6)
        screen(photo)
        key(words)
        check(f"{name} closes", wait(lambda: not panel(name)))
    key(", volumeup, volume, +4")
    check("the volume shows up", wait(lambda: panel("volume")) and "volume 0.54" in report(), report()[:200])
    time.sleep(0.5)
    screen("own-volume.png")
    check("and goes by itself", wait(lambda: not panel("volume"), 6))
    r = outer(bar())
    middle = (r[3] - r[1]) // 2 << 16
    user.PostMessageW(bar(), 0x0202, 0, middle | 18)
    check("the Windows sign opens ours", wait(lambda: panel("start")))
    user.PostMessageW(bar(), 0x0202, 0, middle | r[2] - 25)
    check("the clock opens the notifications", wait(lambda: panel("news") and not panel("start")))
    user.PostMessageW(bar(), 0x0205, 0, middle | 18)
    check("a right-click opens the one of Windows", said("startmenu"))
    write(read().replace("replace = all ", "replace = none "))
    time.sleep(0.8)
    did.unlink(missing_ok=True)
    user.PostMessageW(bar(), 0x0202, 0, middle | 18)
    check("without ours it is that of Windows", said("startmenu") and not panel("start"))


def test_lids():
    """The buttons at the top right of windows are hidden."""
    def lids():
        found = []
        h = None
        while h := user.FindWindowExW(None, h, "voidtile.lid", None):
            if user.IsWindowVisible(h):
                found.append((outer(h), h))
        return sorted(found)

    def right():  # each lies over the corner of its window, and right over it in the order
        on = [n for n in all_ if user.IsWindowVisible(all_[n]) and not user.IsIconic(all_[n])]
        every = lids()
        for n in on:
            r = seen(all_[n])
            mine = [h for at, h in every if at[2] == r[2] - 1 and at[1] == r[1] + 1 and 40 < at[2] - at[0] < 200 and 15 < at[3] - at[1] < 60]
            if len(mine) != 1 or not above(mine[0], all_[n]):
                return False
        return len(every) == len(on)

    state_ = lambda: (lids(), places())
    write(settings_text.replace("general {", "general {\n    title_buttons = false", 1))
    run()
    check("the buttons of each window are covered", wait(right), state_())
    front("A")
    time.sleep(0.4)
    a, c = seen(all_["A"]), [h for at, h in lids() if at[2] == seen(all_["C"])[2] - 1 and at[1] == seen(all_["C"])[1] + 1]
    user.PostMessageW(c[0], 0x0201, 1, 5 << 16 | 5)
    time.sleep(0.3)
    key("resizeactive, 0 -40")
    check("a click there uses the window, and the covers go along", wait(lambda: seen(all_["C"])[3] - seen(all_["C"])[1] != a[3] - a[1] and apart() and right()), state_())
    user.ShowWindow(all_["B"], 6)
    check("a minimized one has none", wait(lambda: len(lids()) == 2 and right()), state_())
    key("SUPER, B")
    check("and gets it back", wait(lambda: len(lids()) == 3 and right()), state_())
    key("SUPER, 2, workspace")
    check("none stays when the workspace changes", wait(lambda: not lids()), state_())
    key("SUPER, 1, workspace")
    check("and they come again", wait(lambda: len(lids()) == 3 and right()), state_())
    front("B")
    time.sleep(0.3)
    key("SUPER, Q, killactive")
    wait(lambda: "B" not in windows())
    all_.pop("B")
    check("a closed one takes it along", wait(lambda: len(lids()) == 2 and right()), state_())
    write(read().replace("title_buttons = false", "title_buttons = true"))
    check("the setting brings the buttons back", wait(lambda: not lids()), state_())
    write(read().replace("title_buttons = true", "title_buttons = false"))
    check("and hides them again", wait(lambda: len(lids()) == 2 and right()), state_())


def test_early():
    """Windows that were minimized before it started."""
    user.ShowWindow(all_["B"], 3)
    time.sleep(0.2)
    for n in "BC":
        user.ShowWindow(all_[n], 6)
    time.sleep(0.4)
    opened.append(start(exe, "-config", conf))
    check("starts", wait(main) and wait(bar))
    check("the one that can be seen gets the room", wait(lambda: area("A") > 0.95 * 1580 * 832), places())
    time.sleep(0.5)
    check("minimized ones stay so", user.IsIconic(all_["B"]) and user.IsIconic(all_["C"]))
    picture(bar(), "bar-early.png")
    r = outer(bar())
    for x in range(60, 800, 20):
        user.PostMessageW(bar(), 0x0202, 0, (r[3] - r[1]) // 2 << 16 | x)
        time.sleep(0.12)
        if not all(user.IsIconic(all_[n]) for n in "BC"):
            break
    check("one comes back from the bar, beside the other", wait(lambda: sum(not user.IsIconic(all_[n]) for n in "BC") == 1 and sum(area(n) for n in "ABC" if not user.IsIconic(all_[n])) > 0.95 * 1580 * 832), places())
    key("SUPER, B")
    check("and Win+B brings the last one", wait(lambda: sum(area(n) for n in "ABC") > 0.95 * 1580 * 832 and apart()), places())
    check("none is maximized", not any(user.IsZoomed(w) for w in all_.values()))


def test_bar():
    run()
    check("there is a bar", wait(bar))
    r = outer(bar())
    check("the bar is at the bottom", r[1] > r[3] / 2 and r[0] == 0, r)
    front("A")
    wait(lambda: biggest() == "A")
    along = lambda done: any(user.PostMessageW(bar(), 0x0202, 0, (r[3] - r[1]) // 2 << 16 | x) and (time.sleep(0.12) or done()) for x in range(60, 800, 20))
    check("windows that you see have no button", not along(lambda: biggest() != "A"))
    user.ShowWindow(all_["C"], 6)
    check("minimizing makes room", wait(lambda: area("A") + area("B") > 0.95 * 1580 * 832), places())
    time.sleep(0.3)
    picture(bar(), "bar-hidden.png")
    along(lambda: not user.IsIconic(all_["C"]))
    check("a minimized one comes back from the bar", wait(lambda: not user.IsIconic(all_["C"]) and apart()), places())
    for name in "BC":
        front(name)
        time.sleep(0.2)
        user.ShowWindow(all_[name], 6)
        time.sleep(0.3)
    key("SUPER, B")
    check("Win+B brings back the last one", wait(lambda: not user.IsIconic(all_["C"]) and area("A") + area("C") > 0.95 * 1580 * 832) and user.IsIconic(all_["B"]), places())
    key("SUPER, 2")
    time.sleep(0.5)
    key("SUPER, B")
    check("also from another workspace", wait(lambda: not user.IsIconic(all_["B"]) and apart()), places())
    key("SUPER, B")
    time.sleep(0.3)
    check("with none minimized, nothing happens", apart() and not any(user.IsIconic(w) for w in all_.values()), places())
    settings_text_all = read() + "\nitem windows {\n    show = all\n}\n"
    write(settings_text_all)
    time.sleep(0.8)
    front("A")
    wait(lambda: biggest() == "A" and apart())
    picture(bar(), "bar.png")
    small = min("ABC", key=area)
    for x in range(60, 800, 20):  # click along the bar until the small one was hit
        user.PostMessageW(bar(), 0x0202, 0, (r[3] - r[1]) // 2 << 16 | x)
        time.sleep(0.12)
        if biggest() == small:
            break
    check("a click on the bar chooses a window", wait(lambda: biggest() == small))
    text = read()
    write(text.replace("gaps_out = 10", "gaps_out = 60").replace("position = bottom", "position = top"))
    check("new settings apply when saved", wait(lambda: min(r[0] for r in places().values()) >= 60))
    check("the bar moves to the top", wait(lambda: bar() and outer(bar())[1] == 0 and outer(bar())[3] < 200))
    write(text.replace("position = bottom", "position = left").replace("size = 38", "size = 48"))
    check("the bar can stand upright", wait(lambda: bar() and 0 < outer(bar())[2] < 200))
    time.sleep(0.4)
    picture(bar(), "bar-left.png")
    write(text.replace("gaps_in = 8 ", "gaps_in = lots ").replace("position = bottom", "position = top"))
    check("a mistake in the file doesn't stop the rest", wait(lambda: bar() and outer(bar())[3] < 200 and outer(bar())[2] > 200) and user.IsWindow(main()))
    time.sleep(0.4)
    picture(bar(), "bar-mistake.png")


def test_settings():
    wm = run()
    key("settings")
    check("the settings window opens", wait(settings))
    time.sleep(0.3)
    picture(settings(), "settings.png")
    r = w.RECT()
    user.GetClientRect(settings(), ctypes.byref(r))
    scale = r.right / 560
    at = lambda x, y: int(y * scale) << 16 | int(x * scale)
    for message, x in ((0x0201, 240), (0x0200, 260), (0x0202, 260)):  # drag the first slider
        user.PostMessageW(settings(), message, 1, at(x, 190 + 38 + 19))
    check("a slider changes the file", wait(lambda: "size = 37  " in read()), [l for l in read().splitlines() if "size =" in l])
    check("and keeps the comments", "# percent of the screen" in read())
    print(f"      memory with settings open: {memory(wm.id)[0]:.1f} MB in RAM")
    user.PostMessageW(settings(), 0x0010, 0, 0)
    check("the settings window closes", wait(lambda: not settings()))


def test_ending():
    global all_
    wm = run()
    back = lambda: all(outer(all_[n]) == before[n] for n in "ABC")
    user.ShowWindow(all_["B"], 0)
    check("hiding makes room", wait(lambda: area("A") + area("C") > 0.9 * 1580 * 832), places())
    user.ShowWindow(all_["B"], 4)
    check("a window that comes back is tiled", wait(lambda: outer(all_["B"]) != before["B"] and apart()), places())
    opened.append(start(python, here / "windows.py", "FWTEST D"))
    check("a new window joins", wait(lambda: "D" in windows(), 15))
    all_ = windows()
    check("and finds a place", wait(apart), places())
    user.ShowWindow(all_["C"], 6)
    check("minimizing makes room", wait(lambda: sum(area(n) for n in "ABD") > 0.9 * 1580 * 832), places())
    user.ShowWindow(all_["C"], 9)
    time.sleep(0.4)
    user.PostMessageW(all_["D"], 0x0010, 0, 0)
    check("closing makes room", wait(lambda: "D" not in windows()))
    all_ = {n: h for n, h in all_.items() if n != "D"}
    kernel.TerminateProcess(wm.process, 1)
    check("after a crash, the helper puts everything back", wait(back), (places(), before))
    check("and forgets the old state", wait(lambda: not state.exists()))
    shown = lambda: "".join(n for n in "ABC" if user.IsWindowVisible(all_[n]))
    check("and every window can be seen", shown() == "ABC", shown())
    wm = run()
    user.ShowWindow(all_["B"], 0)  # like a program that hides next to the clock
    wait(lambda: area("A") + area("C") > 0.9 * 1580 * 832)
    key("panic")
    check("the panic key puts everything back", wait(back), (places(), before))
    check("and quits", kernel.WaitForSingleObject(wm.process, 6000) == 0)
    check("and doesn't show a window that was hidden", shown() == "AC", shown())


def test_crowd():
    opened.append(start(exe, "-config", conf))
    check("starts", wait(main))
    on = lambda: {n: seen(h) for n, h in all_.items() if not user.IsIconic(h)}

    def good():  # nothing overlaps or sticks out, and the screen is used
        r = list(on().values())
        inside = all(a[0] >= 10 and a[1] >= 10 and a[2] <= 1590 and a[3] <= 852 for a in r)
        full = sum((a[2] - a[0]) * (a[3] - a[1]) for a in r) > 0.93 * 1580 * 832
        return inside and full and all(a is b or a[2] <= b[0] or b[2] <= a[0] or a[3] <= b[1] or b[3] <= a[1] for a in r for b in r)
    check("seven windows, and nothing overlaps", wait(good), on())
    for n in "DEAFGBCDA":
        front(n)
        # Good, and it stays like that. Just looking once isn't enough: right
        # after the key, what was there before can be good too.
        # While many tests start at once, Windows itself needs seconds to restore
        # a window, also without voidtile. That time doesn't count, up to 15 s.
        began = since = time.time()
        stuck = 0
        while time.time() - since < 0.6 and time.time() - began < 6.6 + min(stuck, 15):
            time.sleep(0.03)
            asked = time.time()
            user.SendMessageTimeoutW(ctypes.c_void_p(all_[n]), 0, 0, 0, 2, 1000, ctypes.byref(ctypes.c_size_t()))
            if time.time() - asked > 0.1:
                stuck += time.time() - asked
            if not (n in on() and good()):
                since = time.time()
        check(f"{n} in use: {len(on())} on the screen, {7 - len(on())} waiting", time.time() - since >= 0.6, on())
    picture(bar(), f"bar-{part}.png")
    waiting = [n for n in names if n not in on()]
    check("some have to wait", waiting or part == "crowd2")  # the other layout has room for all
    for n in [n for n in on() if n != "A"][:3]:
        user.PostMessageW(all_.pop(n), 0x0010, 0, 0)
    check("they come back when there is room", wait(lambda: all(n in on() for n in waiting[:1]) and good()), on())
    front("A")
    time.sleep(0.6)
    user.ShowWindow(all_["A"], 3)
    time.sleep(0.8)
    check("maximizing the one in use covers the screen", seen(all_["A"])[0] <= 0 and seen(all_["A"])[2] >= 1590, on())
    other = next(n for n in all_ if n != "A")
    front(other)
    check("until another one is used", wait(lambda: good() and other in on()), on())
    key("panic")
    check("the panic key brings all back", wait(lambda: all(outer(h) == before[n] and not user.IsIconic(h) for n, h in all_.items())), ({n: outer(h) for n, h in all_.items()}, before))


test_crowd2 = test_crowd  # the same with the other layout


def drag(n, left=0, top=0, right=0, bottom=0):  # its edges, as with the mouse
    user.NotifyWinEvent(0x000A, all_[n], 0, 0)
    r = outer(all_[n])
    time.sleep(0.1)
    user.SetWindowPos(all_[n], None, r[0] + left, r[1] + top, r[2] - r[0] + right - left, r[3] - r[1] + bottom - top, 0x14)
    time.sleep(0.1)
    user.NotifyWinEvent(0x000B, all_[n], 0, 0)


def test_dwindle():
    global all_
    run()
    front("A")
    time.sleep(0.4)
    start_ = places()
    left = min("ABC", key=lambda n: start_[n][0])
    up, down = sorted((n for n in "ABC" if n != left), key=lambda n: start_[n][1])
    check("one on the left, two on the right", abs(start_[left][2] - 796) < 3 and start_[up][0] == start_[down][0] and start_[up][3] < start_[down][1], start_)
    for n in "BCA":
        front(n)
        time.sleep(0.25)
    check("going to another window moves nothing", places() == start_, places())
    front(up)
    drag(up, bottom=150)
    want = {**start_, up: (*start_[up][:3], start_[up][3] + 150), down: (start_[down][0], start_[down][1] + 150, *start_[down][2:])}
    check("dragging the height moves only that edge", wait(lambda: places() == want), (places(), want))
    time.sleep(0.8)
    check("and it stays so", places() == want, places())
    front(down)
    drag(down, left=-200)
    check("dragging the left edge takes room from the left", wait(lambda: places()[left][2] == start_[left][2] - 200 and places()[up][0] == start_[up][0] - 200 and apart()), places())
    drag(left, left=-50, top=30)
    check("the edge of the screen doesn't move", wait(lambda: places()[left][:2] == (10, 10) and apart()), places())
    was = places()
    front(up)
    key("movewindow, d")
    check("movewindow changes places", wait(lambda: places()[up] == was[down] and places()[down] == was[up]), places())
    key("movewindow, u")
    wait(lambda: places() == was)
    key("togglesplit")
    check("togglesplit puts them beside each other", wait(lambda: places()[up][1] == places()[down][1] and apart()), places())
    key("togglesplit")
    check("and back", wait(lambda: places() == was), (places(), was))
    key("fullscreen")
    check("fullscreen covers the rest", wait(lambda: user.IsZoomed(all_[up])))
    time.sleep(0.8)
    check("until it is pressed again", user.IsZoomed(all_[up]))
    key("fullscreen")
    check("then all is as before", wait(lambda: places() == was), places())
    front(left)
    time.sleep(0.3)
    opened.append(start(python, here / "windows.py", "FWTEST D"))
    wait(lambda: "D" in windows(), 15)
    all_ = windows()
    front("D")
    check("a new window splits the one in use", wait(lambda: apart() and places()["D"][2] == was[left][2] and places()[up] == was[up] and places()[down] == was[down]), places())
    user.PostMessageW(all_.pop("D"), 0x0010, 0, 0)
    check("closing it gives the room back", wait(lambda: places() == was), places())
    write(settings_text.replace("layout = dwindle", "layout = follow"))
    check("the other layout works right away", wait(lambda: area(left) > 0.6 * 1580 * 832 and apart()), places())
    write(settings_text)
    check("and back", wait(lambda: places() == was), places())


SCREEN = (0, 0, 1600, 900)
usual = {}


def fill(n, on):  # the screen, or stop that, as games do with F11
    h = all_[n]
    if on:
        usual[n] = user.GetWindowLongPtrW(h, -16), outer(h)
        user.SetWindowLongPtrW(h, -16, usual[n][0] & ~0x00CF0000)
        user.SetWindowPos(h, None, *SCREEN, 0x34)
    else:
        style, r = usual.pop(n)
        user.SetWindowLongPtrW(h, -16, style)
        user.SetWindowPos(h, None, r[0], r[1], r[2] - r[0], r[3] - r[1], 0x34)


def above(a, b):  # whether a lies over b
    while a:
        a = user.GetWindow(a, 2)
        if a == b:
            return True
    return False


def test_game():
    global all_
    wm = run()
    shown = lambda: "".join(n for n in sorted(all_) if user.IsWindowVisible(all_[n]))
    front("A")
    time.sleep(0.6)
    was = places()
    fill("A", True)
    time.sleep(1.5)
    check("a game that fills the screen stays so", places()["A"] == SCREEN, places())
    check("and nothing else moves", all(places()[n] == was[n] for n in "BC"), (places(), was))
    check("the bar goes behind it", above(all_["A"], bar()))
    front("B")
    time.sleep(1)
    grows = "layout = follow" in settings_text  # then the one in use is the largest
    check("when another window is used, it goes back to its place", wait(lambda: apart() and sum(area(n) for n in "ABC") > 0.95 * 1580 * 832 if grows else places() == was), (places(), was))
    check("then the bar is there again", above(bar(), all_["A"]))
    was = places() if grows else was
    time.sleep(1.5)
    check("and it stays there", places() == was, (places(), was))
    front("A")
    check("used again, it fills the screen again", wait(lambda: places() == {**was, "A": SCREEN}), places())
    check("and the bar goes behind it again", wait(lambda: above(all_["A"], bar())))
    time.sleep(0.3)
    key("SUPER, 2, workspace")
    check("Win+2 takes the game away", wait(lambda: shown() == ""), shown())
    check("and the bar is there", wait(lambda: above(bar(), all_["A"])))
    key("SUPER, 1, workspace")
    check("Win+1 brings it back, still full", wait(lambda: shown() == "ABC") and places()["A"] == SCREEN, (shown(), places()))
    time.sleep(0.8)
    check("in front, with the bar behind it", places()["A"] == SCREEN and above(all_["A"], bar()), places())
    fill("A", False)
    check("when it is done, it goes back to its place", wait(lambda: apart() if grows else places() == was), (places(), was))
    time.sleep(0.6)
    was = places()

    opened.append(start(python, here / "windows.py", "FWTEST G|full"))  # one that starts like that
    wait(lambda: "G" in windows() and seen(windows()["G"]) == SCREEN, 15)
    all_ = windows()
    sizes = {seen(all_["G"]) for _ in range(50) if not time.sleep(0.02)}
    check("a game that opens isn't made small before it is in front", sizes == {SCREEN}, sizes)
    front("G")
    time.sleep(1)
    check("a game that starts full screen is left alone", places() == {**was, "G": SCREEN}, places())
    key("SUPER, 3, workspace")
    check("Win+3 takes that away too", wait(lambda: shown() == ""), shown())
    key("SUPER, 1, workspace")
    check("and Win+1 brings it back", wait(lambda: shown() == "ABCG") and places()["G"] == SCREEN, (shown(), places()))
    time.sleep(0.6)
    key("SUPER SHIFT, 2, movetoworkspace")
    check("it can move to workspace 2", wait(lambda: shown() == "G"), shown())
    time.sleep(0.6)
    key("SUPER SHIFT, 1, movetoworkspace")
    wait(lambda: shown() == "ABCG")
    time.sleep(0.6)
    front("B")
    check("beside another window it is small", wait(lambda: apart() and area("G") < 0.6 * 1580 * 832), places())
    time.sleep(0.5)
    kernel.TerminateProcess(wm.process, 1)
    check("after a crash everything is back, and the game still full", wait(lambda: shown() == "ABCG" and places()["G"] == SCREEN and all(outer(all_[n]) == before[n] for n in "ABC")), (shown(), places()))


test_game2 = test_game


def test_before():
    """A game that fills the screen already when voidtile starts, and one that doesn't want to be small."""
    global all_
    fill("A", True)
    opened.append(start(exe, "-config", conf))
    wait(main)
    front("A")
    time.sleep(1.5)
    check("a game from before stays full while it is used", places()["A"] == SCREEN, places())
    front("B")
    check("then it gets a place like the others", wait(lambda: apart() and min(area(n) for n in "ABC") > 150 * 150 and sum(area(n) for n in "ABC") > 0.95 * 1580 * 832), places())
    time.sleep(1)
    small = places()
    for n in "CB":
        front(n)
        time.sleep(0.6)
    check("it keeps that", "layout = follow" in settings_text or places() == small, (small, places()))
    key("SUPER, 2, workspace")
    wait(lambda: not user.IsWindowVisible(all_["A"]))
    time.sleep(0.5)
    key("SUPER, 1, workspace")
    check("also after another workspace", wait(lambda: places() == small and user.IsWindowVisible(all_["A"])), (small, places()))
    key("SUPER, Q, killactive")  # B
    wait(lambda: "B" not in windows())
    all_.pop("B")
    front("C")
    check("the rest share the room", wait(lambda: apart() and area("A") + area("C") > 0.95 * 1580 * 832), places())
    for _ in range(6):  # back and forth, faster than it can follow
        front("A")
        time.sleep(0.03)
        front("C")
        time.sleep(0.05)
    check("going back and forth doesn't mix it up", wait(lambda: apart() and area("A") + area("C") > 0.95 * 1580 * 832), places())
    front("A")
    check("and used, it is full again", wait(lambda: places()["A"] == SCREEN), places())
    time.sleep(0.5)
    front("C")
    wait(apart)
    fill("A", False)
    check("it can become a normal window there", wait(lambda: apart() and area("A") + area("C") > 0.95 * 1580 * 832), places())
    front("A")
    time.sleep(0.6)
    check("and then stays small", apart(), places())

    opened.append(start(python, here / "windows.py", "FWTEST H|full"))
    wait(lambda: "H" in windows(), 15)
    all_["H"] = windows()["H"]
    check("one that opens behind the others gets a place a bit later", wait(lambda: places()["H"] != SCREEN and apart(), 8), places())
    user.PostMessageW(all_.pop("H"), 0x10, 0, 0)
    wait(lambda: "H" not in windows())

    opened.append(start(python, here / "windows.py", "FWTEST S|full|wild"))
    wait(lambda: "S" in windows() and seen(windows()["S"]) == SCREEN, 15)
    all_["S"] = windows()["S"]
    front("S")
    time.sleep(1)
    front("C")
    time.sleep(5)
    sizes = {places()["S"] for _ in range(20) if not time.sleep(0.05)}
    check("one that fights for the whole screen gets it", sizes == {SCREEN}, sizes)
    others = [places()[n] for n in "AC"]
    check("but its place is free", others[0][2] <= others[1][0] or others[1][2] <= others[0][0] or others[0][3] <= others[1][1] or others[1][3] <= others[0][1] and sum(area(n) for n in "AC") < 0.8 * 1580 * 832, others)
    user.PostMessageW(all_.pop("S"), 0x10, 0, 0)
    front("A")
    time.sleep(1)
    fill("A", True)
    time.sleep(1)
    front("C")
    check("the first one is small again", wait(apart), places())
    key("panic")
    check("and in the end a game fills the screen", wait(lambda: not main() and places()["A"] == SCREEN and outer(all_["C"]) == before["C"]), places())


def test_first():
    """Opens a panel for the first time, over and over: LOOK is the file with the settings."""
    global BINDS
    write(settings_text + f"\nsource = {pathlib.Path(os.environ['LOOK']).resolve()}\nbind = $mod, F1, panel, dashboard\n")
    dots = sum(line.startswith("bind =") for line in (pathlib.Path(os.environ["LOOK"]).parent / "keys.conf").read_text().splitlines())
    end, tries, ends = time.time() + 40, 0, {}
    while time.time() < end:
        wm = start(exe, "-config", conf)
        opened.append(wm)
        if not (wait(main) and wait(bar)):
            ends["no start " + exit_code(wm)] = 1
            continue
        for i in range(4):
            user.PostMessageW(main(), 0x0312, len([line for line in read().splitlines() if line.startswith("bind =")]) - 1 + dots, 0)
            time.sleep(0.05 * (1 + tries % 4))
            if tries % 2 == 0:
                screen(None)
        tries += 1
        if exit_code(wm) != "0x103":
            ends[exit_code(wm)] = ends.get(exit_code(wm), 0) + 1
            print((conf.parent / "crash.txt").read_text(encoding="utf-8")[:1500])
        kernel.TerminateProcess(wm.process, 0)
        wait(lambda: not main())
        time.sleep(0.1)
    check(f"{tries} first times", not ends, ends)


def exit_code(wm):
    """How a program ended. 259 is: it didn't."""
    code = w.DWORD()
    kernel.GetExitCodeProcess(ctypes.c_void_p(wm.process), ctypes.byref(code))
    return hex(code.value)


def worked(pid):
    """The seconds that a program has worked."""
    one = kernel.OpenProcess(0x1000, False, pid)
    times = [ctypes.c_ulonglong() for _ in range(4)]
    kernel.GetProcessTimes(ctypes.c_void_p(one), *map(ctypes.byref, times))
    kernel.CloseHandle(ctypes.c_void_p(one))
    return (times[2].value + times[3].value) / 1e7


def test_look():
    """Pictures of a configuration: LOOK is its file. LOOK_SCALE and LOOK_LIST may say how large and what."""
    where = pathlib.Path(os.environ["LOOK"]).resolve()
    text = settings_text + f"\nsource = {where}\nwallpapers {{\n folder = {folder / 'pictures'}\n}}\n"
    if "LOOK_SCALE" in os.environ:
        text += f"general {{\n scale = {os.environ['LOOK_SCALE']}\n}}\n"
    write(text + "".join(f"bind = $mod, F{i + 1}, panel, {name}\n" for i, name in enumerate(os.environ.get("LOOK_LIST", "").split())))
    global BINDS
    lines = []

    def read(file):
        for line in file.read_text(encoding="utf-8").splitlines():
            if line.startswith("bind ="):
                lines.append(line)
            elif line.startswith("source =") and "builtin" not in line:
                read(file.parent / line.split("=", 1)[1].strip())
    lines += [line for line in default.splitlines() if line.startswith("bind =")]
    read(where)
    lines += [f"bind = $mod, F{i + 1}, panel, {name}" for i, name in enumerate(os.environ.get("LOOK_LIST", "").split())]
    last = {}
    for line in lines:  # a later one on the same keys takes the place of the first
        mods, code = line.split("=", 1)[1].split(",")[:2]
        same = (tuple(sorted(mods.replace("$mod", "CTRL ALT").split())), code.strip().lower())
        last.pop(same, None)
        last[same] = line
    BINDS = list(last.values())
    for n in range(int(os.environ.get("LOOK_ICONS", 0))):  # that many times 14 icons
        opened.append(start(python, here / "icons.py", "many", folder / f"many{n}.log"))
        wait(lambda: (folder / f"many{n}.log").exists() and "ready" in (folder / f"many{n}.log").read_text())
    wm = opened.append(start(exe, "-config", conf)) or opened[-1]
    check("starts", wait(main) and wait(bar))
    if os.environ.get("LOOK_EMPTY"):  # nothing but the wallpaper
        for n, to in (("A", 4), ("B", 4), ("C", 2)):
            key("SUPER, 1, workspace")
            time.sleep(0.3)
            front(n)
            time.sleep(0.3)
            key(f"SUPER SHIFT, {to}, movetoworkspace")
            time.sleep(0.3)
        key("SUPER, 3, workspace")
    for n in os.environ.get("LOOK_MINIMIZED", ""):
        user.ShowWindow(all_[n], 6)
    time.sleep(1.5)
    screen("look-0.png")
    for name in os.environ.get("LOOK_LIST", "").split():
        key("panel, " + name)
        for page in range(int(os.environ.get("LOOK_PAGES", 1)) if name in ("dashboard", "settings") else 1):
            if page:
                user.PostMessageW(panel(name), 0x0100, 0x28 if name == "settings" else 0x27, 0)
            time.sleep(1.6)
            screen(f"look-{name}-{page}.png")
        key("panel, " + name)
        wait(lambda: not panel(name))
    if os.environ.get("LOOK_MOVE"):  # what it looks like while it moves, and what that costs
        for step, code in (("open", 0), ("page", 0x27)):
            for i in range(5):
                if code and i == 0:
                    time.sleep(1)
                user.PostMessageW(panel("dashboard"), 0x0100, code, 0) if code else key("panel, dashboard")
                time.sleep(0.03 + i * 0.07)
                screen(f"look-{step}-{i}.png")
                time.sleep(0.8)
                user.PostMessageW(panel("dashboard"), 0x0100, 0x25, 0) if code else key("panel, dashboard")
                time.sleep(0.8)
            key("panel, dashboard") if not code else None
        used = lambda: worked(wm.id)
        for page in range(3):
            time.sleep(1)
            before = used()
            time.sleep(4)
            print("      page %d: %.1f %% of one core" % (page + 1, (used() - before) / 4 * 100))
            user.PostMessageW(panel("dashboard"), 0x0100, 0x27, 0)
        key("panel, dashboard")
        time.sleep(1.5)
        before = used()
        time.sleep(4)
        print("      closed: %.1f %%" % ((used() - before) / 4 * 100))
    print("      memory: %.1f MB" % memory(wm.id)[0])
    check("still running", user.IsWindow(main()), exit_code(wm))


def test_leave():
    """A game that goes to another workspace, and stops filling the screen soon after."""
    run()
    front("B")
    key("SUPER SHIFT, 2, movetoworkspace")
    time.sleep(1)
    for delay in (0, 0.02, 0.05, 0.1, 0.2, 0.5):
        key("SUPER, 1, workspace")
        front("A")
        time.sleep(0.8)
        fill("A", True)
        time.sleep(delay)
        key("SUPER SHIFT, 2, movetoworkspace")
        time.sleep(delay)
        front("B")
        time.sleep(delay)
        fill("A", False)
        halves = lambda: sorted(r for n, r in places().items() if n in "AB") == [(10, 10, 796, 842), (804, 10, 1590, 842)]
        check(f"after {delay} s it gets a place there", wait(halves), places())
        front("A")
        key("SUPER SHIFT, 1, movetoworkspace")
        time.sleep(0.6)


def test_mouse():
    """The Windows key and the mouse. The keys themselves can't be pressed on an
    invisible desktop, so this starts where they are passed on."""
    run()
    front("A")
    time.sleep(0.6)
    was = places()
    left = min("ABC", key=lambda n: was[n][0])
    up, down = sorted((n for n in "ABC" if n != left), key=lambda n: was[n][1])
    middle = lambda n: ((was[n][0] + was[n][2]) // 2, (was[n][1] + was[n][3]) // 2)

    def pull(start, end, resize=0, steps=12):
        at = lambda p: (p[1] & 0xFFFFFFFF) << 32 | p[0] & 0xFFFFFFFF
        user.PostMessageW(main(), 0x8006, resize, at(start))
        for i in range(1, steps + 1):
            user.PostMessageW(main(), 0x8007, 0, at(tuple(a + (b - a) * i // steps for a, b in zip(start, end))))
            time.sleep(0.02)
        time.sleep(0.25)
        during = places()
        user.PostMessageW(main(), 0x8008, 0, at(end))
        return during

    during = pull(middle(up), (middle(up)[0] - 100, middle(up)[1] + 60))
    check("a window follows the mouse", abs(during[up][0] - was[up][0] + 100) < 3 and abs(during[up][1] - was[up][1] - 60) < 3, during)
    check("and goes back if it is let go over its own place", wait(lambda: places() == was), places())
    pull(middle(left), middle(down))
    check("on the middle of another one they change places", wait(lambda: places()[left] == was[down] and places()[down] == was[left]), places())
    pull(middle(down), middle(left))
    check("and back", wait(lambda: places() == was), places())
    x, y = middle(up)
    during = pull((x - 100, y + 100), (x - 200, y + 180), 1)
    check("resizing works while it is going on", during[up][0] == was[up][0] - 100 and during[down][1] == was[down][1] + 80 and during[left][2] == was[left][2] - 100, during)
    want = {left: (*was[left][:2], was[left][2] - 100, was[left][3]), up: (was[up][0] - 100, was[up][1], was[up][2], was[up][3] + 80), down: (was[down][0] - 100, was[down][1] + 80, *was[down][2:])}
    check("and ends where the mouse was", wait(lambda: places() == want), (places(), want))
    pull((x + 100, y - 60), (x + 150, y - 90), 1)
    time.sleep(0.5)
    check("at the edge of the screen the other side moves", apart() and places()[up][2] == 1590 and places()[up][1] == 10 and places()[up][0] > want[up][0], places())
    now = places()
    user.PostMessageW(main(), 0x8008, 0, 0)
    user.PostMessageW(main(), 0x8006, 0, 899 << 32 | 5)  # nothing there
    user.PostMessageW(main(), 0x8007, 0, 500 << 32 | 500)
    user.PostMessageW(main(), 0x8008, 0, 500 << 32 | 500)
    time.sleep(0.4)
    check("grabbing nothing does nothing", places() == now, places())


def test_special():
    extra = ["bind = SUPER, G, togglespecialworkspace, other", "bind = SUPER, X, workspace, +1", "bind = SUPER, H, movetoworkspace, 1"]
    lines = settings_text.replace("special = chat, exe:discord.exe, Discord", "special = chat, title:FWTEST B\nspecial = other, title:nobody, Some Program\nspecial = late, title:FWTEST E\nwindowrule = workspace special:late, title:FWTEST E")
    write(lines + "\n" + "\n".join(extra) + "\n")
    BINDS.extend(extra)
    wm = run()
    shown = lambda: "".join(n for n in "ABC" if user.IsWindowVisible(all_[n]))
    behind = lambda: user.FindWindowW("voidtile.behind", None)
    slides = lambda: user.FindWindowW("voidtile.slide", None)
    fill_ = lambda ns: wait(lambda: sum(area(n) for n in ns) > 0.95 * 1580 * 832)
    front("A")
    wait(lambda: apart())
    key("togglespecialworkspace, chat")
    check("there is a movement", wait(slides, 1))
    check("the chat lies over the rest", wait(lambda: shown() == "ABC" and seen(all_["B"]) == (40, 40, 1560, 812)), places())
    check("and the rest shares its room", fill_("AC"), places())
    check("what is behind is darker", wait(lambda: behind() and above(all_["B"], behind()) and above(behind(), all_["A"]) and above(behind(), all_["C"])))
    check("the movement ends", wait(lambda: not slides(), 2))
    key("togglespecialworkspace, chat")
    check("the same key takes it away", wait(lambda: shown() == "AC" and not behind() and not slides()), shown())
    time.sleep(0.8)
    check("and it stays away", shown() == "AC" and fill_("AC"), (shown(), places()))
    key("togglespecialworkspace, chat")
    wait(lambda: shown() == "ABC" and not slides())
    time.sleep(0.8)
    front("A")
    check("going to another window closes it", wait(lambda: shown() == "AC" and not behind()), shown())
    key("togglespecialworkspace, chat")
    wait(lambda: shown() == "ABC")
    key("SUPER, 2, workspace")
    check("another workspace closes it too", wait(lambda: shown() == "" and not behind()), shown())
    key("togglespecialworkspace, chat")
    check("it comes there as well", wait(lambda: shown() == "B" and seen(all_["B"]) == (40, 40, 1560, 812)), (shown(), places()))
    time.sleep(0.8)
    key("SUPER SHIFT, 2, movetoworkspace")
    check("a window can leave it", wait(lambda: shown() == "B" and seen(all_["B"]) == (10, 10, 1590, 842) and not behind()), (shown(), places()))
    key("SUPER, 1, workspace")
    wait(lambda: shown() == "AC")
    time.sleep(0.5)
    front("A")
    time.sleep(0.2)
    key("SUPER ALT, S, movetoworkspace")
    check("and go into one", wait(lambda: shown() == "AC" and seen(all_["A"]) == (40, 40, 1560, 812)), (shown(), places()))
    key("SUPER, S, togglespecialworkspace")
    check("which hides it", wait(lambda: shown() == "C"), shown())
    key("togglespecialworkspace, other")
    did = pathlib.Path(str(state) + ".did")
    check("a program that isn't there is started", wait(lambda: did.exists() and "open Some Program" in did.read_text(encoding="utf-8")))
    check("an empty one stays open", wait(behind) and not time.sleep(1.2) and behind())
    key("togglespecialworkspace, other")
    check("until its key", wait(lambda: not behind()))
    key("SUPER, 1, workspace")
    time.sleep(0.6)
    late = folder / "late.py"
    late.write_text(LATE, encoding="utf-8")
    newest = lambda n: next((h for name, h in windows().items() if name.startswith(n)), None)
    at_ = lambda h: seen(h) if h and user.IsWindowVisible(h) else None
    for name, title in (("normal one", "D"), ("one of its own", "E")):
        if name == "normal one":  # while the chat is open
            key("togglespecialworkspace, chat")
            wait(behind)
            time.sleep(1)
        opened.append(start(python, late, f"FWTEST {title}", 0.1))
        wait(lambda: newest(title), 15)
        user.PostMessageW(main(), 0x8004, 0, newest(title))
        if name == "normal one":
            check("another program doesn't join the chat", wait(lambda: (r := at_(newest("D"))) and r[0] in (10, 804) and not behind()), (at_(newest("D")), places()))
        else:
            check("one that lives in a special one opens there", wait(lambda: behind() and at_(newest("E")) == (40, 40, 1560, 812)), (at_(newest("E")), places()))
        kernel.TerminateProcess(opened[-1].process, 1)
        time.sleep(0.8)
    import random
    pick = random.Random(int(os.environ.get("SEED", "5")))
    for _ in range(40):  # everything at once
        key(pick.choice(["togglespecialworkspace, chat", "SUPER, S, togglespecialworkspace", "SUPER, 1, workspace", "SUPER, 2, workspace", "SUPER, X, workspace", "SUPER ALT, S, movetoworkspace", "SUPER, H, movetoworkspace", "SUPER, F, fullscreen", "togglespecialworkspace, other"]))
        time.sleep(pick.choice([0, 0.02, 0.1, 0.4]))
    time.sleep(1.5)
    check("it survives wild keys", kernel.WaitForSingleObject(wm.process, 0) != 0 and not slides())
    kernel.TerminateProcess(wm.process, 1)
    check("after a crash, all windows are back", wait(lambda: shown() == "ABC" and all(outer(all_[n]) == before[n] for n in "ABC")), (shown(), places(), before))


GUEST = """
item player {
    type = program
    program = title:FWTEST B, Some Player
}
item other {
    type = program
    program = title:FWTEST Z, Some Program
}
panel player {
    edge = right
    width = 800
    height = 600
    padding = 20
    row = player
}
panel other {
    edge = left
    width = 500
    row = other
}
bind = SUPER, G, panel, player
bind = SUPER, Z, panel, other
"""


def test_guest():
    """A panel with a real program in it."""
    extra = GUEST
    write(settings_text + extra)
    BINDS.extend(line for line in extra.splitlines() if line.startswith("bind ="))
    opened.append(start(exe, "-config", conf))
    wm = opened[-1]
    check("starts", wait(main))
    fill_ = lambda ns: wait(lambda: sum(area(n) for n in ns) > 0.95 * 1580 * 832)
    said = pathlib.Path(str(state) + ".did")
    did = lambda: said.read_text(encoding="utf-8").split("\n") if said.exists() else []
    stage = lambda: user.FindWindowW("voidtile.stage", None)
    top = lambda n: bool(user.GetWindowLongPtrW(all_[n], -20) & 8)
    def inside():
        p = panel("player")
        if not p:
            return False
        a, b = outer(p), seen(all_["B"])
        return a[0] <= b[0] and a[1] <= b[1] and b[2] <= a[2] and b[3] <= a[3] and above(all_["B"], p) and top("B") and not stage()
    if part == "guest2":
        return guest_wild(wm, extra, fill_, did, stage, top, inside)
    check("its program has no tile", fill_("AC"), places())
    front("A")
    time.sleep(0.5)
    key("panel, player")
    check("a picture comes in with the panel", wait(stage, 1))
    check("then the program is in the panel, over it", wait(inside), (panel("player") and outer(panel("player")), seen(all_["B"]), top("B"), stage()))
    check("the others keep their places", fill_("AC"), places())
    time.sleep(1)
    check("it stays open while the program is in use", inside())
    key("panel, player")
    check("the same key takes it away", wait(lambda: not panel("player") and not stage() and not top("B")), (panel("player"), stage(), top("B")))
    time.sleep(1)
    check("and it stays away", not panel("player") and fill_("AC"))
    key("panel, player")
    wait(inside)
    time.sleep(0.8)
    front("C")
    check("going to another window closes it", wait(lambda: not panel("player") and not stage() and not top("B")), panel("player"))
    time.sleep(1)
    front("B")
    check("its program can call for it", wait(inside))
    time.sleep(0.6)
    user.ShowWindow(all_["B"], 6)
    check("its own button for minimizing closes it", wait(lambda: not panel("player") and not stage()))
    time.sleep(1)
    key("panel, player")
    check("and it comes back from there", wait(inside) and not user.IsIconic(all_["B"]), (panel("player"), seen(all_["B"])))
    time.sleep(0.6)
    write(settings_text + extra.replace("width = 800", "width = 700"))
    check("new settings count at once", wait(lambda: inside() and seen(all_["B"])[2] - seen(all_["B"])[0] < 700), seen(all_["B"]))
    time.sleep(0.6)
    write(settings_text)
    check("without the panel it is a tile again", wait(lambda: not panel("player") and not top("B") and apart()) and fill_("ABC"), places())
    write(settings_text + extra)
    check("and goes back into it", fill_("AC"), places())


def guest_wild(wm, extra, fill_, did, stage, top, inside):
    fill_("AC")
    front("A")
    time.sleep(0.8)
    key("panel, other")
    check("a program that isn't there is started", wait(lambda: "open Some Program" in did()))
    check("its panel waits for it", not time.sleep(1) and panel("other"))
    opened.append(start(sys.executable, here / "windows.py", "FWTEST Z"))
    check("and it comes into the panel", wait(lambda: "Z" in windows() and panel("other") and not stage() and above(windows()["Z"], panel("other")) and seen(windows()["Z"])[2] <= outer(panel("other"))[2], 12), [(x, seen(x), user.IsWindowVisible(x), above(x, panel("other") or 0)) for x in [windows().get("Z")] if x] + [panel("other") and outer(panel("other")), stage()])
    time.sleep(3)  # one that goes right away may have been a picture from before its start
    user.PostMessageW(windows()["Z"], 0x10, 0, 0)
    check("when it ends, its panel closes", wait(lambda: not panel("other") and not stage()))
    import random
    pick = random.Random(int(os.environ.get("SEED", "5")))
    for _ in range(50):  # everything at once
        what = pick.choice(["player", "player", "other", "front", "space", "write"])
        if what == "front":
            front(pick.choice("ABC"))
        elif what == "space":
            key(f"SUPER, {pick.choice([1, 2])}, workspace")
        elif what == "write":
            write(settings_text + extra.replace("edge = right", "edge = " + pick.choice(["right", "left", "top", "bottom", "middle"])))
        else:
            key("panel, " + what)
        time.sleep(pick.choice([0, 0.02, 0.1, 0.4, 0.7]))
    time.sleep(1.5)
    check("it survives wild keys", kernel.WaitForSingleObject(wm.process, 0) != 0)
    key("SUPER, 1, workspace")
    front("A")
    check("and all is calm after that", wait(lambda: not panel("player") and not stage() and not top("B")) and fill_("AC"), (panel("player"), stage(), places()))
    key("panel, player")
    check("and it still works", wait(inside), (panel("player"), seen(all_["B"])))
    kernel.TerminateProcess(wm.process, 1)
    check("after a crash, all windows are back", wait(lambda: not top("B") and all(user.IsWindowVisible(all_[n]) and outer(all_[n]) == before[n] for n in "ABC")), (places(), before))


test_guest2 = test_guest


def test_whole():
    extra = ["bind = SUPER, P, pin", "bind = SUPER, O, pip", "bind = SUPER, C, centerwindow"]
    write(settings_text + "\n" + "\n".join(extra) + "\n")
    BINDS.extend(extra)
    wm = run()
    full, small = (0, 0, 1600, 900), (lambda h: user.GetWindowLongW(h, -20) & 8 != 0)
    front("A")
    time.sleep(0.6)
    was = places()
    key("SUPER, F, fullscreen")
    check("Win+F fills the whole screen", wait(lambda: seen(all_["A"]) == full), places())
    check("over the bar", wait(lambda: above(all_["A"], bar())))
    time.sleep(1.3)
    check("nothing else moves", {n: r for n, r in places().items() if n != "A"} == {n: r for n, r in was.items() if n != "A"}, (was, places()))
    key("SUPER, 2, workspace")
    check("another workspace works from there", wait(lambda: not user.IsWindowVisible(all_["A"])))
    key("SUPER, 1, workspace")
    check("and coming back", wait(lambda: user.IsWindowVisible(all_["A"]) and seen(all_["A"]) == full))
    time.sleep(0.6)
    key("SUPER, F, fullscreen")
    check("Win+F again brings it back", wait(lambda: places() == was), (was, places()))
    key("SUPER, F, fullscreen")
    wait(lambda: seen(all_["A"]) == full)
    time.sleep(0.4)
    front("B")
    check("so does going to another window", wait(lambda: places() == was), (was, places()))
    front("A")
    time.sleep(0.3)
    key("SUPER, P, pin")
    check("a window can be pinned over the others", wait(lambda: small(all_["A"]) and sum(area(n) for n in "BC") > 0.95 * 1580 * 832), places())
    key("SUPER, 2, workspace")
    check("and is in every workspace", wait(lambda: not user.IsWindowVisible(all_["B"])) and user.IsWindowVisible(all_["A"]))
    key("SUPER, 1, workspace")
    wait(lambda: user.IsWindowVisible(all_["B"]))
    front("A")
    time.sleep(0.3)
    key("SUPER, C, centerwindow")
    middle = lambda: (seen(all_["A"])[0] + seen(all_["A"])[2]) // 2, (seen(all_["A"])[1] + seen(all_["A"])[3]) // 2
    check("it can go to the middle", wait(lambda: abs((seen(all_["A"])[0] + seen(all_["A"])[2]) // 2 - 800) < 3), places())
    key("SUPER, P, pin")
    check("and back into the tiling", wait(lambda: not small(all_["A"]) and apart() and sum(area(n) for n in "ABC") > 0.95 * 1580 * 832), places())
    front("A")
    time.sleep(0.3)
    key("SUPER, O, pip")
    check("a small one goes into the corner", wait(lambda: small(all_["A"]) and seen(all_["A"])[2] > 1540 and seen(all_["A"])[3] - seen(all_["A"])[1] < 260), places())
    kernel.TerminateProcess(wm.process, 1)
    check("after a crash it is a normal window again", wait(lambda: not small(all_["A"]) and all(outer(all_[n]) == before[n] for n in "ABC")), (places(), before))


def test_glide():
    write(settings_text.replace("duration = 180", "duration = 500"))
    run()
    front("A")
    time.sleep(0.9)
    was = places()
    left = min("ABC", key=lambda n: was[n][0])

    def watch(words):
        key(words)
        path, end = [], time.time() + 1
        while time.time() < end:
            path.append(places()[left][0])
            time.sleep(0.005)
        return [x for i, x in enumerate(path) if i == 0 or x != path[i - 1]]
    front(left)
    path = watch("movewindow, r")
    check(f"a window glides, here in {len(path)} steps", len(path) >= 5 and path == sorted(path) and path[-1] == 804, path)
    front(left)
    key("movewindow, l")
    time.sleep(0.15)
    key("movewindow, r")  # another wish while it is on its way
    check("it can turn around on its way", wait(lambda: apart() and places()[left][0] == 804), places())
    # Programs save where they were, so voidtile has to know that it was its own idea.
    time.sleep(0.4)
    ends = {n: list(outer(h)) for n, h in all_.items()}
    user.PostMessageW(main(), 0x8003, 0, 0)
    wait(lambda: not user.IsWindow(main()))
    known = [place for one in json.loads(pathlib.Path(str(state) + ".places").read_text(encoding="utf-8")).values() for place in one]
    check("it remembers where windows went, also after gliding", all(end in known for end in ends.values()), (ends, known))
    run()
    write(settings_text.replace("    enabled = true ", "    enabled = false "))
    time.sleep(0.8)
    path = watch("movewindow, l")
    check("without animations it jumps", len(path) <= 2 and path[-1] == 10, path)
    write(settings_text.replace("animations {", "animations {\n    bezier = even, 0, 0, 1, 1\n    animation = windowsIn, 1, 6, even, popin 50%"))
    time.sleep(0.8)
    opened.append(start(python, here / "windows.py", "FWTEST N"))
    wait(lambda: "N" in windows())
    new, sizes, end = windows()["N"], [], time.time() + 2
    while time.time() < end:
        r = seen(new)
        sizes.append(r[2] - r[0])
        time.sleep(0.005)
    last = sizes[-1]
    grown = [x for i, x in enumerate(sizes) if x < last and (i == 0 or x != sizes[i - 1])]
    check(f"a new window grows into its place, here in {len(grown)} steps", len(grown) >= 5 and any(abs(x - last / 2) < last / 6 for x in grown), (last, grown))


panel = lambda n: user.FindWindowW("voidtile.panel", "voidtile " + n)


def screen(name):  # everything on the screen, as one picture
    raw = pathlib.Path(str(state) + ".raw")
    raw.unlink(missing_ok=True)
    user.PostMessageW(main(), 0x800D, 0, 0)
    if not wait(raw.exists):
        return None
    data = None
    while data is None:  # Windows may still hold it for a moment
        try:
            data = bytearray(raw.read_bytes())
        except PermissionError:
            time.sleep(0.02)
    data[0::4], data[2::4], data[3::4] = data[2::4], data[0::4], b"\xff" * (len(data) // 4)
    if pictures and name:
        wide, high = SCREEN[2], SCREEN[3]
        rows = b"".join(b"\0" + bytes(data[y * wide * 4:(y + 1) * wide * 4]) for y in range(high))
        piece = lambda kind, body: struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
        (pictures / name).write_bytes(b"\x89PNG\r\n\x1a\n" + piece(b"IHDR", struct.pack(">IIBBBBB", wide, high, 8, 6, 0, 0, 0)) + piece(b"IDAT", zlib.compress(rows, 1)) + piece(b"IEND", b""))
    return data


def test_shell():
    """The example with a frame, panels and colours from the wallpaper."""
    global BINDS
    example = (here.parent / "examples" / "drawers.conf").read_text(encoding="utf-8")
    write(settings_text + f"\nwallpapers {{\n folder = %VOIDTILE_TEST_PICTURES%\n}}\nsource = builtin:drawers\n")
    os.environ["VOIDTILE_TEST_PICTURES"] = str(folder / "pictures")
    BINDS = [line for line in (default + "\n" + example).splitlines() if line.startswith("bind =")]
    done = lambda: pathlib.Path(str(state) + ".did").read_text() if pathlib.Path(str(state) + ".did").exists() else ""
    wm = opened.append(start(exe, "-config", conf)) or opened[-1]
    check("starts", wait(main) and wait(bar))
    check("the windows stay inside the frame", wait(lambda: apart() and min(r[0] for r in places().values()) == 52 and max(r[2] for r in places().values()) == 1582), places())
    front("A")
    time.sleep(0.8)
    closed = memory(wm.id)[0]
    screen("shell-1.png")

    key("panel, dashboard")
    check("a shortcut opens a panel", wait(lambda: panel("dashboard")))
    check("it slides to the edge", wait(lambda: outer(panel("dashboard"))[1] == 10), outer(panel("dashboard")))
    time.sleep(0.5)
    dark = screen("shell-2.png")
    by_key = outer(panel("dashboard"))
    user.PostMessageW(panel("dashboard"), 0x0100, 0x27, 0)
    time.sleep(0.4)
    screen("shell-3.png")
    user.PostMessageW(panel("dashboard"), 0x0100, 0x27, 0)
    time.sleep(1.3)
    screen("shell-4.png")
    check("the windows didn't move", apart() and min(r[1] for r in places().values()) == 18, places())
    key("panel, dashboard")
    check("the shortcut closes it again", wait(lambda: not panel("dashboard")))

    key("panel, launcher")
    check("the search opens", wait(lambda: panel("launcher")))
    time.sleep(2.5)
    screen("shell-5.png")
    for letter in "note":
        user.PostMessageW(panel("launcher"), 0x0102, ord(letter), 0)
    time.sleep(1.2)
    screen("shell-6.png")
    user.PostMessageW(panel("launcher"), 0x0100, 0x0D, 0)
    check("enter starts the first one", wait(lambda: "start Note" in done()), done())
    check("and closes the search", wait(lambda: not panel("launcher")))
    key("panel, launcher")
    wait(lambda: panel("launcher"))
    for letter in ">wall":
        user.PostMessageW(panel("launcher"), 0x0102, ord(letter), 0)
    time.sleep(0.4)
    screen("shell-7.png")
    user.PostMessageW(panel("launcher"), 0x0100, 0x0D, 0)
    check("a command opens the wallpapers", wait(lambda: panel("wallpapers")))
    time.sleep(1)
    screen("shell-8.png")
    user.PostMessageW(panel("wallpapers"), 0x0100, 0x27, 0)
    user.PostMessageW(panel("wallpapers"), 0x0100, 0x27, 0)
    time.sleep(0.2)
    user.PostMessageW(panel("wallpapers"), 0x0100, 0x0D, 0)
    time.sleep(1.5)
    light = screen("shell-9.png")
    check("a light wallpaper gives light colours", light and dark and light[4] > 200 > 100 > dark[4], (light and light[4], dark and dark[4]))
    check("and the panel is still there", panel("wallpapers"))
    user.PostMessageW(panel("wallpapers"), 0x0100, 0x1B, 0)
    check("escape closes it", wait(lambda: not panel("wallpapers")))

    key("panel, session")
    check("the last one dims the screen", wait(lambda: panel("session") and user.FindWindowW("voidtile.dim", None)))
    time.sleep(0.6)
    screen("shell-10.png")
    r = outer(panel("session"))
    user.PostMessageW(panel("session"), 0x0202, 0, (r[3] - r[1] - 60) << 16 | 40)
    check("a click on it does something", wait(lambda: "power shutdown" in done()), done())
    check("and closes it, and the dark goes", wait(lambda: not panel("session") and not user.FindWindowW("voidtile.dim", None)))

    key("volumeup")
    check("the volume shows itself", wait(lambda: panel("volume")))
    time.sleep(0.5)
    screen("shell-11.png")
    check("and goes away", wait(lambda: not panel("volume")))

    mouse = lambda x, y: user.PostMessageW(main(), 0x8009, 0, y << 32 | x)
    edge = user.FindWindowW("voidtile.edge", "voidtile edge dashboard")
    check("there is a place at the edge for the mouse", edge)
    mouse(800, 3)
    user.PostMessageW(edge, 0x0200, 0, 1 << 16 | 100)
    check("which opens the panel", wait(lambda: panel("dashboard")))
    time.sleep(0.8)
    check("it stays while the mouse is there", panel("dashboard"))
    check("and it comes from the top, not from the bar", outer(panel("dashboard")) == by_key, (outer(panel("dashboard")), by_key))
    mouse(800, 700)
    check("and closes when the mouse goes", wait(lambda: not panel("dashboard")))
    for y in range(outer(bar())[3] - 20, 400, -12):  # over the bar, up to the date
        mouse(20, y)
        user.PostMessageW(bar(), 0x0200, 0, y << 16 | 20)
        time.sleep(0.05)
        if panel("calendar"):
            break
    time.sleep(0.8)
    check("what belongs to the bar comes from the bar", panel("calendar") and outer(panel("calendar"))[0] < 60 and outer(panel("calendar"))[1] > 100, panel("calendar") and outer(panel("calendar")))
    mouse(800, 700)
    wait(lambda: not panel("calendar"))

    fill("A", True)
    key("panel, dashboard")
    time.sleep(0.8)
    user.PostMessageW(edge, 0x0200, 0, 1 << 16 | 100)
    time.sleep(0.3)
    check("a game isn't covered by the frame", above(all_["A"], user.FindWindowW("voidtile.frame", None)) and above(all_["A"], bar()))
    fill("A", False)
    time.sleep(0.8)
    now = memory(wm.id)
    print(f"      memory: {closed:.1f} MB in RAM before any panel, {now[0]:.1f} MB after all of them")
    check("still running", user.IsWindow(main()))


def test_panels():
    """Panels with all kinds of sizes and places, while a lot happens."""
    global BINDS
    import random
    seed = int(os.environ.get("SEED", time.time_ns() % 100000))
    dice = random.Random(seed)
    pick = dice.choice
    names = ["one", "two", "three"]
    cat = here.parent.parent / "moonveil" / "pictures" / "cat.gif"

    def settings():
        out = settings_text.replace("position = bottom", "position = " + pick(["top", "bottom", "left", "right"]))
        out += f"\nwallpapers {{\n folder = {folder / 'pictures'}\n}}\ncolors {{\n source = {pick(['accent', 'wallpaper'])}\n mode = {pick(['dark', 'light', 'auto'])}\n}}\n"
        out += f"frame {{\n size = {pick([0, 0, 1, 10, 40])}\n rounding = {pick([0, 1, 20, 200])}\n shadow = {pick([0, 0, 1, 9, 40])}\n}}\n"
        out += f"general {{\n scale = {pick([100, 100, 50, 83, 300])}\n text_smoothing = {pick(['color', 'gray'])}\n}}\napp_icon = default, star\n"
        out += f"animations {{\n panel_duration = {pick([0, 100, 500])}\n curve = {pick(['0, 0, 1, 1', '0.38, 1.21, 0.22, 1', '1, -3, 0, 3'])}\n}}\n"
        items = []
        for i in range(8):
            kind = pick(["text", "text", "ring", "slider", "line", "group", "workspaces", "windows", "start", "space", "apps", "wallpapers", "column", "calendar", "picture", "cover", "overview", "tray", "networks", "devices", "notifications", "messages", "option", "program"])
            out += f"item i{i} {{\n type = {kind}\n"
            for line in ("text = {title}", "text = " + pick(["A", "{cpu}%\\nsecond line", "{battery}", "word " * 60, "\u00e9\u4e2d\U0001f600"]), "icon = " + pick(["wifi", "none", "e700"]), "value = " + pick(["cpu", "volume", "disk", "song_time"]),
                         f"width = {pick([0, 1, 30, 900])}", f"height = {pick([0, 1, 5, 60, 2000])}", f"padding = {pick([0, 9, 100])}", f"font_size = {pick([6, 10, 80])}", f"rounding = {pick([0, 5, 200])}",
                         f"count = {pick([0, 1, 5, 30])}", "rotate = true", "stack = true", "col.background = $surface", pick(["click = volume, +3", "click = toggle, wifi", "click = toggle, do_not_disturb", "click = colors, toggle", "click = notifications, clear", "scroll_up = brightness, +5"]), "active = " + pick(["{wifi_on}", "{light}", "{nothing|}".replace("nothing", "song")]), "hide = a, b", "hover = " + pick(names), "style = " + pick(["dots", "icons", "numbers", "signs", "double", "bars", "handle", "fit"]),
                         f"gap = {pick([0, 5, 200])}", f"thickness = {pick([1, 10, 200])}", "grow = true", "align = " + pick(["left", "right"]), f"icon_size = {pick([6, 20, 400])}", f"label_size = {pick([6, 200])}",
                         f"line_height = {pick([16, 64, 300])}", f"weight = {pick([100, 900])}", "font = " + pick(["Consolas", "Nothing Such"]), "file = " + pick([str(folder / "pictures" / "1 dusk.bmp"), str(cat), "none.png"]),
                         "when = " + pick(["{battery}", "{cpu}"]), "program = title:FWTEST " + pick("BCZ") + ", Some Program", "setting = " + pick(["general.gaps_in", "general.border", "bar.position", "windows.sleep", "windows.volume", "windows.game_mode"]), "corners = " + pick(["top", "bottom", "none"]), "text2 = {gpu}%", "label2 = {song|none}", "value2 = ram", "icon_full = star", "icon_empty = heart", "col.knob = $error", "col.icon = $tertiary", "col.second = $deep"):
                if dice.random() < 0.35:
                    out += " " + line + "\n"
            if kind in ("group", "column"):
                out += f" items = i{pick(range(8))}, i{pick(range(8))}, clock\n"
            out += "}\n"
            items.append(f"i{i}")
        some = lambda n: ", ".join(dice.sample(items, dice.randint(0, n)))
        out += f"bar {{\n size = {pick([20, 38, 60, 200])}\n margin = {pick([0, 4, 60])}\n center_in = {pick(['bar', 'free'])}\n scroll = {pick(['none', 'volume', 'workspaces, volume, brightness'])}\n left = start, {some(3)}\n center = {some(3)}\n right = {some(3)}, clock\n}}\n"
        for name in names:
            out += f"panel {name} {{\n edge = {pick(['top', 'bottom', 'left', 'right', 'middle'])}\n align = {pick(['start', 'center', 'end'])}\n width = {pick([20, 60, 300, 1000, 4000])}\n height = {pick([0, 0, 0, 1, 90, 4000])}\n"
            out += f" rounding = {pick([0, 1, 20, 200])}\n padding = {pick([0, 16, 200])}\n opacity = {pick([10, 100])}\n dim = {pick([0, 0, 50])}\n open_on_hover = {pick(['true', 'false'])}\n open_on_volume = {pick(['true', 'false'])}\n open_on_message = {pick(['true', 'false', 'false'])}\n"
            for _ in range(dice.randint(0, 3)):
                out += f" row = {some(4)}\n"
            if dice.random() < 0.3:
                out += f" tab_list = {pick([1, 60, 250, 1000])}\n col.page = $raised\n"
            if dice.random() < 0.4:
                out += f" tab_size = {pick([20, 73, 300])}\n tab_font_size = {pick([6, 60])}\n tab = Two, wifi, star\n tab_width = {pick([20, 900, 4000])}\n tab_height = {pick([0, 1, 500, 4000])}\n row = {some(3)}\n tab = , wifi\n row = {some(2)}\n"
            out += "}\nbind = $mod, F" + str(names.index(name) + 1) + ", panel, " + name + "\n"
        return out

    text = settings()
    write(text)
    wm = opened.append(start(exe, "-config", conf)) or opened[-1]
    check("starts", wait(main))
    end, steps, rounds, peak = time.time() + 24, 0, 0, 0
    while time.time() < end and user.IsWindow(main()):
        BINDS = [line for line in (default + "\n" + text).splitlines() if line.startswith("bind =")]
        for _ in range(14):
            name = pick(names)
            what = pick(["open", "open", "open", "keys", "mouse", "wheel", "use", "space", "wallpaper"])
            shown = panel(name)
            if what == "open":
                key("panel, " + name)
            elif what == "keys" and shown:
                for code in dice.sample([0x09, 0x25, 0x26, 0x27, 0x28, 0x1B], 2):
                    user.PostMessageW(shown, 0x0100, code, 0)
                user.PostMessageW(shown, 0x0102, ord(pick("ae>\b ")), 0)
            elif what == "mouse" and (shown or bar()):
                target = shown or bar()
                r = outer(target)
                at = dice.randint(0, max(1, r[3] - r[1])) << 16 | dice.randint(0, max(1, r[2] - r[0]))
                for message in (0x0200, 0x0201, 0x0200, 0x0202):
                    user.PostMessageW(target, message, 0, at)
            elif what == "wheel" and (shown or bar()):
                user.PostMessageW(shown or bar(), 0x020A, pick([120, 65416]) << 16, 450 << 16 | 800)
            elif what == "use":
                front(pick("ABC"))
                user.PostMessageW(main(), 0x800F, pick([0x14, 0x90]), pick([1, 2, 4]))  # Caps Lock
            elif what == "space":
                key(f"SUPER, {pick([1, 2])}, workspace")
            elif what == "wallpaper" and dice.random() < 0.3:
                user.PostMessageW(main(), 0x8002, 0, 0)
            steps += 1
            time.sleep(dice.random() * 0.12)
        peak = max(peak, memory(wm.id)[0])
        rounds += 1
        text = settings()
        write(text)  # also while panels are open
        time.sleep(0.25)
    alive = bool(user.IsWindow(main()))
    check(f"seed {seed}: {steps} steps with {rounds} settings, at most {peak:.0f} MB", alive)
    if not alive:
        print((conf.parent / "crash.txt").read_text(encoding="utf-8")[:2500])
        if pictures:
            (pictures / f"crash-{seed}.conf").write_text(text, encoding="utf-8")
        return
    write(settings_text)
    time.sleep(0.8)
    BINDS = [line for line in default.splitlines() if line.startswith("bind =")]
    key("SUPER, 1, workspace")
    front("A")
    # One that was in a panel can be in the other workspace by now. So both
    # together have to hold them all, and neither may mix them up.
    def tidy():
        r = [places()[n] for n, h in all_.items() if user.IsWindowVisible(h)]
        return r and min(one[0] for one in r) == 10 and all(a is b or a[2] <= b[0] or b[2] <= a[0] or a[3] <= b[1] or b[3] <= a[1] for a in r for b in r)
    good = wait(lambda: user.IsWindowVisible(all_["A"]) and tidy())
    here_now = {n for n, h in all_.items() if user.IsWindowVisible(h)}
    key("SUPER, 2, workspace")
    there = lambda: {n for n, h in all_.items() if user.IsWindowVisible(h)}
    good = good and wait(lambda: there() == set(all_) - here_now and (not there() or tidy()))
    check("and the normal settings work again after that", good, (places(), here_now, there()))
    for _ in range(3):  # one that was open stays open when the settings change
        if left := user.FindWindowW("voidtile.panel", None):
            user.PostMessageW(left, 0x0100, 0x1B, 0)
            time.sleep(0.5)
    check("without a panel left", not user.FindWindowW("voidtile.panel", None) and not user.FindWindowW("voidtile.dim", None) and not user.FindWindowW("voidtile.frame", None))
    count = k_count(wm.id)
    check("and without leaking", count < 400, count)


def k_count(process_id):  # how many drawing objects it holds
    handle = kernel.OpenProcess(0x1000 | 0x400, False, process_id)
    return user.GetGuiResources(ctypes.c_void_p(handle), 0)


test_panels2 = test_panels


def test_files():
    """The settings can be in several folders, and are read again when one changes."""
    other = folder / "dots" / "extra.conf"
    other.parent.mkdir()
    gaps = lambda n: f"general {{\n    gaps_out = {n}\n}}\n"
    left = lambda: min(r[0] for r in places().values())
    other.write_text(gaps(10))
    write(settings_text + f"\nsource = {other}\n")
    run()
    other.write_text(gaps(40))
    check("a change in another folder is noticed", wait(lambda: left() == 40, 3), left())
    other.write_text(gaps(25))
    check("and the next one too", wait(lambda: left() == 25, 3), left())
    second = folder / "more" / "last.conf"
    second.parent.mkdir()
    second.write_text(gaps(60))
    write(settings_text + f"\nsource = {other}\nsource = {second}\n")
    check("a new file counts", wait(lambda: left() == 60, 3), left())
    second.write_text(gaps(50))
    check("and is watched from then on", wait(lambda: left() == 50, 3), left())
    mine = read()
    for i in range(6):  # like editors that take the file away while they save
        write(mine + f"# {i}\n")
        time.sleep(0.02 + 0.03 * i)
        conf.rename(folder / "away.conf")
        time.sleep(0.4)
        check("the settings are never replaced by others", not conf.exists())
        (folder / "away.conf").replace(conf)
        time.sleep(0.2)
    check("and are still in use", wait(lambda: left() == 50 and apart(), 3), left())
    did = lambda: pathlib.Path(str(state) + ".did").read_text() if pathlib.Path(str(state) + ".did").exists() else ""
    for edge in ("left", "bottom"):  # a click on the red message opens the file with the mistake
        def gone():
            try:  # voidtile may be writing it
                pathlib.Path(str(state) + ".did").unlink(missing_ok=True)
                return True
            except PermissionError:
                return False
        wait(gone)
        second.write_text(f"bar {{\n    position = {edge}\n    left = workspaces\n    right = clock\n    sizze = 40\n}}\n")
        time.sleep(1.2)
        r = outer(bar())
        long, deep = max(r[2] - r[0], r[3] - r[1]), min(r[2] - r[0], r[3] - r[1])
        for at in range(long // 3, long - 60, 25):
            x, y = (deep // 2, at) if edge == "left" else (at, deep // 2)
            user.PostMessageW(bar(), 0x0202, 0, y << 16 | x)
        check(f"a mistake in another file shows on a bar at the {edge}", wait(lambda: "edit last.conf" in did(), 2), did())


def test_stubborn():
    """A window that can't be hidden, such as one that runs as administrator."""
    global all_
    wm = run()
    opened.append(start(python, here / "windows.py", "FWTEST D|stays"))
    check("it opens", wait(lambda: "D" in windows(), 15))
    all_ = windows()
    check("and finds a place", wait(apart), places())
    shown = lambda: "".join(n for n in "ABC" if user.IsWindowVisible(all_[n]))
    key("SUPER, 2, workspace")
    check("the others hide", wait(lambda: shown() == ""), shown())
    time.sleep(7)
    used = worked(wm.id)
    time.sleep(2.5)
    part = (worked(wm.id) - used) / 2.5
    check("and it isn't tried for ever", part < 0.01, f"{part:.1%} of a core")
    key("SUPER, 1, workspace")
    check("the others come back", wait(lambda: shown() == "ABC"), shown())
    user.PostMessageW(all_.pop("D"), 0x0010, 0, 0)
    check("and share the screen", wait(lambda: apart() and sum(area(n) for n in "ABC") > 0.9 * 1580 * 832), places())


def test_shutdown():
    """The PC is turned off while it runs."""
    wm = run()
    key("SUPER, 2, workspace")
    wait(lambda: not user.IsWindowVisible(all_["A"]))
    user.SendMessageW.argtypes = [ctypes.c_void_p, w.UINT, ctypes.c_size_t, ctypes.c_ssize_t]
    check("it doesn't mind", user.SendMessageW(main(), 0x0011, 0, 0) == 1)
    user.SendMessageW(main(), 0x0016, 0, 0)
    time.sleep(0.2)
    check("nothing happens if the user changes their mind", user.IsWindow(main()))
    user.SendMessageW(main(), 0x0016, 1, 0)
    check("it ends", kernel.WaitForSingleObject(wm.process, 4000) == 0)
    check("and everything is back", wait(lambda: all(user.IsWindowVisible(all_[n]) and outer(all_[n]) == before[n] for n in "ABC"), 1), (places(), before))
    check("and nothing is left to do", not state.exists())


def test_toggle():
    """One command that turns it on and off."""
    for _ in range(3):
        opened.append(start(exe, "-config", conf, "toggle"))
        check("toggle turns it on", wait(lambda: main() and bar()) and wait(apart), places())
        time.sleep(0.5)
        opened.append(start(exe, "-config", conf, "toggle"))
        check("and off again", wait(lambda: not main() and not bar()))
        check("with every window where it was", wait(lambda: all(outer(all_[n]) == before[n] for n in "ABC")), (before, [outer(h) for h in all_.values()]))


def test_talk():
    """voidctl, and the lines with on."""
    os.environ.pop("VOIDTILE_EXE", None)  # commands get one with that name
    ctl = pathlib.Path(os.environ.get("VOIDCTL_EXE", exe.with_name("voidctl.exe")))
    script = folder / "said.py"  # what a command gets to know
    script.write_text(f"import os\nopen(r'{folder / 'said.txt'}', 'a', encoding='utf-8').write(ascii([os.environ.get('VOIDTILE_' + n) for n in ('EVENT', 'EXE', 'TITLE', 'VALUE')]) + chr(10))", encoding="utf-8")
    tell = f'run, "{python}" "{script}"'
    write(settings_text + f"""
windowrule = workspace 4 silent, title:fwtest d
windowrule = workspace 5, title:fwtest e
on = openwindow title:fwtest f, movetoworkspacesilent, 6
on = openwindow title:fwtest d, {tell}
on = workspace 3, {tell}
on = pause, pause
on = quit, {tell}
bind = $mod, F1, workspace, 1
""")
    count = 0

    def ask(*words, program=ctl):  # through a real cmd, on this desktop
        nonlocal count
        count += 1
        out, err, end = (folder / f"{count}.{one}" for one in ("out", "err", "end"))
        batch = folder / f"{count}.cmd"
        batch.write_text(f'@"{program}" {subprocess.list2cmdline(words)} > "{out}" 2> "{err}"\n@echo %errorlevel% > "{end}"\n', encoding="utf-8")
        opened.append(start("cmd.exe", "/c", batch))
        wait(lambda: end.exists() and end.read_text().strip(), 15)
        time.sleep(0.05)
        return int(end.read_text() or -1), out.read_text(encoding="utf-8").strip(), err.read_text(encoding="utf-8").strip()

    code, out, err = ask("version")
    check("without voidtile it says so", code == 1 and "isn't running" in err, (code, out, err))
    run()
    front("A")
    time.sleep(0.5)
    check("it knows its version", ask("version")[:2] == (0, re.search('version = "(.*)"', (here.parent / "Cargo.toml").read_text()).group(1)))
    check("voidtile.exe can do that too", ask("version", program=exe)[1] == ask("version")[1])
    code, out, err = ask("clients")
    clients = {one["title"][7:]: one for one in json.loads(out or "[]")}
    check("it lists the windows", sorted(clients) == ["A", "B", "C"] and all(clients[n]["window"] == all_[n] and tuple(clients[n]["at"]) == seen(all_[n])[:2] for n in clients), (out, err, places()))
    check("and which one is in use", json.loads(ask("activewindow")[1])["title"] == "FWTEST A" and [n for n in clients if clients[n]["active"]] == ["A"])
    check("and the screen", json.loads(ask("monitors")[1])[0]["size"] == [user.GetSystemMetrics(0), user.GetSystemMetrics(1)])
    check("there are no mistakes", all("another program" in one for one in json.loads(ask("configerrors")[1])), ask("configerrors"))  # other tests have the same shortcuts
    check("a wrong command says why", ask("dance")[0] == 1 and "no command" in ask("dance")[2])
    check("and a wrong action", "action" in ask("dispatch", "dance")[2] and "can't use" in ask("dispatch", "workspace", "12")[2] and "no panel" in ask("dispatch", "panel", "x")[2])

    events = folder / "events.txt"
    (folder / "events.cmd").write_text(f'@"{ctl}" events > "{events}"\n')
    opened.append(start("cmd.exe", "/c", folder / "events.cmd"))
    time.sleep(0.6)
    happened = lambda: [json.loads(line) for line in events.read_text(encoding="utf-8").splitlines() if line.endswith("}")]
    names = lambda: [e["event"] for e in happened()]

    gaps = lambda: min(abs(a[0] - b[2]) for a in places().values() for b in places().values() if a is not b)
    check("keyword changes a setting", ask("keyword", "general:gaps_in", "40")[0] == 0 and wait(lambda: gaps() == 40) and ask("getoption", "general:gaps_in")[1] == "40", places())
    check("a wrong one changes nothing", "whole number" in ask("keyword", "general:gaps_in", "many")[2] and ask("getoption", "general:gaps_in")[1] == "40")
    check("the file stays as it is", "gaps_in = 40" not in read())
    check("reload forgets it", ask("reload")[0] == 0 and wait(lambda: gaps() == 8), places())
    check("and tells who listens", wait(lambda: "configreloaded" in names()), names())

    check("dispatch goes to a workspace", ask("dispatch", "workspace", "3")[0] == 0 and wait(lambda: not user.IsWindowVisible(all_["A"])))
    said = lambda: (folder / "said.txt").read_text(encoding="utf-8").splitlines() if (folder / "said.txt").exists() else []
    check("a command runs for workspace 3", wait(lambda: "['workspace', None, None, '3']" in said()), said())
    check("no window is in use there", "No window" in ask("dispatch", "killactive")[2])
    check("a window comes from another workspace", ask("dispatch", f"window:{all_['B']}", "movetoworkspace", "3")[0] == 0 and wait(lambda: user.IsWindowVisible(all_["B"]) and area("B") > 0.9 * 1580 * 832), places())
    check("some things need it on the screen", "another workspace" in ask("dispatch", f"window:{all_['A']}", "togglefloating")[2])
    ask("dispatch", "workspace", "previous")
    check("previous goes back", wait(lambda: user.IsWindowVisible(all_["A"]) and not user.IsWindowVisible(all_["B"])))
    ask("dispatch", "workspace", "empty")
    check("empty has no windows", json.loads(ask("activeworkspace")[1]) == {"workspace": "2", "windows": 0, "shown": True}, ask("activeworkspace"))
    ask("dispatch", "focuswindow", "title:fwtest b")
    check("focuswindow goes to the window", wait(lambda: user.IsWindowVisible(all_["B"])) and json.loads(ask("activewindow")[1])["title"] == "FWTEST B")
    ask("dispatch", "workspace", "1")
    time.sleep(0.8)

    where = lambda h: {one["window"]: one["workspace"] for one in json.loads(ask("clients")[1])}.get(h)

    def opens(title):
        late = folder / "late.py"
        late.write_text(LATE, encoding="utf-8")
        opened.append(start(python, late, f"FWTEST {title}", 0.1))
        find = lambda: next((h for n, h in windows().items() if n.startswith(title[0])), None)
        wait(find, 15)
        time.sleep(1.5)
        return find()

    did = pathlib.Path(str(state) + ".did")
    hidden = lambda: did.read_text(encoding="utf-8").split("\n").count("veil") if did.exists() else 0
    was = hidden()
    d = opens("D \u00e9 \" & echo")
    check("a rule sends a new window to another workspace", where(d) == "4" and not user.IsWindowVisible(d) and user.IsWindowVisible(all_["A"]), where(d))
    check("and hides it on its way", hidden() > was)
    e = opens("E")
    check("a rule without silent goes along", where(e) == "5" and user.IsWindowVisible(e) and not user.IsWindowVisible(all_["A"]) and seen(e)[2] - seen(e)[0] > 1500, (where(e), seen(e)))
    ask("dispatch", "workspace", "1")
    f = opens("F")
    check("a line with on can move it too", where(f) == "6" and not user.IsWindowVisible(f) and user.IsWindowVisible(all_["A"]), where(f))
    check("its command knows the title, whatever that is", wait(lambda: any("openwindow" in line and "\\xe9 \" & echo" in line for line in said())), said())
    check("and who listens as well", any(e["event"] == "openwindow" and e["title"] == "FWTEST D \u00e9 \" & echo" for e in happened()) and "\\u00e9" in events.read_text(encoding="utf-8"), happened())
    check("closing it can be heard", ask("dispatch", f"window:{d}", "killactive")[0] == 0 and wait(lambda: names()[-1] == "closewindow"), names())

    ask("dispatch", "pause")  # with that line above, this goes on for ever
    check("a line that causes itself is stopped", wait(lambda: "too often" in ask("configerrors")[1], 15), ask("configerrors"))
    check("and the rest still works", ask("version")[0] == 0 and names().count("pause") > 20, names())
    used, reserved = memory(opened[1].id)
    asks = [start(ctl, "clients") for _ in range(30)]  # all at once
    opened.extend(asks)
    check("many can ask at once", all(kernel.WaitForSingleObject(one.process, 8000) == 0 for one in asks) and ask("version")[0] == 0)
    ask("dispatch", "panic")
    check("it quits when told", wait(lambda: not main()))
    check("and a command runs at the end", wait(lambda: "['quit', None, None, '']" in said()), said())
    check("every window is where it was", wait(lambda: all(outer(all_[n]) == before[n] for n in "ABC")), (before, places()))


def test_tray():
    """Icons of programs in the background, with a pretended taskbar of Windows."""
    logs = {n: folder / f"{n}.log" for n in ("taskbar", "icon", "other", "quiet", "many", "named")}
    for log in logs.values():
        log.write_text("")
    said = lambda n: logs[n].read_text()
    opened.append(start(python, here / "icons.py", "taskbar", logs["taskbar"]))
    wait(lambda: "ready" in said("taskbar"))
    opened.append(start(python, here / "icons.py", "icon", logs["icon"]))
    opened.append(start(python, here / "icons.py", "quiet", logs["quiet"]))
    wait(lambda: "notify" in said("quiet"))
    check("the icon is with Windows first", wait(lambda: "got 1 4" in said("taskbar")), said("taskbar"))
    wm = run()
    check("the bar asks for it, and it doesn't hear no", wait(lambda: said("icon").count("notify 0 1") == 2), said("icon"))
    check("Windows hears of it too", said("taskbar").count("got 1 0") in (3, 4), said("taskbar"))  # it asks again after 3 seconds
    ours = lambda: user.FindWindowW("Shell_TrayWnd", "voidtile tray")
    check("programs find ours first", user.FindWindowW("Shell_TrayWnd", None) == ours() != None)
    icon = lambda: user.FindWindowW("FWICON", None)
    time.sleep(0.5)
    user.PostMessageW(icon(), 0x8001, 0, 0)
    check("a program can still ask where the taskbar is", wait(lambda: "taskbar 1 3 11 22 33 44" in said("icon")), said("icon"))
    wait(lambda: "place" in said("icon"))
    theirs = user.FindWindowExW(None, ours(), "Shell_TrayWnd", None)
    for where in (-2, 1):  # Windows does that when a window covers the screen
        user.SetWindowPos(theirs, where, 0, 0, 0, 0, 0x13)
    user.PostMessageW(icon(), 0x8001, 0, 0)
    check("also when that one isn't over all others", wait(lambda: said("icon").count("taskbar 1 3 11 22 33 44") == 2) and user.IsWindow(main()), said("icon"))
    user.SetWindowPos(theirs, -1, 0, 0, 0, 0, 0x13)
    front("B")  # then ours goes before it again
    check("ours comes first again", wait(lambda: user.FindWindowW("Shell_TrayWnd", None) == ours()))
    r, at = outer(bar()), [int(n) for n in said("icon").split("place ")[1].split("\n")[0].split()]
    check("and where its icon is", r[0] < at[0] < at[2] < r[2] and r[1] <= at[1] < at[3] <= r[3], (at, r))
    picture(bar(), "tray.png")
    here_ = ((at[1] + at[3]) // 2 - r[1]) << 16 | ((at[0] + at[2]) // 2 - r[0])
    user.PostMessageW(bar(), 0x0202, 0, here_)
    check("a click reaches the program", wait(lambda: "click 202 7" in said("icon") and "click 400 7" in said("icon")), said("icon"))
    user.PostMessageW(bar(), 0x0205, 0, here_)
    check("a right-click asks for its menu", wait(lambda: "click 7b 7" in said("icon")), said("icon"))
    opened.append(start(python, here / "icons.py", "icon", logs["other"]))
    check("a second program gets one as well", wait(lambda: "notify 4 1" in said("other")), said("other"))
    kernel.TerminateProcess(opened[-1].process, 1)
    time.sleep(0.5)
    user.PostMessageW(icon(), 0x8002, 0, 0)
    check("removing it reaches Windows", wait(lambda: "got 1 2" in said("taskbar") and "notify 2 1" in said("icon")), said("taskbar"))
    before_ = said("icon").count("click")
    time.sleep(0.4)
    for message in (0x0202, 0x0205):
        user.PostMessageW(bar(), message, 0, here_) if message == 0x0202 else None
    time.sleep(0.4)
    check("and it is gone from the bar", said("icon").count("click") == before_ and user.IsWindow(main()), said("icon"))
    user.PostMessageW(user.FindWindowW("FWquiet", None), 0x8003, 0, 0)
    wait(lambda: "notify 1" in said("quiet"))
    time.sleep(0.4)
    user.PostMessageW(bar(), 0x0202, 0, here_)
    check("one that isn't sent again comes with its next change", wait(lambda: "click 202" in said("quiet")), said("quiet"))
    user.PostMessageW(user.FindWindowW("FWquiet", None), 0x0010, 0, 0)
    opened.append(start(python, here / "icons.py", "named", logs["named"]))
    wait(lambda: "notify 4" in said("named"))
    user.PostMessageW(user.FindWindowW("FWnamed", None), 0x8003, 0, 0)
    wait(lambda: "notify 1" in said("named"))
    time.sleep(0.5)
    user.PostMessageW(bar(), 0x0202, 0, here_)
    check("one with a name stays after a change", wait(lambda: "click 202" in said("named")), said("named"))
    opened.append(start(python, here / "icons.py", "many", logs["many"]))
    wait(lambda: "ready" in said("many"))
    time.sleep(0.8)
    picture(bar(), "many.png")
    check("many icons fit", user.IsWindow(main()))
    write(read().replace("right = tray, ", "right = ", 1))
    check("without the item, there is no window for it", wait(lambda: not ours()))
    write(read().replace("right = ", "right = tray, ", 1))
    check("and with it, there is", wait(ours))
    user.PostMessageW(main(), 0x8003, 0, 0)
    check("nothing is left at the end", wait(lambda: not main() and not ours() and user.FindWindowW("Shell_TrayWnd", None)))


def test_options():
    """Settings in a panel: switches, lines to drag and choices, and pages in a list at the side."""
    global BINDS
    write(settings_text + f"""
colors {{
 write = colors.txt, out.txt
}}
item plain {{
 type = option
 height = 60
}}
item a {{
 like = plain
 setting = general.border
 corners = top
}}
item b {{
 like = plain
 setting = general.gaps_in
}}
item c {{
 like = plain
 setting = bar.position
}}
item d {{
 like = plain
 setting = windows.sleep
}}
item e {{
 like = plain
 setting = windows.game_mode
 text = Games
 label = Small words
 corners = bottom
}}
item f {{
 like = plain
 setting = general.terminal
 choices = Mine: my.exe -a, Shell: powershell
}}
item g {{
 like = plain
 text = Somewhere else
 click = terminal
}}
panel set {{
 edge = top
 width = 800
 padding = 10
 gap = 0
 rounding = 0
 tab_list = 200
 tab_size = 50
 tab = One, wifi
 tab_text = Small words
 row = a
 row = b
 row = c
 tab = Two, sun
 tab_apart = true
 row = d
 row = e
 row = f
 row = g
}}
bind = $mod, F1, panel, set
""")
    (folder / "colors.txt").write_text("{mode} {accent} {background}", encoding="utf-8")
    BINDS = BINDS + ["bind = $mod, F1, panel, set"]
    wm = opened.append(start(exe, "-config", conf)) or opened[-1]
    check("starts", wait(main) and wait(bar))
    colours = pathlib.Path(str(state) + ".out.txt")
    check("the colours are written for other programs", wait(lambda: colours.exists() and re.fullmatch("dark [0-9a-f]{6} [0-9a-f]{6}", colours.read_text())))
    said = pathlib.Path(str(state) + ".did")
    did = lambda: said.read_text(encoding="utf-8") if said.exists() else ""
    key("panel, set")
    check("the panel opens", wait(lambda: panel("set")))
    time.sleep(0.8)
    send = lambda what, x, y: user.PostMessageW(panel("set"), what, 0, y << 16 | x)
    click = lambda x, y: (send(0x0200, x, y), send(0x0202, x, y))
    top, right = 20, 760  # the first row, and the end of what is in it
    row = lambda n: top + 60 * n + 30
    screen("options-1.png")
    has = lambda line: any(" ".join(one.split("#")[0].split()) == line for one in read().splitlines())
    click(400, row(0))
    check("a click on a switch turns it off", wait(lambda: has("border = false")), read())
    check("the panel stays open", wait(lambda: panel("set")))
    time.sleep(0.8)
    click(400, row(0))
    check("and on again", wait(lambda: has("border = true")))
    time.sleep(0.8)
    was = read()
    send(0x0201, 500, row(1) + 12)
    time.sleep(0.1)
    send(0x0200, 600, row(1) + 12)
    time.sleep(0.3)
    check("nothing is written while the user drags", read() == was)
    send(0x0202, 600, row(1) + 12)
    changed = lambda: next((int(one.split("=")[1].split("#")[0]) for one in read().splitlines() if one.strip().startswith("gaps_in =")), 0)
    check("but when they let go", wait(lambda: 30 < changed() < 50), changed())
    check("the windows follow", wait(lambda: any(abs(a[0] - b[2] - changed()) <= 1 for a in places().values() for b in places().values())), places())
    time.sleep(0.6)
    click(right - 100, row(2))
    check("a choice moves the bar", wait(lambda: has("position = left") or has("position = top")), [one for one in read().splitlines() if "position" in one])
    time.sleep(0.8)
    write(read().replace("position = left", "position = bottom").replace("position = top", "position = bottom"))
    time.sleep(0.8)
    click(100, 10 + 50 + 15 + 25)
    time.sleep(0.8)
    screen("options-2.png")
    click(right - 20, row(0))
    check("one of Windows", wait(lambda: "windows.sleep 0" in did()), did())
    click(500, row(1))
    time.sleep(1.2)
    check("game mode takes the gaps away", wait(lambda: any(a[0] == b[2] for a in places().values() for b in places().values())), places())
    click(500, row(1))
    time.sleep(1.2)
    click(right - 90, row(2))
    check("own choices", wait(lambda: has("terminal = my.exe -a")), [one for one in read().splitlines() if "terminal" in one])
    time.sleep(0.8)
    key("SUPER, T, terminal")
    check("Win+T opens what was chosen", wait(lambda: "terminal my.exe -a" in did()), did())
    write(re.sub("terminal = .*", "terminal = cmd", read()))
    time.sleep(0.8)
    key("SUPER, T, terminal")
    check("or the old command prompt", wait(lambda: "cmd.exe" in did()), did())
    user.PostMessageW(panel("set"), 0x0100, 0x26, 0)
    time.sleep(0.5)
    now = read()
    click(400, row(0))
    check("the arrows change the page", wait(lambda: has("border = false")), now == read())
    time.sleep(0.8)
    user.PostMessageW(panel("set"), 0x0100, 0x1B, 0)
    check("Escape closes it", wait(lambda: not panel("set")))
    check("still running", user.IsWindow(main()), exit_code(wm))


def test_quick():
    """The quick buttons, lists, messages, favorites and the wheel on the bar."""
    global BINDS
    text = settings_text.replace("position = bottom", "position = left\n    scroll = volume, brightness") + f"""
colors {{
 source = accent
}}
wallpapers {{
 folder = {folder / 'pictures'}
}}
favorite = Notepad
item back {{
 type = text
 text = {{light:Light,Dark}}{{game_mode: game, }}
 col.background = $background
}}
item wide {{
 text = {{volume}}
 every = 1
}}
panel lists {{
 edge = top
 width = 400
 padding = 10
 gap = 10
 rounding = 0
 row = nets
 row = blue
 row = news
}}
item nets {{
 type = networks
 count = 2
 line_height = 50
}}
item blue {{
 type = devices
 count = 3
 line_height = 50
}}
item news {{
 type = notifications
 style = fit
 line_height = 80
}}
panel notes {{
 edge = top
 align = end
 width = 300
 open_on_message = true
 row = notelist
}}
item notelist {{
 type = messages
}}
panel find {{
 edge = bottom
 row = programs
}}
item programs {{
 type = apps
}}
messages {{
 duration = 1500
}}
"""
    acts = ["toggle, wifi", "toggle, bluetooth", "toggle, microphone", "toggle, game_mode", "toggle, do_not_disturb", "colors, toggle", "colors, auto", "panel, lists", "panel, find", "notifications, clear", "brightness, -10"]
    text += "".join(f"bind = CTRL ALT SHIFT, F{i + 1}, {act}\n" for i, act in enumerate(acts))
    write(text)
    BINDS = [line for line in text.splitlines() if line.startswith("bind =")]
    done = lambda: pathlib.Path(str(state) + ".did").read_text() if pathlib.Path(str(state) + ".did").exists() else ""
    choices = lambda: json.loads((folder / "choices.json").read_text()) if (folder / "choices.json").exists() else {}
    wm = opened.append(start(exe, "-config", conf)) or opened[-1]
    check("starts", wait(main) and wait(bar) and wait(apart))
    time.sleep(0.6)

    key("panel, lists")
    wait(lambda: panel("lists"))
    time.sleep(0.8)
    screen("quick-1.png")
    box = lambda: outer(panel("lists"))
    high = lambda: box()[3] - box()[1]
    full = high()
    click = lambda x, y, what=0x0202: user.PostMessageW(panel("lists"), what, 0, y << 16 | x)
    # How far the body is from the edge of its window: there may be a shadow or round corners.
    side = (box()[2] - box()[0] - 400) // 2
    click(side + 100, 10 + 75)
    check("a click on a network connects", wait(lambda: "join Phone of a friend" in done()), done())
    click(side + 370, 10 + 25)
    check("and the button of the one in use disconnects", wait(lambda: "leave Home" in done()), done())
    user.PostMessageW(panel("lists"), 0x020A, 65416 << 16, (box()[1] + 40) << 16 | (box()[0] + side + 100))
    user.PostMessageW(panel("lists"), 0x020A, 65416 << 16, (box()[1] + 40) << 16 | (box()[0] + side + 100))
    time.sleep(0.4)
    click(side + 100, 10 + 75)
    check("the wheel goes down the list", wait(lambda: "join Library" in done()), done())
    click(side + 100, 120 + 75)
    check("a click on a device connects it", wait(lambda: "connect Mouse true" in done()), done())
    click(side + 100, 280 + 40, 0x0205)
    check("a right-click removes a notification", wait(lambda: high() == full - 80), (full, high()))
    click(side + 100, 280 + 40)
    check("a click opens its program", wait(lambda: "notice Mail" in done()), done())
    key("notifications, clear")
    time.sleep(0.6)
    screen("quick-2.png")
    key("toggle, wifi")
    key("toggle, bluetooth")
    time.sleep(0.5)
    screen("quick-3.png")
    key("panel, lists")
    check("the panel closes", wait(lambda: not panel("lists")))

    key("toggle, microphone")
    check("a message comes up", wait(lambda: panel("notes")))
    time.sleep(0.5)
    one = outer(panel("notes"))
    key("toggle, do_not_disturb")
    user.PostMessageW(main(), 0x800F, 0x14, 2)
    time.sleep(0.6)
    check("more of them make it higher", outer(panel("notes"))[3] > one[3] + 60, (one, outer(panel("notes"))))
    screen("quick-4.png")
    one = outer(panel("notes"))
    user.PostMessageW(panel("notes"), 0x0202, 0, 40 << 16 | 60)
    check("a click takes one away", wait(lambda: panel("notes") and outer(panel("notes"))[3] < one[3]), (one, panel("notes") and outer(panel("notes"))))
    check("and they go by themselves", wait(lambda: not panel("notes"), 5))
    seen_ = min(r[0] for r in places().values())
    key("toggle, game_mode")
    check("game mode takes the gaps away", wait(lambda: min(r[0] for r in places().values()) == seen_ - 10 and apart()), (seen_, places()))
    write(text + "# changed\n")
    time.sleep(1)
    check("also after a change in the settings", min(r[0] for r in places().values()) == seen_ - 10, places())
    key("toggle, game_mode")
    check("and gives them back", wait(lambda: min(r[0] for r in places().values()) == seen_), places())

    key("colors, toggle")
    check("light colours are remembered", wait(lambda: choices().get("Mode") == "light"), choices())
    time.sleep(0.8)
    key("colors, toggle")
    check("and dark ones", wait(lambda: choices().get("Mode") == "dark"), choices())
    time.sleep(0.8)
    key("colors, auto")
    check("or neither", wait(lambda: "Mode" not in choices()), choices())

    time.sleep(0.8)
    key("panel, find")
    wait(lambda: panel("find"))
    time.sleep(2.5)
    screen("quick-5.png")
    user.PostMessageW(panel("find"), 0x0100, 0x0D, 0)
    check("a favorite comes first", wait(lambda: "start Notepad" in done()), done())

    r = outer(bar())
    middle = lambda part: int(r[1] + (r[3] - r[1]) * part) << 16 | (r[0] + 5)
    log = lambda: (user.PostMessageW(main(), 0x8005, 0, 0), time.sleep(0.4), pathlib.Path(str(state) + ".txt").read_text(encoding="utf-8"))[2]
    first = log()
    for _ in range(4):  # a touchpad sends small parts
        user.PostMessageW(bar(), 0x020A, 60 << 16, middle(0.4))
    for _ in range(3):
        user.PostMessageW(bar(), 0x020A, 65416 << 16, middle(0.6))
    time.sleep(0.5)
    now = log()
    value = lambda text, name: float(text.split(name + " ")[1].split()[0])
    check("the wheel on one half changes the volume", abs(value(now, "volume") - value(first, "volume") - 0.10) < 0.001, (first[-90:], now[-90:]))
    check("and on the other half the light", abs(value(now, "light") - value(first, "light") + 0.15) < 0.001, (first[-90:], now[-90:]))
    check("still running", user.IsWindow(main()), exit_code(wm))
    print("      memory: %.1f MB" % memory(wm.id)[0])


def test_race():
    """A game begins to fill the screen while windows are on their way."""
    run()
    front("A")
    time.sleep(0.6)
    lost = []
    for i in range(16):
        key("togglesplit")
        time.sleep(0.012 * i)
        fill("A", True)
        time.sleep(0.15)
        if not wait(lambda: seen(all_["A"]) == SCREEN, 2):
            lost.append(f"{12 * i} ms: {seen(all_['A'])}")
        fill("A", False)
        if not wait(apart, 3):
            lost.append(f"{12 * i} ms, afterwards: {places()}")
    check("a game stays full, whenever it starts", not lost, f"{len(lost)} of 16 went wrong: {lost[:4]}")


def test_random():
    """Does things in a random order, and checks after each that all is well."""
    import random
    global all_
    seed = int(os.environ.get("SEED", time.time_ns() % 100000))
    dice = random.Random(seed)
    wm = run()
    space, where, small, large, filled, used = 1, {n: 1 for n in all_}, set(), set(), set(), "A"
    history, left = [], set()  # left: were maximized, and may still be
    front("A")

    def wrong():
        for n, h in all_.items():
            visible = bool(user.IsWindowVisible(h))
            if visible != (where[n] == space):
                return f"{n} is on workspace {where[n]}, and {'visible' if visible else 'hidden'} on {space}"
        here_ = {n: seen(h) for n, h in all_.items() if where[n] == space and not user.IsIconic(h)}
        for n in small:
            if n in here_:
                return f"{n} was minimized, but is back"
        beside = used in here_ and used not in filled | large and not user.IsZoomed(all_[used])
        for n in filled:
            if n in here_ and here_[n] != SCREEN and n == used:
                return f"{n} should fill the screen"
            if n in here_ and here_[n] == SCREEN and beside:
                return f"{n} should be beside {used}"
        if where.get(used) == space and used not in small and used not in here_:
            return f"{used} is in use, but minimized"
        if used in left and used in here_ and user.IsZoomed(all_[used]):
            return ""
        if used in large and used in here_:
            return "" if user.IsZoomed(all_[used]) else f"{used} should be maximized"
        if used in filled and used in here_:
            return ""  # nothing moves behind it
        rest = [(n, r) for n, r in here_.items() if n not in filled or beside]
        if used not in where:
            # It was closed, and on this desktop no other one takes over. Then
            # one that was maximized before may stay like that.
            rest = [(n, r) for n, r in rest if n not in left or not user.IsZoomed(all_[n])]
        for n, r in rest:
            if r[0] < 10 or r[1] < 10 or r[2] > 1590 or r[3] > 852:
                return f"{n} sticks out: {r}"
            for o, q in rest:
                if n != o and r[0] < q[2] and q[0] < r[2] and r[1] < q[3] and q[1] < r[3]:
                    return f"{n} and {o} overlap: {r} {q}"
        room = sum((r[2] - r[0]) * (r[3] - r[1]) for _, r in rest)
        if rest and (beside or not [n for n in filled if where[n] == space]) and room < 0.9 * 1580 * 832:
            return f"only {room / 1580 / 832:.0%} of the screen is used"
        return ""

    def calm():  # nobody can minimize a window that is just on its way there
        time.sleep(0.5)
        return wait(lambda: not wrong())

    end = time.time() + 28
    slowest = 0, "", ""
    steps, letters = 0, iter("DEFGHIJKLMNOPQRSTUVWXYZ")
    while time.time() < end:
        here_ = [n for n in all_ if where[n] == space]
        what = dice.choice("use use use space space move fill fill max minimize restore drag swap split resize close open".split())
        n = dice.choice(here_) if here_ else ""
        done = what + " " + n
        if what == "space":
            space = dice.randint(1, 3)
            done += str(space)
            key(f"SUPER, {space}, workspace")
            here_ = [n for n in all_ if where[n] == space and n not in small]
            if here_:
                time.sleep(0.1)
                used = dice.choice(here_)
                done += ", use " + used
                front(used)
        elif what == "open" and len(all_) < 7:
            new = next(letters, None)
            if not new:
                continue
            done += new
            opened.append(start(python, here / "windows.py", f"FWTEST {new}" + dice.choice(["", "|400x300", "|700x200", "|816x508", "|max"])))
            wait(lambda: new in windows(), 15)
            all_ = {**all_, new: windows()[new]}
            where[new], used = space, new
            time.sleep(0.2)
            front(new)
        elif not n:
            continue
        elif what in ("use", "restore"):
            small.discard(n)
            used = n
            front(n)
        elif what == "move":
            if used not in here_ or used in small:
                continue
            space = dice.randint(1, 3)
            done = f"move {used} {space}"
            key(f"SUPER SHIFT, {space}, movetoworkspace")
            where[used] = space
        elif what == "fill" and n in filled:
            filled.discard(n)
            fill(n, False)
        elif what == "fill" and n == used and n not in small | large and calm() and not user.IsIconic(all_[n]) and not user.IsZoomed(all_[n]):
            fill(n, True)
            filled.add(n)
        elif what == "max" and n == used and n not in filled | small and (history[-1:] == ["max " + n] or calm()):
            key("fullscreen")
            large.symmetric_difference_update({n})
        elif what == "minimize" and n not in filled and calm() and not user.IsIconic(all_[n]):
            user.ShowWindow(all_[n], 6)
            small.add(n)
            if n in large:
                large.discard(n)
                left.add(n)
        elif what == "drag" and n == used and n not in filled | large | small:
            drag(n, *(dice.randint(-150, 150) for _ in range(4)))
        elif what in ("swap", "split", "resize") and used in here_ and used not in small | filled | large:
            done = what + " " + used
            key({"swap": "movewindow, " + dice.choice("lrud"), "split": "togglesplit", "resize": dice.choice(["minus", "equal"])}[what])
        elif what == "close" and len(all_) > 2:
            user.PostMessageW(all_.pop(n), 0x0010, 0, 0)
            for group in (small, large, filled, left):
                group.discard(n)
            where.pop(n)
        else:
            continue
        # One that isn't used gets its place again. But it can stay maximized if
        # the user is back in no time, or if a game covered it.
        left |= {n for n in large if where[n] == space and n != used}
        large -= left
        history.append(done)
        steps += 1
        if dice.random() < 0.3:
            continue  # the next one comes before this one is done
        begin = good = time.time()
        problem = ""
        left = {n for n in left if n in all_ and (where[n] != space or user.IsIconic(all_[n]) or user.IsZoomed(all_[n]))}
        while time.time() - good < 0.25:  # it has to be right, and stay right
            now = wrong()
            if now:
                problem, good = now, time.time()
            if time.time() - begin > 6:
                check(f"seed {seed}, step {steps}: {' / '.join(history[-9:])}", False, f"{now or problem}\n      {places()}")
                return
            time.sleep(0.02)
        if good - begin > slowest[0]:
            slowest = good - begin, done, problem
    check(f"seed {seed}: {steps} random steps", True)
    print(f"      the slowest took {slowest[0]:.2f} s: {slowest[1]} ({slowest[2]})")
    key("panic")
    check("and in the end everything is back", wait(lambda: all(user.IsWindowVisible(h) for h in all_.values()) and all(outer(all_[n]) == before[n] for n in "ABC" if n in all_ and n not in filled | small)), (places(), before))


test_random1 = test_random2 = test_random3 = test_random4 = test_random


def test_spaces():
    wm = run()
    shown = lambda: "".join(n for n in "ABC" if user.IsWindowVisible(all_[n]))
    front("A")
    wait(lambda: biggest() == "A")
    key("SUPER, 2, workspace")
    check("workspace 2 is empty", wait(lambda: shown() == ""), shown())
    key("SUPER, 1, workspace")
    check("workspace 1 has everything", wait(lambda: shown() == "ABC" and apart() and biggest() == "A"), (shown(), places()))
    front("B")
    wait(lambda: biggest() == "B")
    key("SUPER SHIFT, 2, movetoworkspace")
    check("a window can move to workspace 2", wait(lambda: shown() == "B" and area("B") > 0.95 * 1580 * 832), (shown(), places()))
    time.sleep(0.4)
    picture(bar(), "bar-spaces.png")
    key("SUPER, 1, workspace")
    check("the others share the room it left", wait(lambda: shown() == "AC" and area("A") + area("C") > 0.95 * 1580 * 832), (shown(), places()))
    # A program that needs a moment when it comes back keeps its place. This one
    # sleeps alone, the others are there at once.
    # It belongs beside C, needs much room like Discord, and A is in use.
    front("C")
    time.sleep(0.4)
    alone = start(python, here / "windows.py", "FWTEST D|500x500")
    opened.append(alone)
    wait(lambda: "D" in windows(), 15)
    all_["D"] = windows()["D"]
    wait(lambda: user.IsWindowVisible(all_["D"]) and apart())
    time.sleep(0.8)
    front("A")
    time.sleep(0.8)
    here_now = lambda: {n: seen(all_[n]) for n in "ACD"}
    stood, owner = here_now(), w.DWORD()
    user.GetWindowThreadProcessId(ctypes.c_void_p(all_["D"]), ctypes.byref(owner))
    kernel.OpenProcess.restype = ctypes.c_void_p
    slow = kernel.OpenProcess(0x0800, False, owner.value)
    for pause in (0.2, 0.7, 1.6):
        key("SUPER, 3, workspace")
        wait(lambda: shown() == "" and not user.IsWindowVisible(all_["D"]))
        time.sleep(0.5)
        ntdll.NtSuspendProcess(w.HANDLE(slow))
        key("SUPER, 1, workspace")
        time.sleep(pause)
        asleep = shown() == "AC" and not user.IsWindowVisible(all_["D"])
        check(f"nobody takes its place in these {pause} s", here_now() == stood, (stood, here_now()))
        ntdll.NtResumeProcess(w.HANDLE(slow))
        check(f"one that is {pause} s late keeps its place", asleep and wait(lambda: here_now() == stood and user.IsWindowVisible(all_["D"])) and (time.sleep(0.6) or here_now() == stood), (asleep, stood, here_now()))
    user.PostMessageW(all_.pop("D"), 0x0010, 0, 0)
    before.pop("D", None)
    wait(lambda: shown() == "AC" and area("A") + area("C") > 0.95 * 1580 * 832)
    for n in "212121":  # quickly back and forth
        key(f"SUPER, {n}, workspace")
        time.sleep(0.03)
    time.sleep(1.5)
    check("switching fast doesn't mix them up", shown() == "AC", shown())
    front("B")  # as after a click on a notification
    check("it goes where the window is", wait(lambda: shown() == "B"), shown())
    kernel.TerminateProcess(wm.process, 1)
    check("after a crash, all windows are back", wait(lambda: shown() == "ABC" and all(outer(all_[n]) == before[n] for n in "ABC")), (shown(), places()))


try:
    assert wait(lambda: len(windows()) == len(names), 20), "the test windows didn't open"
    time.sleep(0.5)
    all_ = windows()
    before = {n: outer(h) for n, h in all_.items()}
    globals()["test_" + part]()
except Exception:
    failed += 1
    traceback.print_exc()
finally:
    for p in opened:
        kernel.TerminateProcess(p.process, 0)
    # What the program itself started here would stay for ever, with nobody to see it.
    others = set()

    @ctypes.WINFUNCTYPE(w.BOOL, ctypes.c_void_p, ctypes.c_void_p)
    def whose(window, _):
        owner = w.DWORD()
        user.GetWindowThreadProcessId(ctypes.c_void_p(window), ctypes.byref(owner))
        others.add(owner.value)
        return True

    kernel.OpenProcess.restype = ctypes.c_void_p
    for _ in range(2):
        user.EnumDesktopWindows(ctypes.c_void_p(desktop), whose, None)
        for one in others - {0, os.getpid()}:
            if handle := kernel.OpenProcess(1, False, one):
                kernel.TerminateProcess(handle, 0)
                kernel.CloseHandle(ctypes.c_void_p(handle))
        time.sleep(0.2)
    user.CloseDesktop(desktop)
    if not failed:
        time.sleep(0.1)
        shutil.rmtree(folder, ignore_errors=True)
sys.exit(failed > 0)
