package main

import (
	"sort"
	"sync/atomic"
	"time"
	"unsafe"
)

// Workspaces slide in and out. The windows themselves stay where they are:
// over them lies a window of our own, in which Windows shows live pictures of
// them. So a slow program can't make it stutter, and nothing is in the wrong
// place if we should be stopped halfway.

var (
	pThumbRegister = dwmapi.NewProc("DwmRegisterThumbnail")
	pThumbRemove   = dwmapi.NewProc("DwmUnregisterThumbnail")
	pThumbUpdate   = dwmapi.NewProc("DwmUpdateThumbnailProperties")
	pThumbSize     = dwmapi.NewProc("DwmQueryThumbnailSourceSize")
	pDwmFlush      = dwmapi.NewProc("DwmFlush")
	pUpdateWindow  = user32.NewProc("UpdateWindow")
)

// sliding says what kind of movement it is.
type sliding struct {
	special, opening bool
	way              int32 // 1: the new ones come from the right
}

type slider struct {
	sliding
	how      movement
	window   uintptr
	area     rect
	desktop  uintptr // the picture of the wallpaper
	pictures []*livePicture
	asked    time.Time
	began    time.Time
	hid      time.Time // when the old windows were told to go
	over     atomic.Bool
}

// livePicture is the live picture of a window.
type livePicture struct {
	thumb uintptr
	tile  *tile
	stays bool // it doesn't move
	comes bool
	whole bool // the picture has the invisible edge too
	was   rect // where the window was at the start
}

// slideRest is until when there are no movements, because Windows was too busy
// for the last one.
var slideRest time.Time

const noFading = 3 // the number of that setting of a window

var slideAsked atomic.Bool // a step that the program hasn't done yet

// shown gives the windows on the screen, from back to front.
func (m *manager) shown() []*tile {
	var list []*tile
	for _, t := range m.tiles {
		if m.on(t) && !t.waiting && isTrue(pIsWindowVisible, t.window) && !isTrue(pIsIconic, t.window) {
			list = append(list, t)
		}
	}
	return m.stacked(list)
}

// stacked sorts windows from back to front.
func (m *manager) stacked(list []*tile) []*tile {
	order, count := map[uintptr]int{}, 0
	collecting = func(window uintptr) { count++; order[window] = count }
	call(pEnumWindows, enumProc, 0)
	list = append([]*tile(nil), list...)
	sort.SliceStable(list, func(a, b int) bool { return order[list[a].window] > order[list[b].window] })
	return list
}

// slideTo starts the movement from the windows that were there to the new
// ones. The caller has already changed which workspace is on the screen.
func (m *manager) slideTo(before, come []*tile, kind sliding) {
	name := "workspaces"
	if kind.special {
		name = "specialWorkspace"
	}
	how := m.config.moveOf(name)
	if how.ms <= 0 || m.paused || time.Now().Before(slideRest) || len(before)+len(come) == 0 {
		return
	}
	s := &slider{sliding: kind, how: how, asked: time.Now()}
	monitor := primaryMonitor()
	about := aboutMonitor(monitor)
	s.area = about.work
	if m.only != "" {
		s.area = m.config.leaves(about.full, about.work)
	}
	inside := func(t *tile) bool { return t.monitor == monitor || t.monitor == 0 }
	for _, list := range [][]*tile{before, come} {
		for _, t := range list {
			if inside(t) && t.full() {
				s.area = about.full // it covers the bar too
			}
		}
	}
	s.window = newWindow("voidtile.slide", "", func(window uintptr, id uint32, w, l uintptr) uintptr {
		if id == wmPaint {
			c := startPaint(window)
			c.fill(c.area, 0)
			c.finish()
			return 0
		}
		return otherwise(window, id, w, l)
	}, wsPopup, exTool|exTop|exNoActivate|exLayered|exThrough, s.area)
	if s.window == 0 {
		return
	}
	call(pSetLayered, s.window, 0, 255, 2)
	setAttribute(s.window, noFading, 1)
	if desktop := call(pFindWindow, wide("Progman"), 0); desktop != 0 {
		s.desktop = s.register(desktop)
	}
	add := func(t *tile, comes bool) {
		if !inside(t) {
			return
		}
		// Windows would fade it in or out by itself, on top of this.
		setAttribute(t.window, noFading, 1)
		one := &livePicture{tile: t, comes: comes, thumb: s.register(t.window), was: seenRect(t.window)}
		one.stays = m.on(t) && !comes
		if one.thumb != 0 {
			var size [2]int32
			call(pThumbSize, one.thumb, ptr(&size))
			outer := outerRect(t.window)
			one.whole = size == [2]int32{outer.width(), outer.height()}
		}
		s.pictures = append(s.pictures, one)
	}
	for _, t := range before {
		add(t, false)
	}
	for _, t := range m.stacked(come) {
		add(t, true)
	}
	m.slide = s
	if time.Since(s.asked) > 120*time.Millisecond { // nobody wants to wait for that
		slideRest = time.Now().Add(10 * time.Second)
		s.pack(m)
		return
	}
	s.draw(m, 0)
	// Under the bar and the frame, and over all windows.
	call(pSetWindowPos, s.window, theShell.lowest(), 0, 0, 0, 0, posNoMove|posNoSize|posNoActivate)
	call(pShowWindow, s.window, swShowNoFocus)
	call(pUpdateWindow, s.window)
	window := app.window
	// While the screen is off, Windows may not draw anything for a long time.
	call(pSetTimer, window, timerSlide, 40, 0)
	go func() { // in step with the screen
		for !s.over.Load() {
			start := time.Now()
			if !pretend.on {
				call(pDwmFlush)
			}
			if time.Since(start) < 2*time.Millisecond {
				time.Sleep(8 * time.Millisecond)
			}
			if !slideAsked.Swap(true) {
				call(pPostMessage, window, msgSlide, 0, 0)
			}
		}
	}()
}

func (s *slider) register(window uintptr) uintptr {
	if pretend.on || time.Since(s.asked) > 120*time.Millisecond {
		return 0 // an invisible desktop has no pictures
	}
	var thumb uintptr
	if call(pThumbRegister, s.window, window, ptr(&thumb))&0xffffffff != 0 {
		return 0
	}
	return thumb
}

// show places a live picture. from is the part of the window to show, or
// empty for all of it.
func (s *slider) show(thumb uintptr, at, from rect, strong float64) {
	placePicture(thumb, rect{at.left - s.area.left, at.top - s.area.top, at.right - s.area.left, at.bottom - s.area.top}, from, strong)
}

// placePicture does that in the window that the picture is for.
func placePicture(thumb uintptr, at, from rect, strong float64) {
	if thumb == 0 {
		return
	}
	// The fields of this one stand close together, without any filling.
	var raw [48]byte
	flags := uint32(1 | 4 | 8)
	if !from.empty() {
		flags |= 2
	}
	*(*uint32)(unsafe.Pointer(&raw[0])) = flags
	*(*rect)(unsafe.Pointer(&raw[4])) = at
	*(*rect)(unsafe.Pointer(&raw[20])) = from
	raw[36] = byte(255 * min(1, max(0, strong)))
	raw[40] = 1 // visible
	call(pThumbUpdate, thumb, ptr(&raw[0]))
}

// draw puts all pictures where they are after a part of the movement.
func (s *slider) draw(m *manager, part float64) {
	dark := 0.0
	if s.special {
		if dark = float64(m.config.dimSpecial) / 100 * part; !s.opening {
			dark = float64(m.config.dimSpecial) / 100 * (1 - part)
		}
	}
	if s.desktop != 0 {
		all := outerRect(call(pFindWindow, wide("Progman"), 0))
		s.show(s.desktop, s.area, rect{s.area.left - all.left, s.area.top - all.top, s.area.right - all.left, s.area.bottom - all.top}, 1-dark)
	}
	far := s.area.width()
	if s.how.vertical {
		far = s.area.height()
	}
	if s.how.fade && s.how.part == 0 {
		far = 0
	} else if s.how.part > 0 {
		far = int32(float64(far) * s.how.part)
	}
	for _, one := range s.pictures {
		outer, seen := outerRect(one.tile.window), seenRect(one.tile.window)
		at := seen
		if slot := one.tile.slot; !slot.empty() && !one.tile.full() {
			if one.comes {
				at = slot
			} else if one.stays { // the others make room, or get it back
				at = between(one.was, slot, part)
			}
		}
		if one.whole {
			at = rect{at.left + outer.left - seen.left, at.top + outer.top - seen.top, at.right + outer.right - seen.right, at.bottom + outer.bottom - seen.bottom}
		}
		strong, moved := 1.0, 0.0
		switch {
		case one.stays:
			strong = 1 - dark
		case one.comes:
			moved = 1 - part
		default:
			moved = -part
		}
		if !one.stays && s.how.fade {
			if strong = part; !one.comes {
				strong = 1 - part
			}
		}
		way := s.way
		if s.special { // it comes from above, and goes there again
			way = -1
			if !one.comes {
				way = 1
			}
		}
		by := int32(moved * float64(far) * float64(way))
		if s.how.vertical {
			at.top, at.bottom = at.top+by, at.bottom+by
		} else {
			at.left, at.right = at.left+by, at.right+by
		}
		s.show(one.thumb, at, rect{}, strong)
	}
}

// slideStep goes on with the movement.
func (m *manager) slideStep() {
	s := m.slide
	if s == nil {
		return
	}
	if s.began.IsZero() {
		for _, one := range s.pictures {
			t, late := one.tile, time.Since(s.asked)
			if one.comes && late < 150*time.Millisecond && !isTrue(pIsWindowVisible, t.window) {
				return // its picture would still be empty
			}
			if one.comes && late < 250*time.Millisecond && !t.slot.empty() && !t.full() && seenRect(t.window) != t.slot {
				return // or have the wrong size
			}
		}
		s.began = time.Now()
	}
	part := s.how.at(time.Since(s.began))
	s.draw(m, part)
	if time.Since(s.began) < time.Duration(s.how.ms)*time.Millisecond {
		return
	}
	if s.hid.IsZero() {
		s.hid = time.Now()
		m.sendAway()
		return
	}
	if time.Since(s.hid) < 300*time.Millisecond {
		for _, t := range m.tiles {
			if !m.on(t) && isTrue(pIsWindowVisible, t.window) && call(pIsHung, t.window) == 0 {
				return // it would be seen for a moment
			}
		}
	}
	m.endSlide()
}

// sendAway hides all windows that are not in this workspace.
func (m *manager) sendAway() {
	for _, t := range m.tiles {
		if !m.on(t) && !t.fixed && isTrue(pIsWindowVisible, t.window) {
			m.away(t, true)
			m.ask(t, swHide)
		}
	}
}

// endSlide stops the movement, wherever it is.
func (m *manager) endSlide() {
	s := m.slide
	if s == nil {
		return
	}
	call(pKillTimer, app.window, timerSlide)
	hid := !s.hid.IsZero()
	s.pack(m)
	if !hid {
		m.sendAway()
	}
	m.settleSoon()
}

// pack puts everything away that was needed for the movement.
func (s *slider) pack(m *manager) {
	m.slide = nil
	s.over.Store(true)
	for _, one := range s.pictures {
		if one.thumb != 0 {
			call(pThumbRemove, one.thumb)
		}
		if m.on(one.tile) { // the others when they are back
			setAttribute(one.tile.window, noFading, 0)
		}
	}
	if s.desktop != 0 {
		call(pThumbRemove, s.desktop)
	}
	call(pDestroyWindow, s.window)
}

// lowest gives the hindmost of our windows that lie over everything, or what
// means the very front if there are none.
func (s *shell) lowest() uintptr {
	ours := map[uintptr]bool{}
	for _, one := range s.frame {
		ours[one] = true
	}
	if app.bar != nil {
		ours[app.bar.window] = true
	}
	last := num(-1)
	if s.below {
		return last
	}
	collecting = func(window uintptr) {
		if ours[window] {
			last = window
		}
	}
	call(pEnumWindows, enumProc, 0)
	return last
}
