package main

import (
	"runtime"
	"sync/atomic"
	"syscall"
	"unsafe"
)

// Windows keeps some shortcuts for itself, such as Win+2. For those, and only
// if they are in the settings, this looks at the keys before Windows does.
// Nothing is stored, and all other keys go on as they are.

// taken holds those shortcuts, with their number in the list of binds.
var taken atomic.Pointer[map[chord]int]

type chord struct{ mods, key uint32 }

// superAlone is the Windows key, pressed and let go without another one.
var superAlone = chord{0x100, 0x5B}

// These are added to the number of a shortcut.
const (
	repeats     = 1 << 16 // it may repeat
	switches    = 1 << 17 // it changes windows
	switchesAll = 1 << 18 // and that stays open
)

var listening atomic.Bool

func catch(list map[chord]int, window uintptr) {
	taken.Store(&list)
	if (len(list)+len(*grabs.Load())+len(*wheels.Load()) > 0 || watchLocks.Load()) && !listening.Swap(true) {
		go listenKeys(window)
	}
}

type keyEvent struct {
	key, scan, flags, time uint32
	extra                  uintptr
}

// listenKeys has its own thread, so that typing never waits for the rest of
// the program.
func listenKeys(window uintptr) {
	runtime.LockOSThread()
	down := map[uint32]bool{}
	mouse := newMouseWatch(window)
	proc := syscall.NewCallback(func(code uintptr, id uintptr, event *keyEvent) uintptr {
		if int32(code) == 0 {
			key, up := event.key, id == 0x101 || id == 0x105
			if mod := modifierOf(key); mod != 0 {
				// This key isn't counted yet.
				mods := modifiersNow() | mod
				if up {
					mods = modifiersNow() &^ mod
				}
				mouse.keys(mods)
				if up && switchState.Load() == switchHeld && mods&switchMods.Load() == 0 {
					call(pPostMessage, window, msgSwitch, switchDone, 0)
				}
			}
			// The Windows key alone, if the settings want that. It counts when
			// it goes up and nothing came in between.
			if (key == 0x5B || key == 0x5C) && event.extra != notForUs {
				if number, ours := (*taken.Load())[superAlone]; ours && up && mouse.alone {
					if mouse.alone = false; pressAll(input{kind: 1, key: 0xE8}, input{kind: 1, key: 0xE8, flags: 2}, input{kind: 1, key: uint16(key), flags: 3}) {
						call(pPostMessage, window, wmHotkey, uintptr(number), 0)
						return 1 // it goes up a moment later, after a key without a meaning
					}
				} else if !up && !down[key] {
					mouse.alone = modifiersNow() == 0
				}
				down[key] = !up
			} else if !up && key != 0xE8 {
				mouse.alone = false
			}
			if state := switchState.Load(); state != 0 && !up && switchKeys[key] && (state == switchHeld || key != 0x09 || modifiersNow()&8 == 0) {
				call(pPostMessage, window, msgSwitch, uintptr(key), uintptr(modifiersNow()>>2&1))
				return 1
			}
			if up && mouse.held == key && key < 256 {
				mouse.held = 0
				call(pPostMessage, window, msgLetGo, 0, pack(cursor()))
				return 1
			}
			if what := (*grabs.Load())[chord{modifiersNow(), key}]; what != "" && !up && key < 256 {
				if mouse.held == 0 {
					mouse.hold(key, what, cursor())
				}
				return 1
			}
			if up && (key == 0x14 || key == 0x90) && watchLocks.Load() {
				call(pPostMessage, window, msgLock, uintptr(key), 0)
			}
			if up {
				delete(down, key)
			} else if number, ours := (*taken.Load())[chord{modifiersNow(), key}]; ours {
				if !down[key] || number&repeats != 0 {
					down[key] = true
					if number&switches != 0 && switchState.Load() == 0 {
						switchMods.Store(modifiersNow() &^ 4)
						if switchState.Store(switchHeld); number&switchesAll != 0 {
							switchState.Store(switchStays)
						}
					}
					call(pPostMessage, window, wmHotkey, uintptr(number&(repeats-1)), 0)
					// Without another key in between, Windows would open the
					// Start menu when the Windows key goes up. This one has
					// no meaning.
					press(0xE8)
				}
				return 1
			}
		}
		return call(pCallNextHook, 0, code, id, uintptr(unsafe.Pointer(event)))
	})
	if call(pSetWindowsHook, 13, proc, call(pGetModuleHandle, 0), 0) == 0 {
		listening.Store(false)
		return
	}
	var m message
	for int32(call(pGetMessage, ptr(&m), 0, 0, 0)) > 0 {
	}
}

// switchKeys are for the one who is changing windows, and nobody else.
var switchKeys = map[uint32]bool{0x09: true, 0x0D: true, 0x1B: true, 0x20: true, 0x25: true, 0x26: true, 0x27: true, 0x28: true, 0x2E: true}

func modifierOf(key uint32) uint32 {
	switch key {
	case 0x5B, 0x5C:
		return 8
	case 0x10, 0xA0, 0xA1:
		return 4
	case 0x11, 0xA2, 0xA3:
		return 2
	case 0x12, 0xA4, 0xA5:
		return 1
	}
	return 0
}

func modifiersNow() uint32 {
	mods := uint32(0)
	for _, one := range [][2]uint32{{0x12, 1}, {0x11, 2}, {0x10, 4}, {0x5B, 8}, {0x5C, 8}} {
		if call(pGetAsyncKeyState, uintptr(one[0]))&0x8000 != 0 {
			mods |= one[1]
		}
	}
	return mods
}
