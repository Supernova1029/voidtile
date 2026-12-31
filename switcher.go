package main

import (
	"fmt"
	"sort"
	"sync/atomic"
	"time"
)

// Changing windows with Alt+Tab, and all windows at once with Win+Tab. The
// windows are shown with live pictures. It never takes the focus: the keys come
// from listenKeys, so nothing is different for the window in use until the
// user has chosen.

const (
	switchHeld  = 1 // until the user lets go of Alt
	switchStays = 2 // until the user chooses

	switchDone  = 0 // what listenKeys tells, besides keys
	switchDelay = 90 * time.Millisecond
	switchFade  = 110 * time.Millisecond
)

// switchState says which of the two is going on, and switchMods which key is
// held for it. listenKeys sets them, so that a quick user isn't faster.
var (
	switchState atomic.Int32
	switchMods  atomic.Uint32
)

type switcher struct {
	list   []*choice
	chosen int
	window uintptr
	dim    uintptr
	cells  []rect
	began  time.Time
	shown  time.Time
	mouse  point
	moved  bool
}

// choice is a window to choose.
type choice struct {
	window uintptr
	tile   *tile // nil: the settings say that we leave it alone
	title  string
	icon   uintptr
	thumb  uintptr
}

var theSwitcher *switcher

// choices lists all windows, the ones used last first.
func (m *manager) choices() []*choice {
	var list []*choice
	for _, t := range m.tiles {
		if isTrue(pIsWindow, t.window) {
			list = append(list, &choice{window: t.window, tile: t, title: t.title, icon: t.icon})
		}
	}
	sort.SliceStable(list, func(i, j int) bool { return list[i].tile.used > list[j].tile.used })
	front := inFront()
	collecting = func(window uintptr) {
		if m.skip[window] && m.program(window) {
			list = append(list, &choice{window: window, title: textOf(window), icon: iconOf(window)})
		}
	}
	call(pEnumWindows, enumProc, 0)
	for i, one := range list { // the one in use is always the first
		if one.window == front {
			copy(list[1:i+1], list[:i])
			list[0] = one
			break
		}
	}
	return list
}

// switchTo is the action: next, previous or all.
func (p *program) switchWindows(how string) {
	if switchState.Load() == 0 { // not from the keyboard, so nothing is held
		if switchState.Store(switchStays); pretend.on && how != "all" {
			switchState.Store(switchHeld)
		}
	}
	s := theSwitcher
	if s != nil {
		if how == "all" {
			s.end(false)
		} else if how == "previous" {
			s.move(-1)
		} else {
			s.move(1)
		}
		return
	}
	s = &switcher{list: p.manager.choices(), began: time.Now(), mouse: point{-1, -1}}
	if len(s.list) == 0 {
		switchState.Store(0)
		return
	}
	for name, one := range theShell.open {
		if name != "" && !one.conf.message && !one.conf.volume {
			one.close()
		}
	}
	theSwitcher = s
	if inFront() == s.list[0].window || how == "all" {
		s.chosen = 0
	} else {
		s.chosen = -1 // the desktop is in use, so the first one is next
	}
	if how == "next" {
		s.move(1)
	} else if how == "previous" {
		s.chosen = 0
		s.move(-1)
	}
	wait := uintptr(switchDelay / time.Millisecond) // quick ones don't see anything
	if switchState.Load() == switchStays {
		wait = 1
	}
	call(pSetTimer, p.window, timerSwitch, wait, 0)
}

func (s *switcher) move(step int) {
	count := len(s.list)
	s.chosen = ((s.chosen+step)%count + count) % count
	s.redraw()
}

// key is one that was pressed while this is open.
func (s *switcher) key(key uint32, back bool) {
	if key == switchDone {
		if switchState.Load() != switchStays {
			s.end(true)
		}
		return
	}
	row := 1 // how many are next to each other
	for row < len(s.cells) && s.cells[row].top == s.cells[0].top {
		row++
	}
	switch key {
	case 0x09:
		if back {
			s.move(-1)
		} else {
			s.move(1)
		}
	case 0x25:
		s.move(-1)
	case 0x27:
		s.move(1)
	case 0x26:
		if s.chosen >= row {
			s.move(-row)
		}
	case 0x28:
		if s.chosen/row < (len(s.list)-1)/row {
			s.move(min(row, len(s.list)-1-s.chosen))
		}
	case 0x0D, 0x20:
		s.end(true)
	case 0x1B:
		s.end(false)
	case 0x2E:
		s.shut(s.chosen)
	}
}

// shut closes one of the windows.
func (s *switcher) shut(which int) {
	if which >= 0 && which < len(s.list) {
		call(pPostMessage, s.list[which].window, wmClose, 0, 0)
	}
}

// end closes it, and goes to the window that was chosen.
func (s *switcher) end(choose bool) {
	call(pKillTimer, app.window, timerSwitch)
	theSwitcher = nil
	switchState.Store(0)
	for _, one := range s.list {
		one.drop()
	}
	if s.window != 0 {
		call(pDestroyWindow, s.window)
	}
	if s.dim != 0 {
		call(pDestroyWindow, s.dim)
	}
	if !choose || s.chosen < 0 || s.chosen >= len(s.list) {
		return
	}
	one, m := s.list[s.chosen], app.manager
	if !isTrue(pIsWindow, one.window) {
		return
	}
	if t := m.find(one.window); t != nil && !m.on(t) && !m.paused {
		m.goTo(t.workspace)
	}
	activate(one.window)
}

func (one *choice) drop() {
	if one.thumb != 0 {
		call(pThumbRemove, one.thumb)
		one.thumb = 0
	}
}

// again looks whether windows came or went.
func (s *switcher) again() {
	var now uintptr
	if s.chosen >= 0 && s.chosen < len(s.list) {
		now = s.list[s.chosen].window
	}
	list := app.manager.choices()
	same := len(list) == len(s.list)
	for i := 0; same && i < len(list); i++ {
		same = list[i].window == s.list[i].window
	}
	if same {
		return
	}
	for _, one := range s.list {
		one.drop()
	}
	if s.list = list; len(list) == 0 {
		s.end(false)
		return
	}
	s.chosen = min(max(s.chosen, 0), len(list)-1)
	for i, one := range list {
		if one.window == now {
			s.chosen = i
		}
	}
	if s.window != 0 {
		s.settle()
	}
}

// step shows it, and lets it come up softly.
func (s *switcher) step() {
	if s.window == 0 {
		s.open()
		s.shown = time.Now()
	}
	strong := 1.0
	if since := time.Since(s.shown); app.config.motion && since < switchFade {
		strong = float64(since) / float64(switchFade)
	}
	call(pSetLayered, s.window, 0, uintptr(30+225*strong), 2)
	if strong < 1 {
		call(pSetTimer, app.window, timerSwitch, 10, 0)
	} else {
		call(pKillTimer, app.window, timerSwitch)
	}
}

func (s *switcher) open() {
	if switchState.Load() == switchStays {
		s.dim = newWindow("voidtile.dark", "", func(window uintptr, id uint32, w, l uintptr) uintptr {
			switch id {
			case wmPaint:
				c := startPaint(window)
				c.fill(c.area, 0)
				c.finish()
				return 0
			case wmLeftUp, wmRightUp:
				if theSwitcher != nil {
					theSwitcher.end(false)
				}
				return 0
			}
			return otherwise(window, id, w, l)
		}, wsPopup, exTool|exTop|exNoActivate|exLayered, aboutMonitor(primaryMonitor()).full)
		call(pSetLayered, s.dim, 0, 120, 2)
		call(pShowWindow, s.dim, swShowNoFocus)
	}
	s.window = newWindow("voidtile.switcher", "voidtile switcher", func(window uintptr, id uint32, w, l uintptr) uintptr {
		if theSwitcher == nil {
			return otherwise(window, id, w, l)
		}
		return theSwitcher.handle(window, id, w, l)
	}, wsPopup, exTool|exTop|exNoActivate|exLayered, rect{0, 0, 10, 10})
	setAttribute(s.window, 33, 2) // round corners
	setAttribute(s.window, noFading, 1)
	setAttribute(s.window, 34, blend(app.config.back, app.config.text, 60))
	s.settle()
	call(pShowWindow, s.window, swShowNoFocus)
	call(pUpdateWindow, s.window)
}

// settle finds a size at which all of them fit.
func (s *switcher) settle() {
	screen := aboutMonitor(primaryMonitor()).work
	count := int32(len(s.list))
	gap, pad, head := scaled(10), scaled(16), scaled(30)
	wide := scaled(250)
	var row, lines, high int32
	for ; ; wide = wide * 9 / 10 {
		high = head + wide*9/16 + scaled(8)
		row = max(1, min(count, (screen.width()*9/10-2*pad+gap)/(wide+gap)))
		lines = (count + row - 1) / row
		if lines*(high+gap)+2*pad < screen.height()*9/10 || wide < scaled(90) {
			break
		}
	}
	all := point{row*(wide+gap) - gap + 2*pad, lines*(high+gap) - gap + 2*pad}
	x, y := screen.middle()
	call(pSetWindowPos, s.window, 0, num(x-all.x/2), num(y-all.y/2), num(all.x), num(all.y), posNoActivate)
	s.cells = s.cells[:0]
	for i := int32(0); i < count; i++ {
		left := pad + i%row*(wide+gap)
		if last := count - (lines-1)*row; i/row == lines-1 { // the last line stands in the middle
			left += (row - last) * (wide + gap) / 2
		}
		top := pad + i/row*(high+gap)
		s.cells = append(s.cells, rect{left, top, left + wide, top + high})
	}
	for i, one := range s.list {
		s.picture(one, s.cells[i], head)
	}
	s.redraw()
}

// picture shows what is in a window, if it is on the screen.
func (s *switcher) picture(one *choice, cell rect, head int32) {
	if pretend.on || !isTrue(pIsWindowVisible, one.window) || isTrue(pIsIconic, one.window) || hiddenBySystem(one.window) {
		one.drop()
		return
	}
	if one.thumb == 0 && call(pThumbRegister, s.window, one.window, ptr(&one.thumb))&0xffffffff != 0 {
		one.thumb = 0
		return
	}
	var size [2]int32
	call(pThumbSize, one.thumb, ptr(&size))
	if size[0] < 1 || size[1] < 1 {
		return
	}
	edge := scaled(8)
	room := rect{cell.left + edge, cell.top + head, cell.right - edge, cell.bottom - edge}
	part := min(float64(room.width())/float64(size[0]), float64(room.height())/float64(size[1]))
	wide, high := int32(float64(size[0])*part), int32(float64(size[1])*part)
	x, y := room.middle()
	placePicture(one.thumb, rect{x - wide/2, y - high/2, x - wide/2 + wide, y - high/2 + high}, rect{}, 1)
}

func (s *switcher) redraw() {
	if s.window != 0 {
		call(pInvalidateRect, s.window, 0, 0)
	}
}

func (s *switcher) handle(window uintptr, id uint32, w, l uintptr) uintptr {
	at := point{int32(int16(l)), int32(int16(l >> 16))}
	over := -1
	for i, cell := range s.cells {
		if cell.has(at.x, at.y) {
			over = i
		}
	}
	switch id {
	case wmPaint:
		c := startPaint(window)
		s.draw(c)
		c.finish()
		return 0
	case wmMouseMove:
		// It may have come up under the mouse, which is no reason to choose.
		if s.mouse != (point{-1, -1}) && s.mouse != at && over >= 0 && over != s.chosen {
			s.chosen = over
			s.redraw()
		}
		s.mouse = at
		return 0
	case wmLeftUp:
		if over >= 0 {
			s.chosen = over
			s.end(true)
		}
		return 0
	case wmMiddleUp:
		s.shut(over)
		return 0
	}
	return otherwise(window, id, w, l)
}

func (s *switcher) draw(c *canvas) {
	conf := app.config
	pen := &pen{c: c, conf: conf, m: app.manager}
	plain := newItem("")
	font, small := pen.font(plain, 1), pen.font(plain, 0.85)
	c.fill(c.area, conf.back)
	head, edge := scaled(30), scaled(8)
	for i, one := range s.list {
		if i >= len(s.cells) {
			break
		}
		cell := s.cells[i]
		card := blend(conf.back, conf.text, 16)
		if i == s.chosen {
			line := scaled(2)
			c.curve(rect{cell.left - line, cell.top - line, cell.right + line, cell.bottom + line}, float64(scaled(12)), conf.active)
			card = blend(conf.back, conf.text, 40)
		}
		c.curve(cell, float64(scaled(10)), card)
		_, y := rect{0, cell.top, 0, cell.top + head}.middle()
		x, size := cell.left+edge, scaled(16)
		if one.icon != 0 {
			c.icon(one.icon, x, y-size/2, size)
			x += size + edge
		}
		words := rect{x, cell.top, cell.right - edge, cell.top + head}
		if where := one.where(); where != "" {
			wide := c.width(where, small) + scaled(6)
			c.text(rect{words.right - wide, words.top, words.right, words.bottom}, where, small, blend(card, conf.text, 150), textRight)
			words.right -= wide + scaled(4)
		}
		c.text(words, one.title, font, conf.text, textLeft)
		if one.thumb == 0 && one.icon != 0 { // no picture, so its sign
			big := min(scaled(48), cell.height()/2)
			x, y := rect{cell.left, cell.top + head, cell.right, cell.bottom - edge}.middle()
			c.icon(one.icon, x-big/2, y-big/2, big)
		}
	}
}

// where says in which workspace a window is, if it isn't this one.
func (one *choice) where() string {
	m := app.manager
	switch {
	case one.tile == nil || m.on(one.tile):
		return ""
	case one.tile.workspace >= firstSpecial:
		return "special"
	}
	return fmt.Sprint(one.tile.workspace)
}
