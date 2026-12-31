package main

import (
	"math"
	"time"
)

// Windows glide to their places. A program that is slow to draw itself gets
// fewer steps, so that nothing piles up.

// glide is a movement that is going on.
type glide struct {
	from  rect
	began time.Time
	how   movement
}

// tint is a border that goes from one colour to another.
type tint struct {
	from  uint32
	began time.Time
}

// movement says how long something takes, and in what way it moves.
type movement struct {
	ms       int
	curve    [4]float64
	name     string
	vertical bool
	fade     bool
	part     float64 // how far it goes, or how large it starts; 0 is the usual
}

// at tells how far a movement is after some time.
func (h movement) at(since time.Duration) float64 {
	long := time.Duration(h.ms) * time.Millisecond
	if long <= 0 || since >= long {
		return 1
	}
	return bend(h.curve, float64(since)/float64(long))
}

// moveOf gives the movement that the settings have for something. Without
// one, it follows from the general duration.
func (c *config) moveOf(name string) movement {
	if !c.motion {
		return movement{}
	}
	if how, known := c.moves[name]; known {
		return how
	}
	how := movement{ms: c.duration}
	switch name {
	case "windowsIn":
		how.ms = 0 // it is there at once
	case "workspaces":
		how.ms = c.duration * 3 / 2
	case "specialWorkspace":
		how.ms, how.vertical, how.fade, how.part = c.duration*3/2, true, true, 0.15
	}
	return how
}

// bend follows a curve, given by its two middle points as in CSS. Without
// one, it starts fast and ends softly.
func bend(curve [4]float64, part float64) float64 {
	if curve == [4]float64{} {
		rest := 1 - part
		return 1 - rest*rest*rest
	}
	at := func(a, b, t float64) float64 { return 3*a*t*(1-t)*(1-t) + 3*b*t*t*(1-t) + t*t*t }
	low, high := 0.0, 1.0
	for i := 0; i < 24; i++ {
		if middle := (low + high) / 2; at(curve[0], curve[2], middle) < part {
			low = middle
		} else {
			high = middle
		}
	}
	return at(curve[1], curve[3], low)
}

// start gives the place from which a new window grows.
func (h movement) start(slot rect) rect {
	if h.part <= 0 || h.part >= 1 {
		return slot
	}
	x, y := slot.middle()
	wide, high := int32(float64(slot.width())*h.part/2), int32(float64(slot.height())*h.part/2)
	return rect{x - wide, y - high, x + wide, y + high}
}

func (t *tile) gliding() bool { return !t.glide.began.IsZero() }

// waits reports whether a window hasn't done yet what it was last asked. One
// that answers is done, even if it ended up somewhere else.
func (t *tile) waits(seen rect, limit time.Duration) bool {
	since := time.Since(t.sentAt)
	return !t.sent.empty() && seen != t.sent && since < limit && (since < 30*time.Millisecond || !answers(t.window))
}

// move brings a window to its place, at once or gliding.
func (m *manager) move(t *tile, slot rect) {
	seen := seenRect(t.window)
	changed := t.slot != slot
	if changed {
		t.slot, t.misses = slot, 0
	}
	how, from := m.config.moveOf("windowsMove"), seen
	if t.fresh {
		how = m.config.moveOf("windowsIn")
		from = how.start(slot) // and not where the program made it
	}
	t.fresh = false
	switch {
	case m.slide != nil: // nobody sees it, so it can be there at once
		t.glide = glide{}
		if changed || !t.waits(seen, 300*time.Millisecond) {
			m.put(t, slot)
		}
	case seen == slot && (t.sent == slot || t.sent.empty()):
		t.glide = glide{}
		m.gave(t, outerRect(t.window))
	case m.live:
		t.glide = glide{}
		if !t.waits(seen, 100*time.Millisecond) {
			m.put(t, slot)
		}
	case changed && how.ms > 0:
		// Only once for each new place. Again and again would keep a slow
		// program busy for ever.
		t.glide = glide{from: from, began: time.Now(), how: how}
		m.moving()
	case changed || !t.gliding() && !t.waits(seen, time.Second):
		m.put(t, slot)
	}
}

// step brings all moving windows a bit further. It reports false when they
// have arrived.
func (m *manager) step() bool {
	if m.held != nil && m.held.resize {
		for _, t := range m.tiles {
			if m.on(t) && !t.slot.empty() && !t.whole && !t.full() && seenRect(t.window) != t.slot {
				m.catchUp()
				return true
			}
		}
		return false
	}
	going := false
	for _, t := range m.tiles {
		if !t.tint.began.IsZero() {
			how := m.config.moveOf("border")
			part := how.at(time.Since(t.tint.began))
			colour := t.colour
			if part < 1 {
				going = true
				colour = blend(t.tint.from, t.colour, uint32(math.Max(0, part)*256))
			} else {
				t.tint = tint{}
			}
			t.tinted = colour
			setAttribute(t.window, 34, colour)
		}
		if !t.gliding() {
			continue
		}
		if t.slot.empty() || t.floating || t.whole || !m.on(t) || isTrue(pIsIconic, t.window) || isTrue(pIsZoomed, t.window) || t.full() {
			t.glide = glide{}
			continue
		}
		if time.Since(t.glide.began) >= time.Duration(t.glide.how.ms)*time.Millisecond {
			t.glide = glide{}
			m.put(t, t.slot)
			continue
		}
		going = true
		seen := seenRect(t.window)
		if t.waits(seen, time.Second) {
			continue // not more than one step that isn't done
		}
		if next := between(t.glide.from, t.slot, t.glide.how.at(time.Since(t.glide.began))); next != seen {
			m.put(t, next)
		}
	}
	return going
}

// glideStep is step, and what depends on it.
func (m *manager) glideStep() bool {
	going := m.step()
	m.trims()
	return going
}

// between gives a place on the way.
func between(from, to rect, part float64) rect {
	rest := 1 - part
	at := func(a, b int32) int32 { return b + int32(float64(a-b)*rest) }
	return rect{at(from.left, to.left), at(from.top, to.top), at(from.right, to.right), at(from.bottom, to.bottom)}
}

// put moves a window, and makes up for its invisible edge.
func (m *manager) put(t *tile, place rect) {
	outer, seen := outerRect(t.window), seenRect(t.window)
	if !framed(t.window) || outerRect(t.window) != outer {
		return // it begins to fill the screen, or moves, just now
	}
	if edge := scaled(40); outer.left < seen.left-edge || outer.top < seen.top-edge || outer.right > seen.right+edge || outer.bottom > seen.bottom+edge ||
		outer.left > seen.left || outer.top > seen.top || outer.right < seen.right || outer.bottom < seen.bottom {
		outer = seen // measured at different moments, so it says nothing
	}
	if seen == place && (t.sent == place || t.sent.empty()) {
		return
	}
	t.sent, t.sentAt = place, time.Now()
	want := rect{place.left + outer.left - seen.left, place.top + outer.top - seen.top, place.right + outer.right - seen.right, place.bottom + outer.bottom - seen.bottom}
	if !t.gliding() && !m.live {
		m.gave(t, want) // not each step on the way
	}
	done, _, problem := pSetWindowPos.Call(t.window, 0, num(want.left), num(want.top), num(want.width()), num(want.height()), posNoOrder|posNoActivate|posAsync)
	if done == 0 {
		m.refused = append(m.refused, t.title+" "+problem.Error())
		if problem == accessDenied {
			// It runs as administrator, and then we may not touch it.
			m.skip[t.window] = true
			t.floating, t.fixed = true, true
		}
	}
}

// framed reports whether a window has a frame or a title. Programs take that
// away when they fill the screen.
func framed(window uintptr) bool { return call(pGetWindowLongPtr, window, num(-16))&0x00CF0000 != 0 }

// giveBack helps a window that began to fill the screen while our last request
// was still on its way. That came later, and made it small again. It reports
// whether to look again.
func (m *manager) giveBack(t *tile) bool {
	if t.sent.empty() || time.Since(t.sentAt) > 10*time.Second || framed(t.window) {
		return false
	}
	t.glide = glide{}
	if !m.on(t) || seenRect(t.window) != t.sent || isTrue(pIsIconic, t.window) || isTrue(pIsZoomed, t.window) {
		return true
	}
	t.sent = rect{} // only once
	full := aboutMonitor(monitorOf(t.window)).full
	call(pSetWindowPos, t.window, 0, num(full.left), num(full.top), num(full.width()), num(full.height()), posNoOrder|posNoActivate|posAsync)
	return true
}
