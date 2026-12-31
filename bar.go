package main

import (
	"fmt"
	"strconv"
	"strings"
	"time"
)

// bar is our own taskbar.
type bar struct {
	pill     slide // marks the workspace on the screen
	config   *config
	manager  *manager
	window   uintptr
	spots    []spot
	mouse    string // the item under the mouse
	testing  bool
	below    bool // a game or video covers the screen
	menu     func()
	openFile func()
}

// spot is a part of the bar that can be clicked.
type spot struct {
	at     rect
	item   *item
	window uintptr
	number int // of a workspace
	act    func(button int)
}

const barCallback = wmApp + 10

func newBar(c *config, m *manager, menu, openFile func()) *bar {
	b := &bar{config: c, manager: m, menu: menu, openFile: openFile, testing: m.only != ""}
	theBar = b
	b.window = newWindow("voidtile.bar", "voidtile bar", func(window uintptr, id uint32, w, l uintptr) uintptr {
		if theBar == nil {
			return otherwise(window, id, w, l)
		}
		return theBar.handle(window, id, w, l)
	}, wsPopup, exTool|exTop|exNoActivate, rect{0, 0, 10, 10})
	b.join()
	b.settle()
	call(pShowWindow, b.window, swShowNoFocus)
	return b
}

var theBar *bar

// join tells Windows that this is a taskbar.
func (b *bar) join() {
	if !b.testing {
		appBarMessage(0, &appBar{window: b.window, callback: barCallback})
	}
}

func (b *bar) close() {
	if !b.testing {
		appBarMessage(1, &appBar{window: b.window})
	}
	theBar = nil
	call(pDestroyWindow, b.window)
}

func (b *bar) upright() bool { return b.config.position == "left" || b.config.position == "right" }

// settle asks Windows for room at the edge of the screen and moves there.
// Maximized windows then stay clear of the bar.
func (b *bar) settle() {
	size := scaled(b.config.size)
	info := aboutMonitor(primaryMonitor())
	edges := map[string]uint32{"left": 0, "top": 1, "right": 2, "bottom": 3}
	data := appBar{window: b.window, edge: edges[b.config.position], area: info.full}
	cut := func() {
		switch b.config.position {
		case "left":
			data.area.right = data.area.left + size
		case "top":
			data.area.bottom = data.area.top + size
		case "right":
			data.area.left = data.area.right - size
		default:
			data.area.top = data.area.bottom - size
		}
	}
	cut()
	if !b.testing {
		appBarMessage(2, &data)
		cut()
		appBarMessage(3, &data)
	}
	call(pSetWindowPos, b.window, layer(b.below), num(data.area.left), num(data.area.top), num(data.area.width()), num(data.area.height()), posNoActivate)
	b.redraw()
}

// layer says after which window ours belong: over all others, or right behind
// the game in front. Never at the very bottom. Windows puts what is minimized
// just then behind the last window, and if that is ours and comes to the front
// again, it takes the other one along. That would stay over all others.
func layer(below bool) uintptr {
	if !below {
		return num(-1)
	}
	front := inFront()
	switch {
	case front == 0 || processOf(front) == ourProcess: // a panel of ours, over the game
		return 1
	case uint32(call(pGetWindowLongPtr, front, num(-20)))&exTop != 0:
		return num(-2) // under all that is always on top
	}
	return front
}

// makeWay goes behind a game or video, or comes back.
func (b *bar) makeWay(below bool) {
	if b.below == below {
		return
	}
	b.below = below
	call(pSetWindowPos, b.window, layer(below), 0, 0, 0, 0, posNoSize|posNoMove|posNoActivate)
}

func (b *bar) redraw() { call(pInvalidateRect, b.window, 0, 0) }

func (b *bar) handle(window uintptr, id uint32, w, l uintptr) uintptr {
	switch id {
	case wmPaint:
		b.paint()
		return 0
	case wmTimer:
		b.redraw()
		return 0
	case wmEraseBkgnd:
		return 1
	case barCallback:
		switch w {
		case 1: // something else took room at this edge
			b.settle()
		case 2: // a game or video covers the screen, or no longer
			app.soon(1)
		}
		return 0
	case wmLeftUp, wmMiddleUp:
		b.click(int32(int16(l)), int32(int16(l>>16)), id == wmMiddleUp)
		return 0
	case wmRightUp:
		x, y := int32(int16(l)), int32(int16(l>>16))
		for _, s := range b.spots {
			if s.at.has(x, y) && s.item != nil && clicked(s, true, false) {
				return 0
			}
		}
		b.menu()
		return 0
	case wmMouseMove:
		b.over(int32(int16(l)), int32(int16(l>>16)))
		return 0
	case wmMouseLeave:
		b.mouse = ""
		return 0
	case wmWheel:
		at := outerRect(window)
		x, y := int32(int16(l))-at.left, int32(int16(l>>16))-at.top
		notches(w, func(up bool) {
			if !scrolled(b.spots, x, y, up) {
				b.wheel(x, y, up)
			}
		})
		return 0
	}
	return otherwise(window, id, w, l)
}

func (b *bar) click(x, y int32, middle bool) {
	for i := len(b.spots) - 1; i >= 0; i-- { // the last one drawn is on top
		s := b.spots[i]
		if !s.at.has(x, y) {
			continue
		}
		if s.item == nil {
			b.openFile()
			return
		}
		if s.item.kind == "slider" {
			r := s.item.place
			part := float64(x-r.left) / float64(max(1, r.width()))
			if r.height() > r.width() {
				part = float64(r.bottom-y) / float64(max(1, r.height()))
			}
			setFact(s.item.value, min(max(part, 0), 1))
			return
		}
		if clicked(s, false, middle) {
			return
		}
	}
}

// clicked does what belongs to an item, and reports whether there was
// something.
func clicked(s spot, right, middle bool) bool {
	switch {
	case s.act != nil && right:
		s.act(rightButton)
	case s.act != nil && middle:
		s.act(middleButton)
	case s.act != nil:
		s.act(leftButton)
	case s.window != 0 && middle:
		call(pPostMessage, s.window, wmClose, 0, 0)
	case s.window != 0 && !right:
		activate(s.window)
	case s.number > 0 && !right && !middle:
		app.manager.switchTo(strconv.Itoa(s.number))
	case right && s.item.rightClick.action != "":
		app.do(s.item.rightClick)
	case !right && !middle && s.item.click.action != "":
		app.do(s.item.click)
	default:
		return false
	}
	return true
}

// wheel does what the settings say for the bar itself. With two things, the
// first half of the bar is for the first one.
func (b *bar) wheel(x, y int32, up bool) {
	list := b.config.scroll
	if len(list) == 0 {
		return
	}
	r := outerRect(b.window)
	at, long := x, r.width()
	if b.upright() {
		at, long = y, r.height()
	}
	what := list[min(max(int(at), 0)*len(list)/max(1, int(long)), len(list)-1)]
	sign := "-"
	if up {
		sign = "+"
	}
	if what == "workspaces" { // up is back, as on a page
		if sign = "+1"; up {
			sign = "-1"
		}
		app.do(bind{action: "workspace", more: sign})
		return
	}
	app.do(bind{action: what, more: sign + "5"})
}

var wheelRest int

// notches counts the steps of the wheel. A touchpad sends many small parts.
func notches(w uintptr, step func(up bool)) {
	turned := int(int16(w >> 16))
	if turned > 0 != (wheelRest > 0) {
		wheelRest = 0
	}
	wheelRest += turned
	for i := 0; i < 8 && (wheelRest >= 120 || wheelRest <= -120); i++ {
		up := wheelRest > 0
		if up {
			wheelRest -= 120
		} else {
			wheelRest += 120
		}
		step(up)
	}
}

func scrolled(spots []spot, x, y int32, up bool) bool {
	for i := len(spots) - 1; i >= 0; i-- {
		s := spots[i]
		if s.item == nil || !s.at.has(x, y) {
			continue
		}
		act := s.item.down
		if up {
			act = s.item.up
		}
		if act.action != "" {
			app.do(act)
			return true
		}
	}
	return false
}

// over opens the panel that belongs to the item under the mouse.
func (b *bar) over(x, y int32) {
	name, at := "", rect{}
	for _, s := range b.spots {
		if s.item != nil && s.item.hover != "" && s.at.has(x, y) {
			name, at = s.item.hover, s.at
		}
	}
	if name == b.mouse {
		return
	}
	b.mouse = name
	track := struct {
		size, what uint32
		window     uintptr
		wait       uint32
	}{size: 24, what: 2, window: b.window}
	call(pTrackMouse, ptr(&track))
	if name != "" && !b.below {
		place := outerRect(b.window)
		theShell.showAt(name, true, rect{at.left + place.left, at.top + place.top, at.right + place.left, at.bottom + place.top}, false, app.config.position)
	}
}

func (b *bar) paint() {
	c := startPaint(b.window)
	defer c.finish()
	b.paintOn(c)
}

func (b *bar) paintOn(c *canvas) {
	conf := b.config
	c.fill(c.area, conf.back)
	draw := &pen{c: c, conf: conf, m: b.manager, upright: b.upright(), pill: &b.pill}

	// Everything is worked out along the bar, whichever way it stands.
	long, thick := c.area.right, c.area.bottom
	if draw.upright {
		long, thick = thick, long
	}
	edge := scaled(conf.margin)
	at := func(from, to int32) rect {
		r := rect{from, edge, to, thick - edge}
		if draw.upright {
			r = r.flip()
		}
		return r
	}
	var windows *item
	from, to := edge, long-edge
	put := func(names []string, x int32, back bool, end int32) int32 {
		for i := range names {
			if back {
				i = len(names) - 1 - i
			}
			it := conf.items[names[i]]
			if it == nil {
				continue
			}
			if it.kind == "windows" {
				windows = it
				continue
			}
			n := draw.long(it, thick-2*edge)
			if !back && it.kind == "workspaces" && x+n > end-2*thick {
				draw.few = true // only the signs of the programs on the screen
				n = draw.long(it, thick-2*edge)
			}
			if !back && x+n > end {
				if n = end - x; n < thick-2*edge {
					n = 0 // there is no room for it
				}
			}
			switch {
			case n <= 0:
			case back:
				draw.draw(it, at(x-n, x))
				x -= n + it.after(conf)
			default:
				draw.draw(it, at(x, x+n))
				x += n + edge
			}
		}
		return x
	}
	if theTray.window != 0 { // its icons get what the others leave
		draw.crowded = true
		used, step := 2*edge, scaled(26)
		for i, names := range [][]string{conf.left, conf.right, conf.centre} {
			for _, name := range names {
				it := conf.items[name]
				if it == nil {
					continue
				}
				n := draw.long(it, thick-2*edge)
				if it.kind == "windows" {
					n = long / 4
				} else if i == 2 { // the title can be shorter
					n = min(n, 3*thick)
				}
				used += n + edge
			}
		}
		for _, it := range conf.items {
			if it.kind == "tray" {
				step = max(step, draw.trayStep(it))
				used += 2 * it.room()
			}
		}
		draw.most = max(2, (long-used)/step)
	}
	to = put(conf.right, to, true, 0) - edge
	from = put(conf.left, from, false, to)
	if len(conf.problems) > 0 {
		text := conf.problems[0]
		if conf.wrongFile() == "" {
			text = "voidtile.conf " + text
		}
		if more := len(conf.problems) - 1; more > 0 {
			text += fmt.Sprintf(" (and %d more)", more)
		}
		key := fontKey{name: conf.font, size: conf.fontSize, weight: 600}
		bold := fontFor(key)
		size := min(c.width(text, bold)+scaled(24), max(0, to-from)*3/5)
		little := size < scaled(70)
		if little { // a click on it still opens the file
			text, size = "!", thick-2*edge
		}
		r := at(to-size, to)
		c.curve(r, min(float64(scaled(conf.barRound))/2, float64(thick-2*edge)/2), 0x2a2ab8)
		draw.spots = append(draw.spots, spot{at: r})
		if little {
			c.text(r, text, bold, 0xffffff, textCentre)
		} else if draw.upright {
			key.turned = true
			x, _ := r.middle()
			high := conf.fontSize * dots() * 4 / 72 / 3
			c.turned(x+high/2, r.top+scaled(10), draw.shorten(text, bold, size-scaled(20)), fontFor(key), 0xffffff)
		} else {
			r.left, r.right = r.left+scaled(10), r.right-scaled(10)
			c.text(r, text, bold, 0xffffff, textLeft)
		}
		to -= size + edge
	}
	if len(conf.centre) > 0 {
		all := int32(0)
		for _, name := range conf.centre {
			if it := conf.items[name]; it != nil && it.kind != "windows" {
				if n := draw.long(it, thick-2*edge); n > 0 {
					all += n + edge
				}
			}
		}
		x := max(from, min((long-all)/2, to-all))
		if conf.between {
			x = max(from, (from+to-all)/2)
		}
		put(conf.centre, x, false, to)
		if contains(conf.right, "windows") {
			from = x + all
		} else {
			to = x - edge
		}
	}
	if windows != nil && to > from {
		draw.windows(windows, at(from, to))
	}
	b.spots = draw.spots
	if b.pill.moving(conf) {
		call(pSetTimer, b.window, 1, 10, 0)
	} else {
		call(pKillTimer, b.window, 1)
	}
}

// after is the gap to the next item, at the end of the bar. Plain text has
// enough room around it by itself.
func (it *item) after(c *config) int32 {
	if it.colBack >= 0 || it.kind != "text" {
		return scaled(4)
	}
	return 0
}

var clockParts = map[byte]string{
	'H': "15", 'I': "03", 'M': "04", 'S': "05", 'p': "PM", 'a': "Mon", 'A': "Monday",
	'd': "02", 'e': "2", 'm': "01", 'b': "Jan", 'B': "January", 'y': "06", 'Y': "2006",
}

// clockText fills in a pattern such as %H:%M.
func clockText(pattern string, now time.Time) string {
	var text strings.Builder
	for i := 0; i < len(pattern); i++ {
		if pattern[i] == '%' && i+1 < len(pattern) {
			i++
			if layout, known := clockParts[pattern[i]]; known {
				text.WriteString(now.Format(layout))
			} else {
				text.WriteByte(pattern[i])
			}
			continue
		}
		text.WriteByte(pattern[i])
	}
	return text.String()
}
