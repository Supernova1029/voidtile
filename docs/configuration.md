# Configuration

Everything is in one text file, written like the one of Hyprland:

```
%APPDATA%\voidtile\voidtile.conf
```

To open it, right-click the bar and choose **Open voidtile.conf**. Save it and
the changes apply at once, also in files that it reads with `source`. You don't
have to restart anything.

The most used settings are also in a window with sliders: press
`Ctrl+Alt+S`. It writes to the same file and keeps your comments. If a file from
`source` says something else, it adds the setting at the end, so that yours counts.

**If you make a mistake**, the bar shows a red message with the file and line.
Click it to open the file. The wrong line is skipped, and the rest still works.

- [How the file is written](#how-the-file-is-written)
- [general: layout, gaps and borders](#general-layout-gaps-and-borders)
- [In the place of Windows](#in-the-place-of-windows)
- [follow: the layout that grows](#follow-the-layout-that-grows)
- [animations](#animations)
- [bar: the taskbar](#bar-the-taskbar)
- [Items: what is on the bar](#items-what-is-on-the-bar)
- [Panels that slide out](#panels-that-slide-out)
- [frame: around the screen](#frame-around-the-screen)
- [colors: that fit together](#colors-that-fit-together)
- [Several files](#several-files)
- [bind: shortcuts](#bind-shortcuts)
- [windowrule: what some programs do](#windowrule-what-some-programs-do)
- [exec-once: start programs](#exec-once-start-programs)
- [on: when something happens](#on-when-something-happens)
- [voidctl: commands for scripts](#voidctl-commands-for-scripts)
- [Examples](#examples)
- [What is different from Hyprland](#what-is-different-from-hyprland)

## How the file is written

```ini
# This is a comment.

$mod = CTRL ALT            # a word to use again further down

general {                  # a section
    gaps_in = 8            # a setting
}

bind = $mod, Q, killactive # a shortcut
```

- A setting that you leave out keeps its normal value.
- The usual shortcuts come from the line `source = builtin:shortcuts`. A `bind` of
  yours on the same keys counts more, wherever it stands. To take one away, write
  `unbind = SUPER, Q` below that line. Without the line, only your own exist, and
  those of [our own Start menu and the like](#in-the-place-of-windows).
- Sizes are in pixels, and grow along if Windows is set to 125 % or 150 %.
- Colours are written as `rgb(4c9aff)`. `#4c9aff` works too.

## general: layout, gaps and borders

| Setting | Normally | What it does |
| --- | --- | --- |
| `layout` | `dwindle` | `dwindle` or `follow`, see below |
| `replace` | `all` | Which parts of Windows we have our own for, see [In the place of Windows](#in-the-place-of-windows) |
| `terminal` | `powershell` | What `Win+T` opens: `powershell`, `cmd`, or a command such as `wt.exe -p Ubuntu`. The first two open in Windows Terminal if you have it |
| `title_buttons` | `true` | `false`: hide minimize, maximize and close at the top right of windows. See [below](#windows-without-buttons) |
| `desktop_icons` | `false` | `true`: show the shortcuts on the wallpaper. They are only hidden, and come back when you quit |
| `gaps_in` | `8` | Space between windows, 0 to 200 |
| `gaps_out` | `10` | Space around the edge of the screen, 0 to 200 |
| `gaps_single` | | The same if there is only one window. Normally as `gaps_out` |
| `gaps_special` | `40` | The same for a [special workspace](#special-workspaces), 0 to 300 |
| `dim_special` | `20` | How much darker everything behind a special workspace gets, in percent, 0 to 90 |
| `min_width` | `300` | No window gets narrower than this, 100 to 2000. What then doesn't fit has to wait, and `Alt+Tab` brings it back |
| `min_height` | `200` | The same for the height, 60 to 2000 |
| `border` | `true` | A coloured line around windows |
| `col.active_border` | `rgb(4c9aff)` | Its colour for the window in use |
| `col.inactive_border` | `rgb(3b4252)` | Its colour for the others |
| `rounding` | `true` | Round corners. Windows makes them 8 pixels. A number from 2 to 40 makes them rounder; that is for a normal wallpaper, not for one that moves |
| `follow_mouse` | `false` | `true`: the window under the mouse is the one in use. `false`: you have to click it |
| `scale` | `100` | Makes all sizes and words in these files larger or smaller, in percent, 50 to 300 |
| `text_smoothing` | `color` | `gray`: words without the coloured edges that Windows gives them |

**`dwindle`** works as in Hyprland. A new window splits the place of the one in
use in two. Going to another window doesn't move anything.

- A new window opens beside the one in use: that one is split in two, and the
  others stay where they are. Only if that would leave just a strip, the nearest
  one with more room is split, or they are arranged anew.
- It can't be seen before it is in its place. Programs that are slow to move are
  hidden until then, for 1.5 seconds at most.
- Drag the edge of a window: only that edge moves, and its neighbour gives or
  gets the room.
- Drag a window by its title onto another one. In the middle they change
  places. Near an edge it goes on that side.

**`follow`** is our own: the window in use grows, see the next part.

### Windows without buttons

With `title_buttons = false`, minimize, maximize and close at the top right of
windows can't be seen or clicked. Use `Win+Q` to close a window and `Win+F` for
the whole screen. The rest of the title stays, because many programs have their
tabs there. When voidtile quits, the buttons are back.

Most programs tell where their buttons are. For one that doesn't, say how wide
and high that corner is, in pixels:

```ini
general {
    title_buttons = false
}

app_buttons = discord, 106 32
```

Windows never lie on top of each other. Some programs can't get very small:
Discord needs a width of 816. They get what they need. If there is no room for
all, the ones that you haven't used for the longest time have to wait. `Alt+Tab`
brings one back, and it comes by itself when there is room again.

If you maximize a window, it covers the others until you go to another one.

Games and videos that fill the whole screen stay like that while you use them.
When you go to another window on the same screen, the game becomes a small one
beside it, and when you go back to the game it fills the screen again. A game
that doesn't want to be small stays behind the others. Games belong to a
workspace like other windows, so `Win+2` takes you away from one and `Win+1`
back to it.

## In the place of Windows

While voidtile runs, it has its own version of what Windows shows around your
programs. Nothing of Windows is changed or removed: quit, and it is all back.

```ini
general {
    replace = all          # or none, or a list such as: start, switcher
}
```

| Name | Instead of | Opens with | Panel |
| --- | --- | --- | --- |
| `start` | the Start menu and the search | the Windows key, `Ctrl+Escape`, or a click on the Windows sign | `start` |
| `switcher` | the windows of `Alt+Tab` and `Win+Tab` | the same keys | |
| `volume` | the volume that comes up | the volume keys | `volume` |
| `quick` | quick settings | `Win+A`, or a click on the signs beside the clock | `quick` |
| `notifications` | the pop-ups, the list and the calendar | `Win+N`, or a click on the clock | `news` and `notes` |
| `power` | the menu of `Win+X` | `Win+X` | `session` |

**Changing windows:** hold `Alt` and press `Tab`. The arrows work too, `Delete`
closes a window, and `Escape` stops. `Win+Tab` stays open, so you can also use the
mouse: click a window to go there, or click it with the middle button to close it.
Windows that are in another workspace show the number of that one.

**Your own:** they are panels like all others. A few settings change one of them:

```ini
panel start {
    width = 700
}
```

With a `row` of its own, a panel with that name takes its place, and nothing of ours
is left. The same goes for shortcuts: a `bind` on the same keys goes first, and
`unbind = ALT, tab` gives a key back to Windows. If you have a panel with
`open_on_volume` or `open_on_message`, ours stays away.

The item `quick` for the bar shows the network, the volume and the battery.

**Good to know**

- Windows asks once whether voidtile may read notifications. If you say no, you
  see those of Windows. A pop-up with buttons, such as a call, shows without
  them: click it to go to the program.
- If a program that runs as administrator is in front, Windows doesn't tell us
  about keys. Then you see the Alt+Tab of Windows.
- `Win+L`, `Win+V`, `Win+.` and `Win+Shift+S` still are those of Windows.
- The real Start menu opens with a right-click on the Windows sign on the bar.

## follow: the layout that grows

These are only for `layout = follow`. The window in use grows on the side where
it already is. The others share a narrow column on the other side.

| Setting | Normally | What it does |
| --- | --- | --- |
| `size` | `68` | How much of the screen the window in use gets, in percent, 30 to 90 |
| `delay` | `120` | How long to wait before it grows, in milliseconds, 0 to 5000. Higher is calmer when you switch a lot |
| `column` | `4` | How many small windows go in one column before a second one starts, 1 to 20 |

You can also drag the edge of the big window. That lasts until you change
`size` or quit.

## animations

| Setting | Normally | What it does |
| --- | --- | --- |
| `enabled` | `true` | Windows glide to their places. `false`: they jump |
| `duration` | `180` | How long that takes, in milliseconds, 0 to 2000 |

| `panel_duration` | | The same for panels, 0 to 3000. Normally a bit longer than `duration` |
| `curve` | | How panels move, in four numbers as in Hyprland and CSS. `0.38, 1.21, 0.22, 1` goes a bit too far and comes back |

Each movement can have its own time and curve, written as in Hyprland:

```ini
animations {
    bezier = quick, 0.05, 0.7, 0.1, 1
    animation = workspaces, 1, 5, quick, slide
    animation = windowsIn, 1, 3, default, popin 80%
    animation = border, 0
}
```

`bezier` gives a curve a name. After `animation` come: what moves, `1` for on or
`0` for off, how long in tenths of a second, the curve (`default` for the usual
one), and the style.

| What | Styles | |
| --- | --- | --- |
| `windowsIn` | `popin 87%`, `fade`, `slide`, `slide left` | A new window grows into its place from this size, fades in, or comes from the nearest side of the screen or the one you name: `left`, `right`, `top` or `bottom`. Without this line it is there at once |
| `windowsMove` | | Windows go to another place |
| `windows` | | Both of these |
| `workspaces` | `slide`, `slidevert`, `fade`, `slidefade 15%`, `slidefadevert 15%` | You go to another workspace |
| `specialWorkspace` | the same | A special workspace comes or goes |
| `border` | | The border changes its colour |

When workspaces slide or a new window comes in, you see live pictures of the
windows. So this stays smooth even if a program is slow.

A program that draws itself slowly gets fewer steps, so it still arrives in
time.

## bar: the taskbar

| Setting | Normally | What it does |
| --- | --- | --- |
| `mode` | `own` | `own`: our bar instead of the one of Windows. `windows`: keep the one of Windows. `none`: no bar at all |
| `position` | `bottom` | `bottom`, `top`, `left` or `right` |
| `size` | `38` | How thick it is, 20 to 200 |
| `left` | `start, workspaces` | What is at the beginning, in this order |
| `center` | | What is in the middle |
| `right` | `ram, battery, clock` | What is at the end, in this order |
| `clock` | `%H:%M` | How the time is written, see below |
| `font` | `Segoe UI` | Any font on your PC |
| `font_size` | `10` | 6 to 40 |
| `rounding` | `8` | How round the buttons are, 0 to 60 |
| `margin` | `4` | Room between the items and the ends of the bar, 0 to 60 |
| `scroll` | `none` | What the wheel changes where no item uses it: `workspaces`, `volume` or `brightness`. With two, such as `volume, brightness`, each has half of the bar |
| `center_in` | `bar` | `free`: the middle is that of the room between left and right |
| `icon_font` | Segoe Fluent Icons | The font that icons come from |
| `col.background` | `rgb(161a22)` | |
| `col.text` | `rgb(e6e9ef)` | |
| `col.active` | `rgb(2f5fb3)` | The button of the window in use |
| `col.inactive` | `rgb(252b37)` | The other buttons |

What you can put in `left`, `center` and `right`:

| Item | What it is |
| --- | --- |
| `start` | Opens the Start menu |
| `workspaces` | The numbers of the workspaces with windows. Click to go there |
| `windows` | A button for each window that you can't see: minimized, or waiting for room. Click to bring it back, middle click to close it. With `show = all` in its [item](#items-what-is-on-the-bar), all windows of the workspace have one |
| `clock` | The time |
| `ram`, `cpu` | How full the memory is, and how busy the processor |
| `battery` | Charge. A + means it is plugged in. Hidden on a PC without a battery |
| `volume` | Scroll to change it, click for silence |
| `network` | The name of the network. Click for the settings of Windows |
| `title` | The title of the window in use |
| `song` | What is playing. Click to pause |
| your own | See [Items](#items-what-is-on-the-bar) |

Right-click the bar for the menu. The icons of programs in the background are
not on our bar yet. `Win+A` opens Wi-Fi and volume, and `Win+N` opens
notifications.

**The clock:** `%H` hour (24), `%I` hour (12), `%M` minutes, `%S` seconds,
`%p` AM or PM, `%a` Mon, `%A` Monday, `%d` day, `%m` month, `%b` Jan,
`%B` January, `%e` day without a zero, `%y` 26, `%Y` 2026. So `%a %d %b  %H:%M` gives
`Thu 31 Dec  09:05`. With seconds, the bar wakes up every second.

## Items: what is on the bar

Everything on the bar is an item. There are ready ones, you can change those,
and you can make your own.

```ini
item hello {
    icon = heart
    text = {user}, it is {time:%H:%M}
    click = exec, notepad.exe
}
bar {
    left = start, workspaces, windows    # with buttons for minimized windows
    center = hello
    right = cpu, ram, volume, clock
}
```

A block with the name of a ready item changes only what you write in it:

```ini
item workspaces {
    style = icons
    count = 5
}
```

| Setting | What it does |
| --- | --- |
| `type` | What kind of item it is, see below. Normally `text` |
| `text` | The words. `\n` starts a new line. An item hides if the first thing it asks for is empty, such as the battery on a PC without one |
| `text_side` | Other words for when the bar is `left` or `right`, where there is little room |
| `icon` | A sign in front of the words, see below |
| `label` | Small words under those of a `ring` |
| `value` | What a `ring`, `line` or `slider` shows: `cpu`, `cpu_temp`, `gpu`, `gpu_temp`, `ram`, `disk`, `battery`, `volume`, `brightness` or `song_time` |
| `value2`, `text2`, `label2` | The second measurement of a ring with `style = double`, and its words |
| `active` | The item is lit up in `col.active` if this isn't empty, such as `active = {wifi_on}` |
| `like` | Begins as another item, which has to stand above. What follows changes it. Saves writing the same lines again |
| `show` | For `windows`: `hidden`, only those that you can't see, or `all` |
| `setting` | For `option`: which one, see [below](#settings-in-a-panel) |
| `choices` | For `option`: other choices, such as `choices = Mine: C:\my.exe, PowerShell: powershell` |
| `corners` | Which corners are round: `all`, `top`, `bottom` or `none`. So rows can look like one piece |
| `hide` | For `tray`: programs to leave out, such as `hide = steam, discord` |
| `when` | The item is only there if this isn't empty, such as `when = {brightness}` |
| `file` | The picture of a `picture` |
| `click`, `right_click` | What a click does: any action from [bind](#bind-shortcuts), such as `panel, music` |
| `scroll_up`, `scroll_down` | The same for the wheel of the mouse |
| `hover` | The name of a panel that opens next to the item when the mouse is over it |
| `items` | What is in a `group`, in this order |
| `style` | For `workspaces`: `numbers`, `dots`, `icons` of the programs in them, or `signs`, see below. For a `ring`: `double`. For a `cover`: `bars`, that move with the sound. For a `slider`: `handle`. For `apps`: `fit`, not higher than what was found |
| `icon_full`, `icon_empty`, `icon_here` | For `signs`: the sign of a workspace with windows, without, and of the one on the screen. Without `icon_empty` it is a dot |
| `first` | For `tray`: programs that come first, such as `first = discord, spotify` |
| `signs` | For `workspaces` with `style = signs`: how many programs get a sign in each one, at most |
| `count` | For `workspaces`: always show the first few. For `tray`: how many places it has. If there are more icons, the last place shows the next ones, with the `icon` that you choose there. For `apps` and `wallpapers`: how many to show |
| `run` | A command. What it prints is `{output}` in the text. If it fails, it is tried again after a minute |
| `every` | How many seconds until it looks again, normally 10 |
| `width`, `height` | A fixed size, instead of what it needs |
| `padding` | Room around the words, normally 9. A `group` or `column` has none until you say so |
| `gap` | Room between what is in a `group` or `column` |
| `grow` | `true`: takes what is left in a `column` |
| `align` | `left`, `center` or `right`, in a panel |
| `thickness` | Of a `ring`, `line`, `slider` or `cover` |
| `font`, `weight` | Another font for this one, and how bold: 100 to 900 |
| `icon_size`, `label_size` | Like `font_size`, for the icon and the small words |
| `line_height` | Of a line in `apps` and in the other lists |
| `font_size`, `bold`, `rounding` | |
| `rotate` | `true`: write from top to bottom, for a bar at the side |
| `stack` | `true`: the icon above the words, in a panel |
| `col.text`, `col.background`, `col.active`, `col.inactive` | Its own colours |
| `col.icon`, `col.knob`, `col.active_text` | Of the icon, the part of a slider that you drag, and what is on `col.active` |
| `col.second`, `col.second_inactive` | Of the second measurement of a `double` ring |

**Types:**

| Type | What it is |
| --- | --- |
| `text` | Words, an icon or both. With `click` it is a button |
| `ring` | A circle that shows how full something is |
| `line` | The same as a line |
| `slider` | A line that you can drag. Works for `volume`, `brightness` and `song_time` |
| `group` | Items next to each other on one background |
| `column` | Items above each other. Only in a panel |
| `calendar` | A month. The wheel goes to another one. Only in a panel |
| `picture` | A picture from a file, also a GIF that moves. `rounding = 200` makes it a circle |
| `cover` | The picture of the song that plays. With `value = song_time`, a line around it shows how far it is |
| `overview` | Your workspaces as small screens. Click one to go there. Only in a panel |
| `workspaces`, `windows`, `start` | Those of the bar |
| `tray` | The icons of programs in the background, as next to the clock of Windows. They can be clicked in the same way. If there is no room for all, a click on the number at the end shows the others |
| `networks` | Wi-Fi networks. Click one to connect. Only in a panel |
| `devices` | Bluetooth devices that are paired. Only in a panel |
| `notifications` | The notifications that Windows keeps. Click one to open its program, or right-click to remove it. Only in a panel |
| `messages` | Short messages of voidtile, see [below](#messages). Only in a panel |
| `option` | A setting that can be changed, see [below](#settings-in-a-panel). Only in a panel |
| `program` | A real program, built into the panel, see [below](#a-program-in-a-panel). Only in a panel |
| `space` | Nothing, to keep things apart |
| `apps` | Search for programs. Only in a panel |
| `wallpapers` | Choose a wallpaper. Only in a panel |

**Between { and } in a text:** `{time}` or with a pattern `{time:%d %B}`,
`{clock}`, `{output}`, `{cpu}`, `{ram}`, `{ram_used}`, `{ram_free}`, `{disk}`,
`{disk_free}`, `{battery}`, `{charging}`, `{volume}`, `{network}`, `{title}`,
`{app}`, `{workspace}`, `{song}`, `{artist}`, `{song_time}`, `{uptime}`,
`{user}`, `{computer}`, `{system}`, `{uptime_words}`, `{cpu_temp}`,
`{cpu_speed}`, `{gpu}`, `{gpu_temp}`, `{disk_used}`, `{brightness}`,
`{bluetooth}`, `{album}`, `{player}`, `{song_at}`, `{song_length}`.

`{playing}` and `{muted}` are for a choice: `{playing:pause,play}` is the first
one if music plays, and else the second. That works in `icon` too.
The same goes for `{wifi_on}`, `{bluetooth_on}`, `{microphone_on}`,
`{game_mode}`, `{do_not_disturb}`, `{light}` (light colours), `{caps_lock}` and
`{num_lock}`. How many there are: `{notifications}`, `{networks}` and
`{devices}`.

`{song|No music}` says what is after the `|` if there is nothing. `{output:2}`
is the second line of what a command printed. An icon can come from a command
too: `icon = {output:1}`.

The temperatures come from the driver of an AMD or NVIDIA graphics card, and
that of the processor only from AMD. The brightness works on laptops, and on
screens that listen to it (DDC/CI).

**Ready items:** `start`, `workspaces`, `windows`, `clock`, `ram`, `cpu`,
`battery`, `volume`, `network`, `title`, `song`, `power`, `space`, `tray`.

**Icons:** `wifi`, `bluetooth`, `power`, `search`, `settings`, `volume`,
`mute`, `battery`, `play`, `pause`, `next`, `previous`, `lock`, `sleep`,
`restart`, `logout`, `home`, `calendar`, `clock`, `music`, `picture`, `folder`,
`terminal`, `cpu`, `ram`, `disk`, `apps`, `gauge`, `brightness`, `close`,
`user`, `game`, `chat`, `globe`, `heart`, `star`, `desktop`, `moon`, `sun`,
`download`, `camera`, `microphone`, `bell`, `keyboard`, `refresh`, `windows`,
`dashboard`, `colours`, `menu`, `wifi1`, `wifi2`, `wifi3`, `capslock`,
`numlock`, `headphones`, `speaker`, `phone`, `mouse`, `link`, `unlink`,
`microphone_off`, `quiet`, `add`, `clear`. Any other sign of the font *Segoe Fluent Icons*
works by its number, such as `icon = e945`.

**Signs for workspaces:** with `style = signs`, each program has a sign, and
what marks the workspace on the screen slides along. You choose the signs by
the name of the program, and `default` is for all others:

```ini
item workspaces {
    style = signs
    count = 5
    icon_full = star
}
app_icon = default, apps
app_icon = firefox, globe
```

**Fonts that aren't installed:** `font_file = my-font.ttf` lets voidtile use
one. You can write it more than once.

**Your own commands:** this shows how many files are in a folder.

```ini
item files {
    run = dir /b "%USERPROFILE%\Downloads" | find /c /v ""
    text = {output} downloads
    every = 60
}
```

## Panels that slide out

A panel is a box of items that comes out of an edge of the screen. It only
exists while it is open, so it costs nothing before that.

```ini
panel music {
    edge = top
    width = 400
    open_on_hover = true
    row = song
    row = back, pause, forward
}
item back {
    icon = previous
    click = media, previous
}
item pause {
    icon = play
    click = media, play
}
item forward {
    icon = next
    click = media, next
}
bind = $mod, M, panel, music
```

| Setting | Normally | What it does |
| --- | --- | --- |
| `edge` | `top` | `top`, `bottom`, `left`, `right`, or `middle` of the screen |
| `align` | `center` | Where along the edge: `start`, `center` or `end` |
| `row` | | The items next to each other in a row. Write it again for the next row |
| `tab` | | Starts a new page: `tab = Name, icon`. The rows below belong to it. A third part is the icon while that page is open |
| `tab_width`, `tab_height` | | Another size for the page above this line |
| `tab_size` | `52` | How high the names of the pages are, with `tab_font_size` and `tab_icon_size` for what is in there |
| `tab_list` | `0` | The pages stand in a list at the left, that many pixels wide, instead of at the top. `tab_size` is then the height of one |
| `tab_text` | | Small words for the page above this line, in such a list |
| `tab_apart` | `false` | `true`: some room above that page in the list |
| `col.tab_background`, `col.tab_active`, `col.page` | | Behind the pages in the list, behind the open one, and behind what is in a page |
| `col.tab`, `col.tab_line` | | The names of the other pages, and the line below them |
| `width` | `420` | |
| `height` | `0` | `0`: as high as needed |
| `padding`, `gap` | `16`, `10` | Room at the edge, and between the items |
| `rounding` | `20` | |
| `opacity` | `100` | 10 to 100 percent |
| `open_on_hover` | `false` | Opens when the mouse touches the edge there, and closes when it goes |
| `open_on_volume` | `false` | Opens when the volume changes by an item or a shortcut |
| `open_on_message` | `false` | Opens when there is a message, for the type `messages` |
| `hide_after` | `1500` | After how many milliseconds that one closes again |
| `dim` | `0` | How much darker the rest of the screen gets, 0 to 90 percent |
| `col.background`, `col.text` | those of the bar | |

Escape closes a panel, and so does a click somewhere else. The arrows and Tab
go through pages, programs and wallpapers, and Enter chooses.

### A program in a panel

A panel can have the window of a real program in it. It slides out with the
panel, and goes away with it.

```ini
panel spotify {
    edge = right
    width = 1000
    height = 800
    row = player
}
item player {
    type = program
    program = exe:spotify.exe, Spotify
    text = Spotify is starting
}
bind = SUPER, M, panel, spotify
```

`program` says which window (as in a `windowrule`), and what to start if it isn't
there: a name from the Start menu, or a command. That window then has no place
among the tiles. What the item itself shows, such as `text` and `icon`, can be
seen until the program is there.

The program gets the size of the item, and fills the panel if nothing else is in
it. Many programs have a smallest size, so make the panel large enough: Spotify
needs about 800 pixels of the screen. If it has the same colour as the panel, the
two look like one. One window fits in each item, and others of the same program
float. A `windowrule` for the program comes before this.

**Search for programs:** put an item of the type `apps` in a panel, and type.
Type `>` for your own commands, which look like this:

```ini
command = Lock, lock, Lock the screen, power, lock
#         name, icon, what it does,    action
```

**Favorites** come first there. Right-click a program to make it one, or to stop
that. They can also stand in the settings, and so can what you never want to see:

```ini
favorite = Firefox, Discord
hidden_app = Some Program
```

**Wallpapers** come from this folder:

```ini
wallpapers {
    folder = %USERPROFILE%\Pictures\Wallpapers
}
```

## Settings in a panel

An item with `type = option` shows a setting and changes it: a switch, a line to
drag, or a few choices. So you can make a settings window of your own.

```ini
item gaps {
    type = option
    setting = general.gaps_in
    icon = settings
    text = Room between windows
}
```

`text` and `label` are the words, and `icon` the sign in front. An `option` without
a `setting` but with a `click` leads somewhere else, and has an arrow at the end.

**Of voidtile.** They are written to `voidtile.conf`: `general.layout`,
`general.gaps_in`, `general.gaps_out`, `general.follow_mouse`, `general.border`,
`general.title_buttons`, `general.desktop_icons`, `general.replace`, `general.terminal`, `general.scale`,
`follow.size`, `follow.delay`, `animations.enabled`, `animations.duration`,
`bar.mode`, `bar.position`, `bar.size`, `frame.size`, `frame.rounding`,
`messages.duration`, `colors.source`, and `colors.now`: light or dark.

**Of Windows itself.** These stay as you set them, also without voidtile:

| Setting | What it is |
| --- | --- |
| `windows.wifi`, `windows.bluetooth`, `windows.microphone` | On or off |
| `windows.do_not_disturb`, `windows.game_mode` | On or off. Game mode is the one of voidtile |
| `windows.volume`, `windows.brightness` | In percent |
| `windows.apps` | Light or dark programs |
| `windows.transparency` | Glass behind some windows |
| `windows.power_mode` | Save power, balanced or fast |
| `windows.screen_off`, `windows.sleep` | After how many minutes, plugged in or not |
| `windows.mouse_speed`, `windows.mouse_precision`, `windows.scroll_lines` | The mouse |
| `windows.key_delay`, `windows.key_speed` | How keys repeat |

## Quick buttons

An item with `toggle` as its click and `active` to show the state is a button
that turns something on and off:

```ini
item wifi {
    icon = {wifi_on:wifi,close}
    active = {wifi_on}
    click = toggle, wifi
}
```

- **Wi-Fi and Bluetooth** are really off then, for the whole PC.
- **Game mode** takes away movement, gaps, shadows and round corners, until you
  turn it off or voidtile ends.
- **Do not disturb** is the one of Windows.
- **Passwords:** if a network needs one, Windows asks for it. voidtile never sees
  it.
- **Wi-Fi networks:** Windows only shows them to programs that may know where you
  are. If it doesn't allow that yet, the list says so. Click on that.
- **Bluetooth:** headphones and speakers connect with a click. For others, the
  settings of Windows open.

## messages

A short message at the edge of the screen when something changes. There are none
until you make a panel for them:

```ini
panel notes {
    edge = top
    align = end
    width = 340
    open_on_message = true
    row = notelist
}
item notelist {
    type = messages
    count = 4
}
messages {
    show = caps_lock, speakers
}
```

| Setting | Normally | What it does |
| --- | --- | --- |
| `show` | all | `notifications`, `caps_lock`, `num_lock`, `speakers`, `microphone`, `keyboard`, `charging`, `game_mode`, `do_not_disturb`, `colors`, `reload`, `notify` (of [voidctl](#voidctl-commands-for-scripts)), or `none` |
| `duration` | `4000` | How many milliseconds one stays |

A click takes one away. They don't come up over a game.

## frame: around the screen

| Setting | Normally | What it does |
| --- | --- | --- |
| `size` | `0` | How thick it is, 0 to 100. `0`: no frame |
| `rounding` | `0` | How round its inner corners are |
| `shadow` | `0` | A soft shadow on the inside, and below panels, 0 to 40 |
| `col.background` | that of the bar | |

With a frame, the panels grow out of it as if it is one piece. It goes behind
games and videos.

## colors: that fit together

| Setting | Normally | What it does |
| --- | --- | --- |
| `source` | `accent` | `accent`: made from the colour below. `wallpaper`: from the wallpaper, and they change with it |
| `accent` | `rgb(4c9aff)` | |
| `write` | | Two files: `write = mine.txt, %APPDATA%\mine\colors.txt`. The first is copied to the second with the colours filled in, whenever they change: `{accent}` becomes `4c9aff`, and `{mode}` is `light` or `dark`. For a terminal and other programs |
| `mode` | `dark` | `dark`, `light`, or `auto`: light with a light wallpaper |

The action `colors, toggle` goes from dark to light and back. That is remembered
in `choices.json`, next to `voidtile.conf`, and `colors, auto` forgets it.

That gives these colours, which you can use anywhere a colour can stand:
`$background`, `$surface` and `$raised` for what is behind things, `$text` and
`$muted` for words, `$accent` for what stands out, `$onaccent` for words on
that, and `$soft`. There are also `$secondary` and `$tertiary` that go with
`$accent`, `$deep` and `$outline` for lines, and `$error`, which is red.

```ini
colors {
    source = wallpaper
}
general {
    col.active_border = $accent
}
```

## Several files

`source = other.conf` reads another file as if it stood there. It is looked for
next to the file that this stands in. `$here` is the folder of that file, for
pictures and commands: `file = $here\cat.gif`. Names such as `%APPDATA%` and
`%USERPROFILE%` work in every file name.

There is a complete example in the program itself, with a frame, a slim bar and
panels at every side. Put this at the end of `voidtile.conf` to try it:

```ini
source = builtin:drawers
```

You can read it in [examples/drawers.conf](../examples/drawers.conf). To make
it your own, copy that file next to `voidtile.conf` and use
`source = drawers.conf`.

## bind: shortcuts

```
bind = modifiers, key, action, extra
```

**Modifiers:** `CTRL`, `ALT`, `SHIFT`, `SUPER` (the Windows key), with a space
between them.

Windows keeps most shortcuts with `SUPER` for itself. If you use one of those,
such as `Win+2`, voidtile looks at the keys before Windows does. It only looks
for the shortcuts in this file, and stores nothing. It can't do that while a
program that runs as administrator is in front, and never for `Win+L`.

**Keys:** letters, digits, `F1` to `F24`, and `left`, `right`, `up`, `down`,
`return`, `enter`, `space`, `tab`, `escape`, `backspace`, `delete`, `insert`,
`home`, `end`, `pageup`, `pagedown`, `minus`, `equal`, `comma`, `period`,
`slash`, `semicolon`, `grave`, `bracketleft`, `bracketright`, `backslash`,
`apostrophe`, `print`, `pause`, `volumeup`, `volumedown`, `volumemute`.

`SUPER, mouse_down` and `SUPER, mouse_up` are the wheel with the Windows key held
down. `SUPER, super` is the Windows key alone: it counts when you let go of it
and pressed nothing else.

If a shortcut is there twice, the lower one counts. `unbind = SUPER, D` takes one
away.

| Action | Extra | What it does | Normally |
| --- | --- | --- | --- |
| `movefocus` | `l` `r` `u` `d` | Go to the window on that side | Ctrl+Alt+arrow |
| `movewindow` | `l` `r` `u` `d` | Change places with the window on that side | Ctrl+Alt+Shift+arrow |
| `workspace` | `1` to `9`, `+1`, `-1`, `previous` or `empty` | Go to another workspace, the one before, or the first without windows | Win+1 to Win+9 |
| `movetoworkspace` | the same, or `special:name` | Take the window there, and go along | Win+Shift+1 to 9 |
| `movetoworkspacesilent` | the same | Send the window there, and stay here | |
| `togglespecialworkspace` | a name, or nothing | Show or hide a [special workspace](#special-workspaces) | Win+D: Discord, Win+S |
| `resize` | `5`, `-5` | Make the window wider or narrower, in percent of the screen | Ctrl+Alt+= and Ctrl+Alt+- |
| `resizeactive` | `40 0`, `0 -40` | The same in pixels: width and height | Ctrl+Alt+Shift+= and Ctrl+Alt+Shift+- for the height |
| `fullscreen` | | Fill the whole screen, or stop that | Win+F |
| `fullscreen` | `1` | Cover the other windows, but not the bar | Ctrl+Alt+F |
| `pin` | | Keep the window over all others, in every workspace | |
| `pip` | | The same, small and in the corner. For a video | |
| `centerwindow` | | Put a floating window in the middle | |
| `togglesplit` | | Put it above or below its neighbour instead of beside, or back | Ctrl+Alt+J |
| `killactive` | | Close the window | Win+Q, Ctrl+Alt+Q |
| `unminimize` | | Bring back the window that you minimized last. If there is none here, then one of another workspace | Win+B |
| `togglefloating` | | Take the window out of the tiling, or put it back | Ctrl+Alt+V |
| `pause` | | Stop moving windows, or continue | Ctrl+Alt+P |
| `settings` | | Open the settings window | Ctrl+Alt+S |
| `reload` | | Read this file again | |
| `terminal` | | Open the terminal that `general: terminal` names | Win+T, Ctrl+Alt+Enter |
| `app` | a name | Start a program by its name in the Start menu | |
| `exec` | a program | Start a program | |
| `run` | a command | Run a command or a script. Nothing of it can be seen | |
| `focuswindow` | `exe:name.exe`, `title:some words` or `window:number` | Go to that window, wherever it is. If it is in use already, to the next one of that kind | |
| `panel` | the name of a panel | Open or close it | |
| `volume` | `+5`, `-5`, `40` or `mute` | Change the volume, in percent | |
| `media` | `play`, `next`, `previous`, `stop`, `show` or `close` | Control the music. `play` also pauses. `show` goes to the window of the player, and `close` closes it. A browser stays open and only stops | |
| `brightness` | `+5`, `-5` or `40` | Change the light of the screen, in percent | |
| `colors` | `light`, `dark`, `toggle` or `auto` | Light or dark colours. `auto`: what the settings say | |
| `toggle` | `wifi`, `bluetooth`, `microphone`, `game_mode` or `do_not_disturb` | Turn it on or off | |
| `notifications` | `clear` | Remove all of them | |
| `wallpaper` | `next`, `random` or a file | Another wallpaper | |
| `power` | `lock`, `sleep`, `logout`, `restart` or `shutdown` | It doesn't ask first | |
| `startmenu` | nothing, or `windows` | Open our Start menu, or that of Windows | The Windows key |
| `switch` | `next`, `previous` or `all` | Change windows. The first two go on until you let go of the key. `all` stays open until you choose | Alt+Tab, Alt+Shift+Tab, Win+Tab |
| `panic` | | Put every window and the Windows taskbar back, and quit | Ctrl+Alt+Backspace |

If another program already has a shortcut, the bar tells you which line.

> Keep a shortcut for `panic`. It is the quickest way out.

**The mouse:** hold the Windows key and drag anywhere inside a window.

```ini
bindm = SUPER, mouse:272, movewindow
bindm = SUPER, mouse:273, resizewindow
```

`mouse:272` is the left button, `mouse:273` the right one and `mouse:274` the
middle one. `resizewindow` moves the edges that are nearest to the mouse. The
mouse is only looked at while the key is down, so games aren't slowed down. A key
works too: with `bindm = SUPER, Z, movewindow`, hold both and move the mouse.

**Workspaces** are screens that you switch between. For example, a game on 1
and chat on 2. New windows open in the workspace that you see. When you quit,
all windows come back.

### Special workspaces

A special workspace lies over the one that you see, and comes and goes with one
key. That is handy for a chat or for music.

```ini
bind = SUPER, D, togglespecialworkspace, chat
special = chat, exe:discord.exe, Discord
special = chat, exe:whatsapp.root.exe
```

`special` says which programs live there: the name of the workspace, which
window (as in a `windowrule`), and what to start if it isn't there. That is a
name from the Start menu, or a command. When you press the key, these windows go
to the special workspace, wherever they are.

It goes away when you press the key again, click beside it, or go to another
window. Without a `special` line it starts empty, and what you open goes there.
With one, it is only for the programs that it names: others that you open while
you see it, such as a game from Steam, go to the normal workspace.
To have a program always open there, also add
`windowrule = workspace special:chat, exe:discord.exe`.
`movetoworkspace, special:chat` takes the window in use there.

To use the Windows key for everything, as in Hyprland, change the first line to
`$mod = SUPER`. Windows' own shortcuts with those keys then no longer work.

## windowrule: what some programs do

```ini
windowrule = ignore, exe:discord.exe
windowrule = float, title:Calculator
windowrule = workspace 3 silent, exe:spotify.exe
```

- `ignore`: never touch it, and don't show it on the bar.
- `float`: show it on the bar, but let it lie on top wherever you put it.
- `workspace 3`: it always opens in that workspace, and you go there too. With
  `silent` behind it, you stay where you are. `empty` and `special:name` work as
  well.
- `exe:` is the name of the program, as in Task Manager under Details.
- `title:` is any part of the title.

Pop-ups, full-screen games, and windows that can't be resized are left alone
by themselves. So are programs that run as administrator, because Windows
doesn't allow others to move those.

## exec-once: start programs

```ini
exec-once = wt.exe
exec-once = "C:\Program Files\Mozilla Firefox\firefox.exe" https://example.com
```

These start together with voidtile. Put the name in quotes if it has spaces.

## on: when something happens

```
on = event, action, extra
```

This does something by itself: any action from [bind](#bind-shortcuts).

```ini
# videos always fill the whole screen
on = openwindow exe:vlc.exe, fullscreen
# your library of games, when you go to workspace 2
on = workspace 2, exec, steam://open/library
# your own script, each time the colours change
on = colors, run, powershell -File "%USERPROFILE%\colours.ps1"
```

| Event | When | Value |
| --- | --- | --- |
| `openwindow` | A window opened | |
| `closewindow` | It was closed | |
| `activewindow` | You went to another window | |
| `windowtitle` | The title of a window changed | |
| `movewindow` | A window went to another workspace | the workspace, such as `3` or `special:chat` |
| `changefloatingmode` | It left the tiling, or came back | `on` or `off` |
| `fullscreen` | It fills the screen, or stopped that | `2` the whole screen, `1` all but the bar, `0` |
| `pin` | It was pinned, or not any more | `on` or `off` |
| `workspace` | You went to another workspace | its number |
| `activespecial` | A special workspace came or went | its name, or nothing |
| `colors` | The colours are light or dark now | `light` or `dark` |
| `pause` | The tiling was paused, or goes on | `on` or `off` |
| `configreloaded` | The settings were read again | |
| `quit` | voidtile ends. Only for `run` | |

After the event you can say which ones you mean: `exe:` or `title:` for those
about a window, as in a `windowrule`, or a value. Actions for a window then work
on the window that it is about, not on the one in use.

**Scripts** for `run` find out more in these variables: `VOIDTILE_EVENT`,
`VOIDTILE_VALUE`, `VOIDTILE_WINDOW`, `VOIDTILE_EXE`, `VOIDTILE_TITLE` and
`VOIDTILE_WORKSPACE`. In PowerShell that is `$env:VOIDTILE_TITLE`. Don't write
`%VOIDTILE_TITLE%` into the command itself: a web page chooses its own title, and
could put a command into it.

A line that causes itself, such as one that opens a window for each new window,
is stopped after a few times, and the bar tells you.

## voidctl: commands for scripts

`voidctl.exe` is a small program that tells voidtile what to do, like `hyprctl`.
It is next to voidtile on the download page.

```
voidctl dispatch workspace 2
voidctl dispatch exe:spotify.exe movetoworkspace 4
voidctl keyword general:gaps_in 20
voidctl notify "Done" "The video is ready"
voidctl clients
```

| Command | What it does |
| --- | --- |
| `dispatch` | Any action from [bind](#bind-shortcuts), with a space instead of a comma. With `window:number` or `exe:name.exe` in front of it, for that window |
| `keyword` | Changes a setting at once, until the file is read again: `section:name value`. Lines without a section work too: `keyword bind SUPER, K, killactive` |
| `getoption` | What a setting is now: `getoption general:gaps_in` |
| `notify` | Shows a short message: a title, and more words |
| `reload` | Reads the settings again |
| `clients`, `activewindow` | All windows, or the one in use |
| `workspaces`, `activeworkspace` | The workspaces with windows, or the one on the screen |
| `monitors` | The screens |
| `configerrors` | The mistakes in the settings |
| `version` | Of the voidtile that runs |
| `events` | The [events](#on-when-something-happens) as they happen, one line for each, until you stop it |

The answers are JSON, so PowerShell can work with them. This closes all windows
of Notepad:

```powershell
foreach ($w in voidctl clients | ConvertFrom-Json | % { $_ }) {
    if ($w.exe -eq "notepad.exe") { voidctl dispatch window:$($w.window) killactive }
}
```

And this does something with each event:

```powershell
voidctl events | % { $e = $_ | ConvertFrom-Json; "$($e.event) $($e.title)" }
```

If something is wrong, the program ends with 1 and says why.

`voidtile.exe` understands the same commands. Use that one for a shortcut or
another program that isn't a terminal: no window of a terminal comes up then.

Only programs of the same user on the same computer can use this. If voidtile
runs as administrator, `voidctl` has to as well.

## Examples

**No gaps, thin bar at the top**

```ini
general {
    gaps_in = 0
    gaps_out = 0
    rounding = false
}
bar {
    position = top
    size = 26
    rounding = 0
}
```

**A bar on the left with only icons**

```ini
bar {
    position = left
    size = 52
}
```

**Green, with the date**

```ini
general {
    col.active_border = rgb(7bd88f)
}
bar {
    clock = %a %d %b  %H:%M
    col.background = rgb(10160f)
    col.active = rgb(2f7a45)
}
```

**Tiling only, with the normal Windows taskbar**

```ini
bar {
    mode = windows
}
```

These go into your file in place of the sections with the same name. If a
section is there twice, the lower one wins.

## What is different from Hyprland

- `dwindle` is there, `master` isn't. Splits stay as they are when you change
  sizes, as with `preserve_split = true`.
- What doesn't fit has to wait, because Windows programs have a smallest
  size.
- `bind`, `windowrule`, `exec-once`, `$words` and sections are written the
  same way, but only the names on this page exist.
- Workspaces go from 1 to 9, and all monitors switch together.
- `animation` knows the movements on this page. A window that closes fades as
  Windows does it.
- There are no groups of windows with tabs.
