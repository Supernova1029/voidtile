"""Opens plain windows for desktop_test.py: windows.py TITLE [TITLE ...]

A title can end with |600x300 for the smallest size
with |stays to come back whenever it is hidden,
with |wild to fight for the whole screen,
with |max to start maximized, and with |full to fill the screen like a game.
"""
import ctypes
import sys
import tkinter

root = tkinter.Tk()
root.withdraw()
for i, title in enumerate(sys.argv[1:]):
    title, *more = title.split("|")
    window = tkinter.Toplevel(root)
    window.title(title)
    window.geometry(f"420x300+{80 + 60 * i}+{80 + 50 * i}")
    for one in more:
        if one == "max":
            window.state("zoomed")
        elif one == "full":
            window.attributes("-fullscreen", True)
        elif one == "wild":
            def fight(window=window):
                window.attributes("-fullscreen", True)
                handle = ctypes.windll.user32.GetParent(window.winfo_id())
                ctypes.windll.user32.SetWindowPos(handle, 0, 0, 0, 1600, 900, 0x14)
                window.after(20, fight)
            window.after(500, fight)
        elif one == "stays":
            def again(window=window):
                handle = ctypes.windll.user32.GetParent(window.winfo_id())
                if not ctypes.windll.user32.IsWindowVisible(handle):
                    ctypes.windll.user32.ShowWindow(handle, 4)
                window.after(20, again)
            window.after(500, again)
        else:
            window.minsize(*map(int, one.split("x")))
    window.protocol("WM_DELETE_WINDOW", window.destroy)
root.mainloop()
