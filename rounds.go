package main

import (
	"math"
	"strconv"
	"sync/atomic"
)

// Windows rounds the corners of windows by 8 pixels, and nothing else is
// possible. For more, four small windows of our own lie over the corners. They
// show the wallpaper that is behind, and the border.

var pPrintWindow = user32.NewProc("PrintWindow")

// trim is what lies over the corners of a window.
type trim struct {
	pieces [4]uintptr
	at     rect   // where the window was then
	colour uint32 // of the border
}

// backdrop holds the wallpaper behind the corners, by place.
type backdrop struct {
	parts  map[point][]uint32
	size   int32
	wanted map[point]bool
	busy   atomic.Bool
	fresh  chan map[point][]uint32
}

func (c *config) setRounding(value string) error {
	if n, err := strconv.Atoi(value); err == nil && n > 1 && n <= 40 {
		c.rounding, c.corner = true, int32(n)
		return nil
	}
	c.corner = 0
	return yesNo(func(c *config, on bool) { c.rounding = on })(c, value)
}

// spots gives where the four pieces of a window lie.
func spots(r rect, size int32) [4]point {
	return [4]point{{r.left, r.top}, {r.right - size, r.top}, {r.left, r.bottom - size}, {r.right - size, r.bottom - size}}
}

// trims puts the pieces where they belong. It is quick if nothing changed.
func (m *manager) trims() {
	radius := scaled(m.config.corner)
	size := radius + 1
	if m.config.corner == 0 || !m.config.rounding {
		for _, t := range m.tiles {
			t.trim.drop()
		}
		return
	}
	b := &m.backdrop
	if b.parts == nil || b.size != size {
		b.parts, b.size = map[point][]uint32{}, size
	}
	missing := map[point]bool{}
	for _, t := range m.tiles {
		// Only over the wallpaper: with another window behind it, we don't
		// know what would be there.
		if t.workspace != m.workspace || t.slot.empty() || t.floating || t.pinned || t.whole || t.waiting || t.gliding() || m.slide != nil || m.held != nil && m.held.tile == t || m.dragging ||
			!isTrue(pIsWindowVisible, t.window) || isTrue(pIsIconic, t.window) || isTrue(pIsZoomed, t.window) || seenRect(t.window) != t.slot || t.full() {
			t.trim.drop()
			continue
		}
		colour := t.colour
		if !t.tint.began.IsZero() {
			colour = t.tinted
		}
		places := spots(t.slot, size)
		if t.trim.at != t.slot || t.trim.colour != colour || t.trim.pieces[0] == 0 {
			ready := true
			for _, at := range places {
				if b.parts[at] == nil {
					missing[at], ready = true, false
				}
			}
			if !ready {
				t.trim.drop()
				continue
			}
			for i, at := range places {
				t.trim.show(i, at, size, radius, colour, m.config.border, b.parts[at])
			}
			t.trim.at, t.trim.colour = t.slot, colour
		}
		t.trim.follow(t.window)
	}
	if len(missing) > 0 {
		b.fetch(missing, size)
	}
}

func (t *trim) drop() {
	for i, one := range t.pieces {
		if one != 0 {
			call(pDestroyWindow, one)
			t.pieces[i] = 0
		}
	}
}

// show draws one piece.
func (t *trim) show(i int, at point, size, radius int32, colour uint32, border bool, behind []uint32) {
	if t.pieces[i] == 0 {
		t.pieces[i] = newWindow("voidtile.round", "", otherwise, wsPopup, exTool|exNoActivate|exLayered|exThrough, rect{at.x, at.y, at.x + size, at.y + size})
		setAttribute(t.pieces[i], noFading, 1)
	}
	c := newCanvas(size, size)
	defer c.free()
	if c.bits == nil {
		return
	}
	r, usual := float64(radius), float64(8*call(pGetDpiForSystem))/96
	line, shade := swapped(colour), 0.92 // the shadow of the window
	if i >= 2 {
		shade = 0.82
	}
	for y := int32(0); y < size; y++ {
		row := c.row(y)
		for x := range row {
			// From the outer corner.
			dx, dy := float64(x)+0.5, float64(y)+0.5
			if i%2 == 1 {
				dx = float64(size) - dx
			}
			if i >= 2 {
				dy = float64(size) - dy
			}
			if dx >= r || dy >= r {
				continue
			}
			// What Windows cuts off itself already shows what is behind, and
			// the shadow of the window too.
			if dx < usual && dy < usual && math.Hypot(usual-dx, usual-dy) > usual+0.8 {
				continue
			}
			far := math.Hypot(r-dx, r-dy)
			outside := min(1, max(0, far-r+0.5))
			edge := 0.0
			if border && colour <= 0xffffff {
				edge = min(1, max(0, far-r+1.5)) - outside
			}
			under := behind[int(y)*int(size)+x]
			part := func(shift uint32) uint32 {
				return uint32(float64(under>>shift&0xff)*outside*shade+float64(line>>shift&0xff)*edge) << shift
			}
			if alpha := uint32((outside + edge) * 255); alpha > 0 {
				row[x] = alpha<<24 | part(16) | part(8) | part(0)
			}
		}
	}
	call(pGdiFlush)
	area, zero, mode := point{size, size}, point{}, uint32(0x01ff0000)
	call(pUpdateLayered, t.pieces[i], 0, ptr(&at), ptr(&area), c.dc, ptr(&zero), 0, ptr(&mode), 2)
	call(pShowWindow, t.pieces[i], swShowNoFocus)
}

// follow keeps the pieces right over their window, and under everything that
// lies over it.
func (t *trim) follow(window uintptr) {
	ours := map[uintptr]bool{}
	for _, one := range t.pieces {
		ours[one] = true
	}
	over, count := call(pGetWindow, window, 3), 0
	for over != 0 && ours[over] {
		over = call(pGetWindow, over, 3)
		count++
	}
	if count == len(t.pieces) {
		return
	}
	if over != 0 && uint32(call(pGetWindowLongPtr, over, num(-20)))&exTop != 0 {
		over = 0 // it is the first of the normal ones
	}
	for _, one := range t.pieces {
		call(pSetWindowPos, one, over, 0, 0, 0, 0, posNoMove|posNoSize|posNoActivate)
	}
}

// fetch reads the wallpaper beside the rest, in case the desktop is busy.
func (b *backdrop) fetch(places map[point]bool, size int32) {
	if b.busy.Swap(true) {
		return
	}
	if b.fresh == nil {
		b.fresh = make(chan map[point][]uint32, 1)
	}
	window, answer := app.window, b.fresh
	go func() {
		defer b.busy.Store(false)
		desktop := call(pFindWindow, wide("Progman"), 0)
		if desktop == 0 {
			return
		}
		all := outerRect(desktop)
		c := newCanvas(all.width(), all.height())
		defer c.free()
		if c.bits == nil || call(pPrintWindow, desktop, c.dc, 2) == 0 {
			return
		}
		call(pGdiFlush)
		found := map[point][]uint32{}
		for at := range places {
			part := make([]uint32, 0, size*size)
			for y := at.y - all.top; y < at.y-all.top+size; y++ {
				for x := at.x - all.left; x < at.x-all.left+size; x++ {
					colour := uint32(0)
					if x >= 0 && y >= 0 && x < c.area.right && y < c.area.bottom {
						colour = c.row(y)[x] & 0xffffff
					}
					part = append(part, colour)
				}
			}
			found[at] = part
		}
		select {
		case <-answer: // nobody looked at the last one
		default:
		}
		answer <- found
		call(pPostMessage, window, msgBackdrop, 0, 0)
	}()
}

// arrived takes what fetch found.
func (m *manager) arrived() {
	select {
	case found := <-m.backdrop.fresh:
		if len(m.backdrop.parts) > 400 {
			clear(m.backdrop.parts)
		}
		for at, part := range found {
			if len(part) == int(m.backdrop.size*m.backdrop.size) {
				m.backdrop.parts[at] = part
			}
		}
		m.trims()
	default:
	}
}

// redecorate forgets the wallpaper, because there is another one.
func (m *manager) redecorate() {
	m.backdrop.parts = nil
	for _, t := range m.tiles {
		t.trim.at = rect{}
	}
}
