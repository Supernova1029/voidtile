package main

import (
	"sync/atomic"
	"syscall"
	"unsafe"
)

// With the Windows key held down, the mouse moves and resizes windows from
// anywhere inside them. We only look at the mouse while the key is down, so
// that games and everything else are not slowed down.

// grabs holds the mouse buttons from the settings, with what they do.
var grabs atomic.Pointer[map[chord]string]

const (
	buttonLeft   = 272 // the numbers that Hyprland uses
	buttonRight  = 273
	buttonMiddle = 274
)

type mouseEvent struct {
	at                point
	data, flags, time uint32
	extra             uintptr
}

// wheels holds what the wheel does with some keys held down, with its number
// in the list of binds. The key is wheelUp or wheelDown.
var wheels atomic.Pointer[map[chord]int]

const (
	wheelUp   = 0x1001
	wheelDown = 0x1002
)

// mouseWatch belongs to the thread that listens to the keys.
type mouseWatch struct {
	window uintptr
	hook   uintptr
	proc   uintptr
	held   uint32 // the button that holds a window, 0 for none
	turned int32  // of the wheel, less than a notch
	alone  bool   // the Windows key was pressed, and nothing since
}

var mouseMoved atomic.Bool // a movement that the program hasn't looked at yet

func pack(at point) uintptr { return uintptr(uint32(at.x)) | uintptr(uint32(at.y))<<32 }

func unpack(l uintptr) point { return point{int32(uint32(l)), int32(uint32(l >> 32))} }

func newMouseWatch(window uintptr) *mouseWatch {
	w := &mouseWatch{window: window}
	buttons := map[uintptr]uint32{0x201: buttonLeft, 0x204: buttonRight, 0x207: buttonMiddle, 0x202: buttonLeft, 0x205: buttonRight, 0x208: buttonMiddle}
	w.proc = syscall.NewCallback(func(code uintptr, id uintptr, event *mouseEvent) uintptr {
		if int32(code) == 0 {
			button := buttons[id]
			switch {
			case id == 0x200:
				if w.held != 0 && !mouseMoved.Swap(true) {
					call(pPostMessage, window, msgHeld, 0, pack(event.at))
				}
			case id == 0x20A && w.held == 0:
				mods, by := modifiersNow(), int32(int16(event.data>>16))
				_, up := (*wheels.Load())[chord{mods, wheelUp}]
				_, down := (*wheels.Load())[chord{mods, wheelDown}]
				if !up && !down {
					break
				}
				w.alone = false
				if w.turned += by; w.turned > -120 && w.turned < 120 {
					return 1
				}
				which := chord{mods, wheelUp}
				if w.turned < 0 {
					which.key = wheelDown
				}
				w.turned = 0
				if number, ours := (*wheels.Load())[which]; ours {
					call(pPostMessage, window, wmHotkey, uintptr(number), 0)
				}
				press(0xE8) // so that the Start menu stays closed
				return 1
			case button != 0 && w.held == button && id != 0x201 && id != 0x204 && id != 0x207:
				w.held = 0
				call(pPostMessage, window, msgLetGo, 0, pack(event.at))
				if modifiersNow() == 0 {
					w.stop()
				}
				return 1
			case button != 0 && w.held == 0 && (id == 0x201 || id == 0x204 || id == 0x207):
				what := (*grabs.Load())[chord{modifiersNow(), button}]
				w.alone = false
				if what == "" {
					break
				}
				w.hold(button, what, event.at)
				return 1
			}
		}
		return call(pCallNextHook, 0, code, id, uintptr(unsafe.Pointer(event)))
	})
	return w
}

// hold begins to move or resize a window, with a button or a key.
func (w *mouseWatch) hold(button uint32, what string, at point) {
	w.held = button
	kind := uintptr(0)
	if what == "resizewindow" {
		kind = 1
	}
	call(pPostMessage, w.window, msgGrab, kind, pack(at))
	press(0xE8) // so that the Start menu stays closed
}

// keys is told which modifiers are down after each key.
func (w *mouseWatch) keys(mods uint32) {
	wanted := false
	for c := range *grabs.Load() {
		wanted = wanted || c.mods == mods
	}
	for c := range *wheels.Load() {
		wanted = wanted || c.mods == mods
	}
	if wanted && w.hook == 0 {
		w.hook = call(pSetWindowsHook, 14, w.proc, call(pGetModuleHandle, 0), 0)
	} else if !wanted && w.held == 0 {
		w.stop()
	}
}

func (w *mouseWatch) stop() {
	if w.hook != 0 {
		call(pUnhookWindowsHook, w.hook)
		w.hook = 0
	}
}

// held is the window that the user moves or resizes with the mouse.
type held struct {
	tile          *tile
	resize        bool
	start, last   point
	place         rect   // outer, at the start
	across, along string // the edges that move, l or r and u or d
}

func (m *manager) grab(at point, resize bool) {
	t := m.find(call(pGetAncestor, call(pWindowFromPoint, pack(at)), 2))
	if t == nil || m.paused || !m.on(t) || t.whole || t.full() || isTrue(pIsZoomed, t.window) {
		return
	}
	activate(t.window)
	t.glide = glide{}
	m.dragging = true
	h := &held{tile: t, resize: resize, start: at, last: at, place: outerRect(t.window), across: "r", along: "d"}
	if x, y := h.place.middle(); true {
		if at.x < x {
			h.across = "l"
		}
		if at.y < y {
			h.along = "u"
		}
	}
	m.held = h
}

func (m *manager) drag(at point) {
	h := m.held
	if h == nil || at == h.last {
		return
	}
	x, y := at.x-h.last.x, at.y-h.last.y
	t := h.tile
	if h.resize && !t.floating {
		gap := scaled(m.config.gapsIn)
		if leaf := m.trees[screenKey{t.monitor, t.workspace}].find(t); m.config.layout == "dwindle" && leaf != nil {
			// At the edge of the screen, the other side moves.
			other := map[string]string{"l": "r", "r": "l", "u": "d", "d": "u"}
			if x != 0 && !leaf.edge(h.across, x, gap) {
				leaf.edge(other[h.across], x, gap)
			}
			if y != 0 && !leaf.edge(h.along, y, gap) {
				leaf.edge(other[h.along], y, gap)
			}
		} else {
			if h.across == "l" {
				x = -x
			}
			m.setShare(m.share + float64(x)/float64(max(1, aboutMonitor(t.monitor).work.width())))
		}
		h.last = at
		m.catchUp()
		return
	}
	h.last = at
	r, x, y := h.place, at.x-h.start.x, at.y-h.start.y
	if h.resize {
		if h.across == "l" {
			r.left = min(r.left+x, r.right-scaled(100))
		} else {
			r.right = max(r.right+x, r.left+scaled(100))
		}
		if h.along == "u" {
			r.top = min(r.top+y, r.bottom-scaled(60))
		} else {
			r.bottom = max(r.bottom+y, r.top+scaled(60))
		}
	} else {
		r = rect{r.left + x, r.top + y, r.right + x, r.bottom + y}
	}
	call(pSetWindowPos, t.window, 0, num(r.left), num(r.top), num(r.width()), num(r.height()), posNoActivate|posNoOrder|posAsync)
}

// catchUp brings the windows to where the mouse already is. The slow ones
// need that a bit longer.
func (m *manager) catchUp() {
	if h := m.held; h != nil && h.resize && !h.tile.floating {
		m.live = true
		m.place(h.tile.monitor, h.tile.window, h.tile.workspace)
		m.live = false
		m.moving()
	}
}

func (m *manager) letGo(at point) {
	h := m.held
	if h == nil {
		return
	}
	m.drag(at)
	m.held, m.dragging = nil, false
	if !h.resize && !h.tile.floating && at != h.start {
		m.droppedAt(h.tile, at)
	}
}
