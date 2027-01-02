# voidtile

A window manager for Windows 11, in the style of Hyprland. Your windows share
the screen by themselves, and never lie on top of each other.

```
+--------------+--------------+      +--------------+--------------+
|              |     chat     |      |              |     chat     |
|     code     +--------------+ ---> |     code     +------+-------+
|              |    music     |      |              | music| files |
+--------------+--------------+      +--------------+------+-------+
                             you open files
```

![voidtile with the look of moonveil](https://github.com/Supernova1029/moonveil/raw/main/screenshots/dashboard.png)

*This is voidtile with [moonveil](https://github.com/Supernova1029/moonveil), a look that you can add.
Without it, there is a plain bar.*

- **New windows open beside the one you use**, and the others stay where they
  are.
- **New windows are in their place at once**, not first somewhere else.
- **Nothing overlaps**, also with programs that can't get very small. What
  doesn't fit waits, and `Alt+Tab` brings it back.
- **Workspaces**: `Win+1` to `Win+9`.
- **Its own taskbar**, which you can put on any side and change completely.
  Or keep the one of Windows.
- **Your own desktop**: buttons, rings, sliders and the output of your own
  commands, on the bar or in panels that slide out of the edges. Search for
  programs, choose wallpapers, and take the colours from them. All in the
  settings file, and off until you want it.
  [How that works](docs/configuration.md#items-what-is-on-the-bar)
- **One short settings file**, written like the one of Hyprland. The usual
  shortcuts are built in, and the most used settings are also in a window with
  sliders.
- **Small**: one file of about 2 MB, written in Rust, nothing to install.
- **No parts of Windows in between**: its own Start menu, Alt+Tab, volume, quick
  settings, notifications and power menu, while it runs.
- **A way back**: `Ctrl+Alt+Backspace` puts every window and the Windows
  taskbar back where they were. If voidtile crashes, a small helper does it.

This is an early version.

## Start

Download `voidtile.exe` from the [latest release](https://github.com/Supernova1029/voidtile/releases/latest).
It isn't signed, so Windows may warn you the first time: choose *More info* and
then *Run anyway*, or build it yourself as described below.

1. Start `voidtile.exe`. The Windows taskbar makes place for ours, and your
   windows line up.
2. Open another program, and it gets a place of its own.
3. Press `Ctrl+Alt+S` for the settings.

To stop, press `Ctrl+Alt+Backspace`, or right-click the bar.

| Shortcut | |
| --- | --- |
| Win+1 to Win+9 | go to that workspace |
| Win+Shift+1 to 9 | take the window there |
| Win+arrow | go to the window on that side |
| Win+Shift+arrow | move the window |
| Ctrl+Alt+= and Ctrl+Alt+- | wider, narrower |
| Ctrl+Alt+Shift+= and Ctrl+Alt+Shift+- | higher, lower |
| the Windows key | search and start programs |
| Alt+Tab | go to another window |
| Win+Tab | all windows |
| Win+A | Wi-Fi, Bluetooth, volume and more |
| Win+N | notifications and the calendar |
| Win+X | lock, sleep, restart, shut down |
| Win+D | Discord, over everything, or away again |
| Win+S | an extra workspace over this one |
| Win+F | the whole screen, or not |
| Win+T | PowerShell, or the terminal that you choose in the settings |
| Ctrl+Alt+F | cover the other windows, or not |
| Ctrl+Alt+J | above each other instead of beside, or back |
| Ctrl+Alt+V | let this window float, or not |
| Win+Q or Ctrl+Alt+Q | close the window |
| Win+B | bring back a minimized window. Or click its button on the bar |
| Ctrl+Alt+P | pause |
| Ctrl+Alt+S | settings |
| **Ctrl+Alt+Backspace** | **put everything back and quit** |

With the mouse, hold the Windows key and drag anywhere in a window: the left
button moves it, the right one changes its size. Dragging the edge or the title
works too.

There is a second layout, where the window in use grows and the others make
room: `layout = follow`.

**[All settings and shortcuts](docs/configuration.md)**

## If something goes wrong

If the Windows taskbar doesn't come back, run `voidtile.exe restore`.
Restarting the PC brings it back too.

If voidtile crashes, the reason is in `crash.txt`, next to `voidtile.conf`. After
the next start that is called `crash-before.txt`.

`voidtile.exe quit` stops it, and `voidtile.exe reload` reads the settings again.

**For scripts:** `voidctl.exe` tells voidtile what to do and what is going on, as
in `voidctl dispatch workspace 2` or `voidctl clients`. It is optional. See
[the commands](docs/configuration.md#voidctl-commands-for-scripts).

**One shortcut for on and off:** `voidtile.exe toggle` starts it, or stops it if
it runs. Make a shortcut to that in the Start menu folder, and give it a key
under *Properties > Shortcut key*.

## Build it yourself

You need [Rust](https://rustup.rs), and nothing else.

```
rustup toolchain install stable-gnu
cargo +stable-gnu build --release
cargo +stable-gnu test
python test/desktop_test.py
```

The program is then in `target\release\voidtile.exe`.

The last command tests the finished program with real windows, on an invisible
desktop. It doesn't touch yours.

## Licence

[MIT](LICENSE)
