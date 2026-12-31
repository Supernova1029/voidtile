package main

import (
	"strings"
	"time"
)

// Special workspaces lie over the normal ones, and come and go with one key.
// That is handy for a chat or for music. They have numbers too, high ones.

const firstSpecial = 101

// belongs says which program lives in a special workspace, and how to start
// it if it isn't there.
type belongs struct {
	name  string // of the workspace
	which rule
	start string
}

func (r rule) fits(exe, title string) bool {
	return r.exe != "" && r.exe == strings.ToLower(exe) || r.title != "" && strings.Contains(strings.ToLower(title), r.title)
}

// on reports whether a window belongs to what is on the screen now.
func (m *manager) on(t *tile) bool {
	return t.workspace == m.workspace || m.special != 0 && t.workspace == m.special || t.pinned
}

// specialOf gives the number of a special workspace.
func (m *manager) specialOf(name string) int {
	for i, one := range m.specials {
		if one == name {
			return firstSpecial + i
		}
	}
	m.specials = append(m.specials, name)
	return firstSpecial + len(m.specials) - 1
}

// home gives the special workspace that a new window belongs to, if we just
// started its program for that. Some show a small window first.
func (m *manager) home(exe, title string) int {
	for _, one := range m.config.belong {
		if one.which.fits(exe, title) && time.Since(m.called[one.name]) < time.Minute {
			return m.specialOf(one.name)
		}
	}
	return 0
}

func (m *manager) toggleSpecial(name string) {
	if m.paused {
		return
	}
	n := m.specialOf(name)
	if m.special == n {
		m.closeSpecial(true)
		return
	}
	m.refresh()
	for _, one := range m.config.belong {
		if one.name != name {
			continue
		}
		there := false
		for _, t := range m.tiles {
			if one.which.fits(t.exe, t.title) && !t.pinned {
				there = true
				if t.workspace != n {
					t.workspace, t.slot, t.big, t.glide = n, rect{}, false, glide{}
				}
			}
		}
		if !there && one.start != "" {
			m.called[name] = time.Now()
			m.open(one.start)
		}
	}
	m.showSpecial(n)
}

func (m *manager) showSpecial(n int) {
	if m.special == n || m.paused {
		return
	}
	m.endSlide()
	before := m.shown()
	old := m.special
	m.special, m.switched, m.lived = n, time.Now(), false
	var next *tile
	var come []*tile
	for _, t := range m.tiles {
		if t.workspace != n || t.pinned {
			continue
		}
		come = append(come, t)
		if !t.waiting {
			m.away(t, false)
			m.ask(t, 8)
			if !isTrue(pIsIconic, t.window) && (next == nil || t.used > next.used) {
				next = t
			}
		}
	}
	m.slideTo(before, come, sliding{special: true, opening: true})
	if old != 0 {
		m.leave(old)
	}
	m.dim()
	for _, t := range m.stacked(come) {
		raise(t.window)
	}
	if next != nil {
		activate(next.window)
		m.lived = true
	}
	m.update()
}

// closeSpecial sends the special workspace away. With back, the window that
// was in use before gets the focus again.
func (m *manager) closeSpecial(back bool) {
	n := m.special
	if n == 0 {
		return
	}
	m.endSlide()
	before := m.shown()
	m.special, m.switched = 0, time.Now()
	m.slideTo(before, nil, sliding{special: true})
	m.dim()
	m.leave(n)
	if back {
		m.focusLast()
	}
	m.update()
}

// leave hides the windows of a workspace, now or after the movement.
func (m *manager) leave(workspace int) {
	for _, t := range m.tiles {
		if t.workspace == workspace && !m.on(t) {
			m.away(t, true)
			if m.slide == nil {
				m.ask(t, swHide)
			}
		}
	}
}

func (m *manager) focusLast() {
	var next *tile
	for _, t := range m.tiles {
		if m.on(t) && !t.waiting && !isTrue(pIsIconic, t.window) && (next == nil || t.used > next.used) {
			next = t
		}
	}
	if next != nil {
		activate(next.window)
	} else {
		activate(call(pFindWindow, wide("Progman"), 0))
	}
}

// overlook closes the special workspace when the user goes on elsewhere, or
// when its last window is gone. It reports whether it did.
func (m *manager) overlook(front *tile) bool {
	if m.special == 0 || time.Since(m.switched) < 600*time.Millisecond || m.held != nil {
		return false
	}
	count := 0
	for _, t := range m.tiles {
		if t.workspace == m.special {
			count++
		}
	}
	if front != nil && front.workspace == m.special {
		m.lived = true
	}
	if !m.lived {
		return false // nothing was there yet
	}
	if count == 0 {
		m.closeSpecial(true)
		return true
	}
	if front != nil && front.workspace == m.workspace && !front.pinned {
		m.closeSpecial(false)
		return true
	}
	return false
}

// goTo shows the workspace of a window, whatever kind it is.
func (m *manager) goTo(workspace int) {
	if workspace >= firstSpecial {
		m.showSpecial(workspace)
		return
	}
	m.switchNow(workspace, 0)
}

// dim makes what lies behind the special workspace darker. A click there
// closes it.
func (m *manager) dim() {
	if m.special == 0 || m.config.dimSpecial == 0 {
		if m.behind != 0 {
			call(pDestroyWindow, m.behind)
			m.behind = 0
		}
		return
	}
	if m.behind == 0 {
		m.behind = newWindow("voidtile.behind", "", func(window uintptr, id uint32, w, l uintptr) uintptr {
			switch id {
			case wmPaint:
				c := startPaint(window)
				c.fill(c.area, 0)
				c.finish()
				return 0
			case wmLeftDown:
				m.closeSpecial(true)
				return 0
			}
			return otherwise(window, id, w, l)
		}, wsPopup, exTool|exNoActivate|exLayered, aboutMonitor(primaryMonitor()).full)
		call(pSetLayered, m.behind, 0, uintptr(m.config.dimSpecial*255/100), 2)
		call(pShowWindow, m.behind, swShowNoFocus)
	}
	// At once, so that the windows raised after it lie over it.
	call(pSetWindowPos, m.behind, 0, 0, 0, 0, 0, posNoMove|posNoSize|posNoActivate)
}

// layers makes sure that the dark one lies under the special workspace. The
// windows come to the front by themselves, when they have time.
func (m *manager) layers() {
	if m.behind == 0 {
		return
	}
	var last uintptr
	over := false // the dark one lies over a window that should be brighter
	seen := false
	collecting = func(window uintptr) {
		if window == m.behind {
			seen = true
			return
		}
		if t := m.find(window); t != nil && t.workspace == m.special && !t.waiting && isTrue(pIsWindowVisible, window) && !isTrue(pIsIconic, window) {
			last, over = window, seen
		}
	}
	call(pEnumWindows, enumProc, 0)
	if over {
		call(pSetWindowPos, m.behind, last, 0, 0, 0, 0, posNoMove|posNoSize|posNoActivate)
	}
}

// raise puts a window over the other normal ones, without the focus.
func raise(window uintptr) {
	call(pSetWindowPos, window, 0, 0, 0, 0, 0, posNoMove|posNoSize|posNoActivate|posAsync)
}

// cover lets a window fill the whole screen, bar included, or stop that.
func (m *manager) cover(t *tile) {
	if t.whole {
		m.uncover(t)
		m.update()
		return
	}
	if t.full() {
		return // it does that by itself already
	}
	t.whole, t.known, t.glide, t.misses = true, false, glide{}, 0
	t.from = seenRect(t.window)
	if isTrue(pIsZoomed, t.window) {
		t.big, t.from = false, rect{}
		m.ask(t, swShowNoFocus)
	}
	m.borders(inFront())
	m.stretch(t)
	m.pending = 10
}

// stretch brings such a window to its size. It reports whether to look again.
func (m *manager) stretch(t *tile) bool {
	full := aboutMonitor(monitorOf(t.window)).full
	if isTrue(pIsZoomed, t.window) || isTrue(pIsIconic, t.window) {
		return isTrue(pIsZoomed, t.window)
	}
	if seen := seenRect(t.window); seen == full || seen.left <= full.left && seen.top <= full.top && seen.right >= full.right && seen.bottom >= full.bottom {
		t.misses = 0
		return false
	}
	if t.misses++; t.misses > 20 {
		return false
	}
	t.sent = rect{}
	m.put(t, full)
	return true
}

func (m *manager) uncover(t *tile) {
	t.whole, t.known, t.misses = false, false, 0
	place := t.slot
	if t.floating || place.empty() {
		place = t.from
	}
	if !place.empty() {
		t.sent = rect{}
		m.put(t, place)
	}
	m.borders(inFront())
}

// pin keeps a floating window over all others, in every workspace.
func (m *manager) pin(t *tile, small bool) {
	if t.whole {
		m.uncover(t)
	}
	if t.pinned {
		t.pinned, t.loose = false, time.Now()
		if t.workspace = m.workspace; m.special != 0 {
			t.workspace = m.special
		}
		m.onTop(t, false)
		if t.byPin {
			t.floating, t.byPin = false, false
		}
		m.update()
		return
	}
	if !t.floating {
		t.floating, t.byPin, t.slot = true, true, rect{}
	}
	t.pinned, t.glide = true, glide{}
	m.onTop(t, true)
	if small { // a quarter of the height, in the corner
		work, now := aboutMonitor(t.monitor).work, seenRect(t.window)
		high := work.height() / 4
		wide := max(scaled(200), now.width()*high/max(1, now.height()))
		high = max(scaled(150), high)
		off := work.height() * 3 / 100
		t.sent = rect{}
		m.put(t, rect{work.right - off - wide, work.bottom - off - high, work.right - off, work.bottom - off})
	}
	m.update()
}

func (m *manager) onTop(t *tile, on bool) {
	if one, known := m.first[t.window]; known {
		one.Top = on // before it happens, for the helper
		m.first[t.window] = one
		m.save()
	}
	order := num(-2)
	if on {
		order = num(-1)
	}
	call(pSetWindowPos, t.window, order, 0, 0, 0, 0, posNoMove|posNoSize|posNoActivate|posAsync)
}

// centre puts a floating window in the middle.
func (m *manager) centre(t *tile) {
	if !t.floating || t.whole {
		return
	}
	work, now := aboutMonitor(t.monitor).work, seenRect(t.window)
	x, y := work.middle()
	t.sent = rect{}
	m.put(t, rect{x - now.width()/2, y - now.height()/2, x - now.width()/2 + now.width(), y - now.height()/2 + now.height()})
}
