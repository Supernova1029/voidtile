package main

import (
	"runtime"
	"sync"
	"sync/atomic"
	"syscall"
	"time"
	"unsafe"
)

// A program shows its window where it wants, and often maximized. Until we
// moved it, that could be seen for a moment. So a new window that isn't in its
// place is hidden by the part of Windows that also hides those of other virtual
// desktops. The program doesn't notice, and doesn't have to answer.

var (
	idShell     = guid{0xC2F03A33, 0x21F5, 0x47FA, [8]byte{0xB4, 0xBB, 0x15, 0x63, 0x62, 0xA2, 0xF2, 0x39}}
	isServices  = guid{0x6D5140C1, 0x7436, 0x11CE, [8]byte{0x80, 0x34, 0x00, 0xAA, 0x00, 0x60, 0x09, 0xFA}}
	isViews     = guid{0x1841C6D7, 0x4F9D, 0x42C0, [8]byte{0xAF, 0x41, 0x87, 0x47, 0x53, 0x8F, 0x10, 0xE5}}
	isView      = guid{0x372E1D3B, 0x38D3, 0x42E4, [8]byte{0xA1, 0x5B, 0x8A, 0xB2, 0xB1, 0x78, 0xF5, 0x13}}
	viewOfHwnd  = 6
	setCloak    = 12
	longestVeil = 1500 * time.Millisecond
)

// veil is a window that nobody can see for now.
type veil struct {
	since time.Time
	right int // how often it was in its place
}

// veiled has the windows that we hide, for every thread. awaited has the new
// ones that nobody saw yet, and the place that they were given.
var veiled, awaited sync.Map

// watchNew waits for new windows to show themselves. It has a thread of its
// own, because every millisecond counts and the other one may be drawing.
func watchNew(main uintptr) {
	go func() {
		runtime.LockOSThread()
		call(pCoInit, 0, 0)
		var views object
		proc := syscall.NewCallback(func(_ uintptr, event uint32, window uintptr, object, child int32, _, _ uint32) uintptr {
			if object != 0 || child != 0 || window == 0 {
				return 0
			}
			place, known := awaited.Load(window)
			if !known || !isTrue(pIsWindowVisible, window) || hiddenBySystem(window) {
				return 0
			}
			awaited.Delete(window)
			if isTrue(pIsIconic, window) || !isTrue(pIsZoomed, window) && (outerRect(window) == place.(rect) || fullScreen(window)) {
				return 0 // it is there already
			}
			veiled.Store(window, true)
			// Also if that says no: it may have worked, and then someone has to
			// show the window again.
			setCloaked(&views, window, true)
			call(pPostMessage, main, msgVeil, window, 0)
			return 0
		})
		call(pSetWinEventHook, eventShow, eventShow, 0, proc, 0, 0, 2)
		call(pSetWinEventHook, eventUncloak, eventUncloak, 0, proc, 0, 0, 2)
		var m message
		for int32(call(pGetMessage, ptr(&m), 0, 0, 0)) > 0 {
			call(pDispatchMessage, ptr(&m))
		}
	}()
}

type cloaking struct {
	window uintptr
	on     bool
	turn   int64 // a later wish for the same window undoes this one
	tries  int
	done   chan bool
}

// cloaks does the work of cloak. The functions are here so that a test can
// pretend that Windows is slow.
type cloaks struct {
	once  sync.Once
	work  chan cloaking
	turns atomic.Int64
	last  sync.Map // the latest turn of each window
	set   func(views *object, window uintptr, on bool) bool
	who   func(window uintptr) uint32
	there func(window uintptr) bool
}

var cloaker = cloaks{set: setCloaked, who: cloakOf, there: func(window uintptr) bool { return isTrue(pIsWindow, window) }}

// cloak hides a window or shows it again, on a thread of its own: the desktop of
// Windows does the work, and it may be busy.
func cloak(window uintptr, on bool) chan bool { return cloaker.ask(window, on) }

func (c *cloaks) ask(window uintptr, on bool) chan bool {
	c.once.Do(func() {
		c.work = make(chan cloaking, 64)
		go func() {
			runtime.LockOSThread()
			call(pCoInit, 0, 0)
			var views object
			for one := range c.work {
				c.do(&views, one)
			}
		}()
	})
	one := cloaking{window: window, on: on, turn: c.turns.Add(1), done: make(chan bool, 1)}
	c.last.Store(window, one.turn)
	c.queue(one)
	return one.done
}

func (c *cloaks) busy() (some bool) {
	c.last.Range(func(any, any) bool { some = true; return false })
	return some
}

func (c *cloaks) queue(one cloaking) {
	select {
	case c.work <- one:
	default:
		go func() { c.work <- one }() // it is full, but none may get lost
	}
}

func (c *cloaks) do(views *object, one cloaking) {
	if turn, _ := c.last.Load(one.window); turn != one.turn {
		one.done <- false
		return
	}
	done := c.set(views, one.window, one.on)
	if one.on {
		one.done <- done
		return
	}
	// It must never stay hidden. A busy desktop needs longer, and meanwhile the
	// others have their turn.
	if c.there(one.window) && c.who(one.window) == 2 {
		wait := 20 * time.Millisecond
		if one.tries++; one.tries > 100 {
			wait = time.Second
		}
		if one.tries < 400 {
			time.AfterFunc(wait, func() { c.queue(one) })
			return
		}
	}
	veiled.Delete(one.window) // not before, or it would count as hidden
	c.last.Delete(one.window)
	one.done <- done
}

func setCloaked(views *object, window uintptr, on bool) bool {
	if pretend.on {
		if on {
			did("veil")
		} else {
			did("unveil")
		}
		return true
	}
	for began := time.Now(); ; {
		if *views == nil {
			var shell object
			if call(pCoCreate, ptr(&idShell), 0, 4, ptr(&isServices), ptr(&shell)); shell == nil {
				return false
			}
			ask(shell, 3, ptr(&isViews), ptr(&isViews), ptr(views))
			release(shell)
			if *views == nil {
				return false // this Windows doesn't have it
			}
		}
		var found, view object
		result := ask(*views, viewOfHwnd, window, uintptr(unsafe.Pointer(&found)))
		if found != nil {
			ask(found, 0, ptr(&isView), ptr(&view)) // another Windows may have another table
			release(found)
			if view == nil {
				return false
			}
			how := uintptr(0)
			if on {
				how = 2
			}
			result = ask(view, setCloak, 1, how)
			release(view)
			return result == 0
		}
		if time.Since(began) > 100*time.Millisecond || !isTrue(pIsWindow, window) {
			return false
		}
		if uint32(result)>>16 != 0x8007 && uint32(result)>>16 != 0x8001 {
			time.Sleep(time.Millisecond) // the desktop hasn't heard of that window yet
			continue
		}
		release(*views) // the desktop was started again
		*views = nil
	}
}

// hide does the same for windows that were there before, but not on the screen.
func (m *manager) hide(window uintptr) {
	if !m.ready || m.paused || m.slide != nil || m.veils[window] != nil || m.awaited[window] {
		return
	}
	style := uint32(call(pGetWindowLongPtr, window, num(-16)))
	if style&wsCaption != wsCaption || isTrue(pIsIconic, window) || fullScreen(window) {
		return
	}
	title, exe := textOf(window), programIn(window, processOf(window))
	if m.config.treat(exe, title) != "" {
		return
	}
	if home := m.home(exe, title); home != 0 && home != m.workspace && home != m.special {
		return // it goes away anyway
	}
	if front := m.find(inFront()); front != nil && front.window != window && (front.whole || front.big || front.full()) {
		return
	}
	veiled.Store(window, true)
	cloak(window, true)
	m.veil(window)
}

// veil keeps an eye on a window that is hidden now.
func (m *manager) veil(window uintptr) {
	setAttribute(window, noFading, 1) // or Windows shows how it shrinks
	m.veils[window] = &veil{since: time.Now()}
	m.save() // so the helper can show it if we can't
	m.veiling()
}

// lift shows the hidden windows that are in their place now. It reports whether
// there are more.
func (m *manager) lift() bool {
	some := len(m.veils) > 0
	for window, v := range m.veils {
		age, t := time.Since(v.since), m.find(window)
		switch {
		case !isTrue(pIsWindow, window):
			delete(m.veils, window)
			veiled.Delete(window)
			continue
		case age > longestVeil || t == nil && age > 400*time.Millisecond:
		case t == nil:
			continue
		case t.floating || t.whole || t.waiting || t.fixed || !m.on(t) || t.full():
		case isTrue(pIsZoomed, window) || t.slot.empty():
			continue
		default:
			seen, slot := seenRect(window), t.slot
			// While it grows into its place it is within it. If it can't get so
			// small, the time runs out.
			if seen.left < slot.left-2 || seen.top < slot.top-2 || seen.right > slot.right+2 || seen.bottom > slot.bottom+2 {
				if v.right = 0; !t.gliding() && !t.waits(seen, 60*time.Millisecond) {
					m.put(t, slot)
				}
				continue
			}
			if v.right++; v.right < 2 {
				continue // it draws itself in the new size
			}
		}
		m.unveil(window)
	}
	if some && len(m.veils) == 0 {
		m.save()
	}
	return len(m.veils) > 0
}

func (m *manager) unveil(window uintptr) chan bool {
	delete(m.veils, window)
	time.AfterFunc(400*time.Millisecond, func() { setAttribute(window, noFading, 0) })
	return cloak(window, false)
}

// unveilAll is for the end.
func (m *manager) unveilAll() {
	for window := range m.veils {
		m.unveil(window)
	}
	// Some may still be on their way from before.
	for end := time.Now().Add(4 * time.Second); time.Now().Before(end) && cloaker.busy(); {
		time.Sleep(5 * time.Millisecond)
	}
}
