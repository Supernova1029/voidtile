package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"time"
)

// saved is what is needed to put the desktop back as it was. It is on disk
// while the program runs, so that it can be used after a crash too.
type saved struct {
	Process uint32
	Hidden  bool     // the Windows taskbar was hidden
	Taskbar uint32   // and was set like this before
	Room    [4]int32 // that it left for windows
	Icons   bool     // the shortcuts on the wallpaper were hidden
	Windows []savedWindow
	Veiled  []uint64 // hidden until they are in their place
}

type savedWindow struct {
	Window  uint64
	Process uint32
	Place   placement
	Away    bool     // we hid or minimized it
	Top     bool     // we put it over all others
	At      [4]int32 // where it really was, if it was a normal window
}

func stateFile() string {
	if name := os.Getenv("VOIDTILE_STATE"); name != "" {
		return name // for tests
	}
	folder, err := os.UserCacheDir()
	if err != nil {
		folder = os.TempDir()
	}
	return filepath.Join(folder, "voidtile", "before.json")
}

func (s saved) write() {
	raw, _ := json.Marshal(s)
	name := stateFile()
	os.MkdirAll(filepath.Dir(name), 0o755)
	// A new file first, so that a crash can't leave half of one.
	if os.WriteFile(name+".new", raw, 0o644) == nil {
		os.Rename(name+".new", name)
	}
}

func readSaved() (saved, bool) {
	var s saved
	raw, err := os.ReadFile(stateFile())
	return s, err == nil && json.Unmarshal(raw, &s) == nil
}

// putBack restores the taskbar and all windows, and forgets about them.
func putBack() bool {
	s, ok := readSaved()
	if !ok {
		return false
	}
	if s.Hidden {
		showTaskbar(s.Taskbar)
		// When it is back, Windows moves some windows by itself. So wait for
		// that, or they would end up a bit beside their old place.
		for i := 0; i < 30; i++ {
			time.Sleep(50 * time.Millisecond)
			if r := aboutMonitor(primaryMonitor()).work; s.Room == [4]int32{r.left, r.top, r.right, r.bottom} {
				break
			}
		}
		time.Sleep(200 * time.Millisecond)
	}
	if s.Icons {
		showIcons(true)
	}
	for _, one := range s.Veiled {
		if window := uintptr(one); isTrue(pIsWindow, window) && hiddenBySystem(window) {
			select {
			case <-cloak(window, false):
			case <-time.After(5 * time.Second):
			}
		}
	}
	for _, one := range s.Windows {
		window := uintptr(one.Window)
		// The number may belong to another window by now.
		if !isTrue(pIsWindow, window) || processOf(window) != one.Process {
			continue
		}
		plain(window)
		if one.Top {
			call(pSetWindowPos, window, num(-2), 0, 0, 0, 0, posNoMove|posNoSize|posNoActivate|posAsync)
		}
		if isTrue(pIsIconic, window) && !one.Away {
			continue
		}
		if style := uint32(call(pGetWindowLongPtr, window, num(-16))); fullScreen(window) && style&wsCaption != wsCaption {
			if one.Away {
				call(pShowWindow, window, 8) // a game stays as large as it is
			}
			continue
		}
		place := one.Place
		visible := one.Away || isTrue(pIsWindowVisible, window)
		if !visible {
			place.Show = swHide // its program hid it, so leave it hidden
		}
		call(pSetWindowPlacement, window, ptr(&place))
		// Windows moves a window that was partly outside of the screen.
		if r := (rect{one.At[0], one.At[1], one.At[2], one.At[3]}); !r.empty() && outerRect(window) != r {
			call(pSetWindowPos, window, 0, num(r.left), num(r.top), num(r.width()), num(r.height()), posNoOrder|posNoActivate)
		}
		if visible && !isTrue(pIsWindowVisible, window) {
			// The first window that a program shows can be hidden by the way
			// the program itself was started.
			call(pShowWindow, window, swShowNoFocus)
		}
	}
	os.Remove(stateFile())
	return true
}

// plain takes our border and corners off a window.
func plain(window uintptr) {
	setAttribute(window, 34, 0xFFFFFFFF)
	setAttribute(window, 33, 0)
	setAttribute(window, noFading, 0)
}
