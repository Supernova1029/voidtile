package main

import (
	"fmt"
	"math"
	"math/rand"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"time"
	"unsafe"
)

// A panel slides out of an edge of the screen. What is in it comes from the
// settings. It only exists while it is open.

type panelConf struct {
	name, edge, align string
	width, height     int32
	pad, gap, round   int32
	back, text        int64
	hover, volume     bool
	message           bool // it shows what say says
	hide, dim, solid  int
	tabSize, tabFont  int32
	tabIcon           int32
	colTab, colLine   int64
	list              int32 // the pages stand in a list at the left, so wide
	colList, colOpen  int64 // behind the pages in that list, and the open one
	colPage           int64 // behind what is in a page
	tabs              []tab
	part              string // it is one of ours, for this part of Windows
	changes           []func(*panelConf)
}

type tab struct {
	name, icon, open string
	more             string // small words, in a list
	apart            bool   // room above it
	rows             [][]string
	width, height    int32
}

func newPanelConf(name string) *panelConf {
	return &panelConf{name: name, edge: "top", align: "center", width: 420, pad: 16, gap: 10, round: 20, back: -1, text: -1, hide: 1500, solid: 100, colTab: -1, colLine: -1, colList: -1, colOpen: -1, colPage: -1}
}

func panelColour(set func(*panelConf, int64)) func(*panelConf, string) error {
	return colour(func(p *panelConf, n uint32) { set(p, int64(n)) })
}

// panelSettings lists what can stand in a panel.
var panelSettings = map[string]func(*panelConf, string) error{
	"edge":            oneOf(func(p *panelConf, s string) { p.edge = s }, "top", "bottom", "left", "right", "middle"),
	"align":           oneOf(func(p *panelConf, s string) { p.align = s }, "start", "center", "end"),
	"width":           whole(20, 4000, func(p *panelConf, n int) { p.width = int32(n) }),
	"height":          whole(0, 4000, func(p *panelConf, n int) { p.height = int32(n) }),
	"padding":         whole(0, 200, func(p *panelConf, n int) { p.pad = int32(n) }),
	"gap":             whole(0, 200, func(p *panelConf, n int) { p.gap = int32(n) }),
	"rounding":        whole(0, 200, func(p *panelConf, n int) { p.round = int32(n) }),
	"open_on_hover":   yesNo(func(p *panelConf, b bool) { p.hover = b }),
	"open_on_volume":  yesNo(func(p *panelConf, b bool) { p.volume = b }),
	"open_on_message": yesNo(func(p *panelConf, b bool) { p.message = b }),
	"hide_after":      whole(200, 60000, func(p *panelConf, n int) { p.hide = n }),
	"dim":             whole(0, 90, func(p *panelConf, n int) { p.dim = n }),
	"opacity":         whole(10, 100, func(p *panelConf, n int) { p.solid = n }),
	"col.background":  panelColour(func(p *panelConf, n int64) { p.back = n }),
	"col.text":        panelColour(func(p *panelConf, n int64) { p.text = n }),
	"tab": func(p *panelConf, s string) error {
		part := append(pieces(s), "", "")
		_, err := glyph(part[1])
		if _, second := glyph(part[2]); err == nil {
			err = second
		}
		p.tabs = append(p.tabs, tab{name: part[0], icon: part[1], open: part[2]})
		return err
	},
	"tab_width":          whole(20, 4000, func(p *panelConf, n int) { p.page().width = int32(n) }),
	"tab_height":         whole(0, 4000, func(p *panelConf, n int) { p.page().height = int32(n) }),
	"tab_size":           whole(20, 300, func(p *panelConf, n int) { p.tabSize = int32(n) }),
	"tab_font_size":      whole(6, 60, func(p *panelConf, n int) { p.tabFont = int32(n) }),
	"col.tab":            panelColour(func(p *panelConf, n int64) { p.colTab = n }),
	"col.tab_line":       panelColour(func(p *panelConf, n int64) { p.colLine = n }),
	"tab_list":           whole(0, 1000, func(p *panelConf, n int) { p.list = int32(n) }),
	"tab_text":           func(p *panelConf, s string) error { p.page().more = s; return checkText(s) },
	"tab_apart":          yesNo(func(p *panelConf, b bool) { p.page().apart = b }),
	"col.tab_background": panelColour(func(p *panelConf, n int64) { p.colList = n }),
	"col.tab_active":     panelColour(func(p *panelConf, n int64) { p.colOpen = n }),
	"col.page":           panelColour(func(p *panelConf, n int64) { p.colPage = n }),
	"tab_icon_size":      whole(6, 60, func(p *panelConf, n int) { p.tabIcon = int32(n) }),
	"row": func(p *panelConf, s string) error {
		last := p.page()
		last.rows = append(last.rows, pieces(s))
		return nil
	},
}

// page is the one that settings belong to: the last that was named.
func (p *panelConf) page() *tab {
	if len(p.tabs) == 0 {
		p.tabs = append(p.tabs, tab{})
	}
	return &p.tabs[len(p.tabs)-1]
}

type panel struct {
	conf    *panelConf
	config  *config
	window  uintptr
	edge    string // the one of the bar, for a panel that belongs to an item
	body    rect   // on the screen
	round   int32
	content *canvas
	out     *canvas
	pen     *pen
	mouse   point
	drag    *item

	from, to float64 // how far it is open
	began    time.Time
	depth    float64

	hovered bool // opened by the mouse, so it goes when the mouse goes
	near    rect // where the mouse may be, besides in the panel
	left    time.Time
	until   time.Time
	focus   bool
	before  uintptr // the window that was in use

	tab     int
	query   string
	chosen  int
	scroll  int
	scrolls map[string]int // of the lists
	entries []entry

	was    rect // before it got another size
	grew   time.Time
	at     point // of the window on the screen
	mark   slide // under the name of the open page
	moving bool  // something in it never stands still
}

const (
	panelMove    = 1
	panelLook    = 2
	panelRefresh = 3
	panelFilm    = 4
)

// shell holds everything that isn't the bar: panels, the frame, and the
// places at the edge that open a panel.
type shell struct {
	open  map[string]*panel
	edges map[uintptr]*panelConf
	frame []uintptr
	dim   uintptr
	below bool
	left  map[string]time.Time // panels that a click somewhere else closed
}

var theShell = &shell{left: map[string]time.Time{}, open: map[string]*panel{}, edges: map[uintptr]*panelConf{}}

// inner is the screen without the frame and the bar.
func inner(c *config) rect {
	r := aboutMonitor(primaryMonitor()).full
	frame := scaled(c.frame)
	r = rect{r.left + frame, r.top + frame, r.right - frame, r.bottom - frame}
	if c.bar == "own" {
		more := scaled(c.size) - frame
		switch c.position {
		case "left":
			r.left += more
		case "top":
			r.top += more
		case "right":
			r.right -= more
		default:
			r.bottom -= more
		}
	}
	return r
}

func (p *panel) back() uint32 {
	if p.conf.back >= 0 {
		return uint32(p.conf.back)
	}
	return p.config.back
}

func (s *shell) toggle(name string) {
	// A click on what opened it already closed it, when the button went down.
	if gone, known := s.left[name]; known {
		if delete(s.left, name); time.Since(gone) < 400*time.Millisecond && call(pGetAsyncKeyState, 1)&1 != 0 {
			return
		}
	}
	if p := s.open[name]; p != nil && p.to == 1 {
		p.close()
		return
	}
	s.show(name, false, rect{}, true)
}

// show opens a panel. near is where the mouse is: an item on the bar, or the
// edge of the screen.
func (s *shell) show(name string, hovered bool, near rect, focus bool) *panel {
	return s.showAt(name, hovered, near, focus, "")
}

// showAt is that for one that comes out of another edge than its own.
func (s *shell) showAt(name string, hovered bool, near rect, focus bool, edge string) *panel {
	conf := app.config.panels[name]
	if conf == nil {
		return nil
	}
	if p := s.open[name]; p != nil {
		p.hovered = p.hovered && hovered
		if p.to == 0 {
			p.move(1)
		}
		if focus {
			p.takeFocus()
		}
		return p
	}
	for _, other := range s.open {
		if conf.message || other.conf.message {
			continue // these don't get in the way
		}
		if other.conf.edge == conf.edge || focus && !other.conf.volume {
			other.close()
		}
	}
	p := &panel{conf: conf, config: app.config, edge: conf.edge, hovered: hovered, near: near, round: scaled(conf.round), mouse: point{-1, -1}}
	if edge != "" {
		p.edge = edge
	}
	p.pen = &pen{conf: p.config, m: app.manager, panel: p}
	s.open[name] = p
	if conf.dim > 0 && s.dim == 0 {
		s.dim = newWindow("voidtile.dim", "", s.dimProc, wsPopup, exTool|exTop|exNoActivate|exLayered, aboutMonitor(primaryMonitor()).full)
		call(pSetLayered, s.dim, 0, uintptr(conf.dim*255/100), 2)
		call(pShowWindow, s.dim, swShowNoFocus)
	}
	style := uint32(exTool | exTop | exLayered)
	if !focus {
		style |= exNoActivate
	}
	p.window = newWindow("voidtile.panel", "voidtile "+name, func(window uintptr, id uint32, w, l uintptr) uintptr {
		for _, one := range theShell.open {
			if one.window == window {
				return one.handle(id, w, l)
			}
		}
		return otherwise(window, id, w, l)
	}, wsPopup, style, rect{0, 0, 1, 1})
	if p.has("apps") || p.has("cover") {
		loadPrograms()
	}
	p.render()
	p.depth, p.was = 0, rect{}
	p.move(1)
	call(pShowWindow, p.window, swShowNoFocus)
	if focus {
		p.takeFocus()
	}
	if hovered {
		call(pSetTimer, p.window, panelLook, 100, 0)
	}
	if every := p.config.uses(p.names(), 0); every > 0 {
		call(pSetTimer, p.window, panelRefresh, 1000, 0)
	}
	return p
}

// elsewhere names the edge that it came out of, if that isn't its own.
func (p *panel) elsewhere() string {
	if p.edge != p.conf.edge {
		return p.edge
	}
	return ""
}

func (s *shell) dimProc(window uintptr, id uint32, w, l uintptr) uintptr {
	switch id {
	case wmPaint:
		c := startPaint(window)
		c.fill(c.area, 0)
		c.finish()
		return 0
	case wmLeftUp, wmRightUp:
		s.closeAll()
		return 0
	}
	return otherwise(window, id, w, l)
}

func (s *shell) closeAll() {
	for _, p := range s.open {
		p.close()
	}
}

// volumeChanged shows the panels that are for that.
func (s *shell) volumeChanged() {
	delete(factCache, "volume")
	delete(factCache, "muted")
	delete(factCache, "brightness")
	s.fresh()
	for name, conf := range app.config.panels {
		if !conf.volume || s.below {
			continue
		}
		if p := s.show(name, false, rect{}, false); p != nil {
			p.until = time.Now().Add(time.Duration(conf.hide) * time.Millisecond)
			call(pSetTimer, p.window, panelLook, 100, 0)
		}
	}
}

// fresh draws everything again that is open.
func (s *shell) fresh() {
	for _, p := range s.open {
		p.render()
		p.compose()
	}
	if app.bar != nil {
		app.bar.redraw()
	}
}

func (p *panel) takeFocus() {
	if !p.focus {
		p.focus, p.before = true, inFront()
	}
	if pretend.on {
		pretend.front = p.window
		return
	}
	activate(p.window)
}

// names lists all items that can be seen now.
func (p *panel) names() []string {
	var all []string
	if p.tab < len(p.conf.tabs) {
		for _, row := range p.conf.tabs[p.tab].rows {
			all = append(all, row...)
		}
	}
	for i := 0; i < len(all) && len(all) < 500; i++ { // and what is in those
		if it := p.config.items[all[i]]; it != nil && (it.kind == "group" || it.kind == "column") {
			all = append(all, it.inside...)
		}
	}
	return all
}

func (p *panel) has(kind string) bool {
	for _, name := range p.names() {
		if it := p.config.items[name]; it != nil && it.kind == kind {
			return true
		}
	}
	return false
}

// side tells whether the pages stand in a list at the left.
func (p *panel) side() bool { return p.conf.list > 0 && len(p.conf.tabs) > 1 }

func (p *panel) tabHeight() int32 {
	if len(p.conf.tabs) < 2 || p.side() {
		return 0
	}
	if p.conf.tabSize > 0 {
		return scaled(p.conf.tabSize)
	}
	return scaled(52)
}

// render draws what is in the panel, and finds its size.
func (p *panel) render() {
	conf := p.conf
	pad, gap := scaled(conf.pad), scaled(conf.gap)
	wide, fixed := scaled(conf.width), scaled(conf.height)
	if p.tab < len(conf.tabs) {
		if one := conf.tabs[p.tab]; one.width > 0 {
			wide = scaled(one.width)
		}
		if one := conf.tabs[p.tab]; one.height > 0 {
			fixed = scaled(one.height)
		}
	}
	p.pen.movers = nil
	if p.has("apps") {
		p.find()
	}
	if p.content == nil {
		p.content = newCanvas(1, 1)
	}
	p.pen.c, p.pen.spots = p.content, p.pen.spots[:0]
	var rows [][]string
	var sizes []int32
	high := 2*pad + p.tabHeight()
	left, right := pad, wide-pad // where the rows are
	if p.side() {
		left, right = 2*pad+scaled(conf.list)+pad, wide-2*pad
		high += 2 * pad
	}
	if p.tab < len(conf.tabs) {
		for _, row := range conf.tabs[p.tab].rows {
			most := int32(0)
			for _, name := range row {
				if it := p.config.items[name]; it != nil {
					part := right - left
					if it.width > 0 {
						part = min(part, scaled(it.width))
					} else {
						part = (part - gap*int32(len(row)-1)) / int32(len(row))
					}
					most = max(most, p.pen.tall(it, part))
				}
			}
			if most > 0 {
				if len(rows) > 0 {
					high += gap
				}
				rows, sizes, high = append(rows, row), append(sizes, most), high+most
			}
		}
	}
	if p.side() {
		high = max(high, p.listHigh()+2*pad)
	}
	if fixed > 0 {
		high = fixed
	}
	space := inner(p.config)
	wide, high = min(wide, space.width()), min(high, space.height())
	if p.content.area.right != wide || p.content.area.bottom != high {
		p.content.free()
		p.content = newCanvas(wide, high)
		p.pen.c = p.content
	}
	last := p.present()
	p.settle(wide, high)
	if p.depth > 0 && last != p.body && !last.empty() && (p.was.empty() || time.Since(p.grew) > p.config.panelTime() || last != p.present()) {
		p.was, p.grew = last, time.Now()
		call(pSetTimer, p.window, panelMove, 10, 0)
	} else if p.depth == 0 {
		p.was = p.body
	}
	c := p.content
	c.fill(c.area, p.back())
	top := pad
	if p.tabHeight() > 0 {
		p.drawTabs(rect{pad, scaled(6), wide - pad, p.tabHeight()})
		if top += p.tabHeight(); conf.tabSize == 0 {
			top -= scaled(6)
		}
	}
	right += c.area.right - wide
	if p.side() {
		if conf.colPage >= 0 {
			c.curve(rect{left - pad, pad, c.area.right - pad, high - pad}, float64(p.round-min(p.round, pad)/2), uint32(conf.colPage))
		}
		p.drawList(rect{pad, pad, pad + scaled(conf.list), high - pad})
		top += pad
	}
	if len(rows) == 1 && fixed > 0 { // it may take all of it
		sizes[0] = high - top - pad
	}
	for i, row := range rows {
		p.pen.across(row, rect{left, top, right, min(top+sizes[i], high)}, gap)
		top += sizes[i] + gap
	}
	call(pGdiFlush)
	if moves := len(p.pen.movers) > 0; moves != p.moving && p.window != 0 {
		if p.moving = moves; p.moving {
			call(pSetTimer, p.window, panelFilm, 33, 0)
		} else {
			call(pKillTimer, p.window, panelFilm)
		}
	}
}

var tabItem = newItem("tab")

func (p *panel) tabLook() *item {
	it := *tabItem
	if p.conf.tabFont > 0 {
		it.fontSize = p.conf.tabFont
	}
	it.iconSize = p.conf.tabIcon
	return &it
}

func (p *panel) drawTabs(r rect) {
	text, _, active, track := p.pen.colours(tabItem)
	count := int32(len(p.conf.tabs))
	line := blend(p.back(), track, 200)
	if p.conf.colLine >= 0 {
		line = uint32(p.conf.colLine)
	}
	p.content.fill(rect{r.left, r.bottom - 1, r.right, r.bottom}, line)
	for i, one := range p.conf.tabs {
		at := rect{r.left + r.width()*int32(i)/count, r.top, r.left + r.width()*int32(i+1)/count, r.bottom}
		colour := blend(p.back(), text, 170)
		if p.conf.colTab >= 0 {
			colour = uint32(p.conf.colTab)
		}
		if i == p.tab {
			colour = active
			x, _ := at.middle()
			half := scaled(26)
			if p.conf.tabFont > 0 {
				half = p.content.width(one.name, p.pen.font(p.tabLook(), 1))/2 + scaled(4)
			}
			line := p.mark.now([2]float64{float64(x - half), float64(half * 2)}, p.config)
			p.content.curve(rect{round(line[0]), r.bottom - scaled(3), round(line[0] + line[1]), r.bottom}, float64(scaled(2)), active)
		} else if at.has(p.mouse.x, p.mouse.y) {
			p.content.curve(at, float64(scaled(8)), blend(p.back(), text, 22))
		}
		it := *p.tabLook()
		it.text, it.icon, it.stack, it.colText, it.pad = one.name, one.icon, true, int64(colour), 2
		if i == p.tab && one.open != "" {
			it.icon = one.open
		}
		before := len(p.pen.spots)
		if p.pen.draw(&it, at); len(p.pen.spots) > before {
			p.pen.spots[len(p.pen.spots)-1].number = -1 - i
		}
	}
}

// The list of pages: how high one is, and the room above a new group.
func (p *panel) listed() (one, room, gap int32) {
	one = 54
	if p.conf.tabSize > 0 {
		one = p.conf.tabSize
	}
	return scaled(one), scaled(12), scaled(3)
}

func (p *panel) listHigh() (high int32) {
	one, room, gap := p.listed()
	for i, t := range p.conf.tabs {
		if high += one; i > 0 {
			high += gap
			if t.apart {
				high += room
			}
		}
	}
	return high
}

// drawList draws the pages below each other. Those that belong together look
// like one piece.
func (p *panel) drawList(r rect) {
	text, _, active, track := p.pen.colours(tabItem)
	pick := func(own int64, other uint32) uint32 {
		if own >= 0 {
			return uint32(own)
		}
		return other
	}
	one, room, gap := p.listed()
	back, open := pick(p.conf.colList, track), pick(p.conf.colOpen, blend(track, active, 90))
	small := pick(p.conf.colTab, blend(back, text, 170))
	top := r.top
	for i, t := range p.conf.tabs {
		if i > 0 && t.apart {
			top += room
		}
		at := rect{r.left, top, r.right, top + one}
		top += one + gap
		if at.bottom > r.bottom {
			return
		}
		it := *p.tabLook()
		it.round, it.corners = min(p.conf.round, 200), "none"
		first, last := i == 0 || t.apart, i == len(p.conf.tabs)-1 || p.conf.tabs[i+1].apart
		switch {
		case first && last, i == p.tab:
			it.corners = "all"
		case first:
			it.corners = "top"
		case last:
			it.corners = "bottom"
		}
		colour, circle, sign := back, open, text
		if i == p.tab {
			colour, circle, sign = open, active, p.back()
		}
		if at.has(p.mouse.x, p.mouse.y) {
			colour = blend(colour, text, 20)
		}
		p.pen.plate(&it, at, colour)
		size := one - 2*scaled(10)
		x, y := at.left+scaled(12), at.top+scaled(10)
		p.content.curve(rect{x, y, x + size, y + size}, float64(size)/2, circle)
		name := t.icon
		if i == p.tab && t.open != "" {
			name = t.open
		}
		if mark, err := glyph(name); err == nil && mark != "" {
			font, _ := p.pen.signs(&it, 1.2)
			p.content.text(rect{x, y, x + size, y + size}, mark, font, sign, textCentre)
		}
		words := rect{x + size + scaled(12), at.top, at.right - scaled(10), at.bottom}
		font := p.pen.font(&it, 1)
		if t.more == "" {
			p.content.text(words, p.pen.shorten(t.name, font, words.width()), font, text, textLeft)
		} else {
			low := it
			low.fontSize = max(6, p.config.fontSize)
			if it.fontSize > 0 {
				low.fontSize = it.fontSize
			}
			low.fontSize = max(6, low.fontSize*8/10)
			h1, h2, tiny := p.pen.lineHeight(&it), p.pen.lineHeight(&low), p.pen.font(&low, 1)
			_, middle := at.middle()
			y := middle - (h1+h2)/2
			more := p.config.expand(&it, t.more)
			p.content.text(rect{words.left, y, words.right, y + h1}, p.pen.shorten(t.name, font, words.width()), font, text, textLeft)
			p.content.text(rect{words.left, y + h1, words.right, y + h1 + h2}, p.pen.shorten(more, tiny, words.width()), tiny, small, textLeft)
		}
		p.pen.spots = append(p.pen.spots, spot{at: at, item: tabItem, number: -1 - i})
	}
}

// settle finds the place on the screen.
func (p *panel) settle(wide, high int32) {
	space := inner(p.config)
	x, y := space.middle()
	along := func(from, to, size, middle int32) int32 {
		at := middle - size/2
		switch p.conf.align {
		case "start":
			at = from + p.round
		case "end":
			at = to - size - p.round
		}
		return at
	}
	if p.edge == "left" || p.edge == "right" {
		if !p.near.empty() {
			_, y = p.near.middle()
			y -= high / 2
		} else {
			y = along(space.top, space.bottom, high, y)
		}
		y = min(max(y, space.top+min(p.round, (space.height()-high)/2)), space.bottom-high-min(p.round, (space.height()-high)/2))
		x = space.left
		if p.edge == "right" {
			x = space.right - wide
		}
	} else {
		if !p.near.empty() {
			x, _ = p.near.middle()
			x -= wide / 2
		} else {
			x = along(space.left, space.right, wide, x)
		}
		x = min(max(x, space.left+min(p.round, (space.width()-wide)/2)), space.right-wide-min(p.round, (space.width()-wide)/2))
		switch p.edge {
		case "top":
			y = space.top
		case "bottom":
			y = space.bottom - high
		default:
			y -= high / 2
		}
	}
	p.body = rect{x, y, x + wide, y + high}
}

// whole is the body with the parts beside it that round off the corner with
// the edge.
func (p *panel) whole() rect {
	r := rect{min(p.was.left, p.body.left), min(p.was.top, p.body.top), max(p.was.right, p.body.right), max(p.was.bottom, p.body.bottom)}
	if p.was.empty() {
		r = p.body
	}
	side, far := p.round+scaled(p.config.shadow), scaled(p.config.shadow)
	if p.config.curve != [4]float64{} { // it may go too far for a moment
		far += max(r.width(), r.height()) / 10
	}
	switch p.edge {
	case "left":
		r.right += far
	case "right":
		r.left -= far
	case "top":
		r.bottom += far
	case "bottom":
		r.top -= far
	default:
		return rect{r.left - far, r.top - far, r.right + far, r.bottom + far}
	}
	if p.edge == "left" || p.edge == "right" {
		r.top, r.bottom = r.top-side, r.bottom+side
	} else {
		r.left, r.right = r.left-side, r.right+side
	}
	return r
}

// present is the body while it goes from one size to another.
func (p *panel) present() rect {
	if p.was.empty() || p.was == p.body {
		return p.body
	}
	part := p.config.along(time.Since(p.grew))
	at := func(a, b int32) int32 { return a + round(float64(b-a)*part) }
	return rect{at(p.was.left, p.body.left), at(p.was.top, p.body.top), at(p.was.right, p.body.right), at(p.was.bottom, p.body.bottom)}
}

// patch puts places that changed on the screen. If the panel stands still,
// that is only copying.
func (p *panel) patch(places []rect) {
	if len(places) == 0 {
		return
	}
	left, top := p.body.left-p.at.x, p.body.top-p.at.y
	still := p.depth == 1 && p.present() == p.body && p.conf.solid == 100 && p.out != nil && p.out.bits != nil &&
		p.content.area.right == p.body.width() && p.content.area.bottom == p.body.height()
	for _, r := range places { // the round corners need more than that
		still = still && r.left >= p.round && r.right <= p.body.width()-p.round || still && r.top >= p.round && r.bottom <= p.body.height()-p.round
	}
	if !still {
		p.compose()
		return
	}
	for _, r := range places {
		for y := r.top; y < r.bottom; y++ {
			to := p.out.row(y + top)[left+r.left:]
			for i, one := range p.content.row(y)[r.left:r.right] {
				to[i] = one&0xffffff | 0xff000000
			}
		}
	}
	all := places[0]
	for _, r := range places[1:] {
		all = rect{min(all.left, r.left), min(all.top, r.top), max(all.right, r.right), max(all.bottom, r.bottom)}
	}
	p.put(rect{all.left + left, all.top + top, all.right + left, all.bottom + top})
}

// dusk is how dark the shadow is at some distance, part of 256.
func dusk(distance float64, size int32) float64 {
	if size <= 0 || distance >= float64(size) {
		return 0
	}
	rest := 1 - max(distance, 0)/float64(size)
	return 0.36 * rest * rest
}

// compose shows the panel as far as it is open now.
func (p *panel) compose() {
	r := p.whole()
	p.at = point{r.left, r.top}
	if p.out == nil || p.out.area.right != r.width() || p.out.area.bottom != r.height() {
		if p.out != nil {
			p.out.free()
		}
		p.out = newCanvas(r.width(), r.height())
	}
	if p.out.bits == nil || p.content.bits == nil {
		return
	}
	call(pGdiFlush)
	now := p.present()
	solid := float64(p.conf.solid) / 100
	upright := p.edge == "left" || p.edge == "right"
	long, deep := now.width(), now.height() // along the edge, and away from it
	allLong, allDeep := p.content.area.right, p.content.area.bottom
	if upright {
		long, deep = deep, long
		allLong, allDeep = allDeep, allLong
	}
	shown := round(float64(deep) * p.depth)
	free := p.edge == "middle"
	if free { // it only fades in
		shown, solid = deep, solid*min(max(p.depth, 0), 1)
	}
	shadow := scaled(p.config.shadow)
	framed := p.config.frame > 0 && shadow > 0
	curve := float64(min(p.round, long/2, max(shown, 0)/2))
	back := swapped(p.back())
	reach := float64(shadow) + 1
	wide := int(p.content.area.right)
	for y := int32(0); y < r.height(); y++ {
		row := p.out.row(y)
		sy := y + r.top
		for x := range row {
			sx := int32(x) + r.left
			at, v := sx-now.left, sy-now.top // along the edge, and away from it
			switch p.edge {
			case "bottom":
				v = now.bottom - 1 - sy
			case "left":
				at, v = sy-now.top, sx-now.left
			case "right":
				at, v = sy-now.top, now.right-1-sx
			}
			// How far this is from the shape. Below 0 is inside.
			distance := 0.0
			inside := at >= 0 && at < long
			down := float64(v) + 0.5
			if inside && down < float64(shown)-curve && (!free || down > curve) {
				distance = -1
			} else {
				qx := max(-float64(at)-0.5, float64(at)+0.5-float64(long)) + curve
				qy := down - float64(shown) + curve
				if free {
					qy = max(qy, curve-down)
				}
				switch {
				case qx <= 0:
					distance = qy - curve
				case qy <= 0:
					distance = qx - curve
				default:
					distance = math.Hypot(qx, qy) - curve
				}
				if shown <= 0 && !free {
					distance = reach
				}
				if !inside && !free {
					// Beside the body it runs into the edge with a curve.
					if away := qx - curve; away < curve && down < curve {
						distance = min(distance, curve-math.Hypot(curve-away, curve-down))
					} else if framed {
						distance = min(distance, down)
					}
				}
			}
			if distance >= reach || down < 0 {
				row[x] = 0
				continue
			}
			part := float64(covered(distance)) / 256
			colour := back
			if part > 0 && inside {
				along, away := at-(long-allLong)/2, v+allDeep-shown
				if free {
					away = v - (deep-allDeep)/2
				}
				if along >= 0 && along < allLong && away >= 0 && away < allDeep {
					cx, cy := along, away
					switch p.edge {
					case "bottom":
						cy = allDeep - 1 - away
					case "left":
						cx, cy = away, along
					case "right":
						cx, cy = allDeep-1-away, along
					}
					colour = p.content.bits[int(cy)*wide+int(cx)]
				}
			}
			alpha := part
			if part < 1 && shadow > 0 {
				dark := dusk(distance, shadow)
				if framed && !free { // the one of the frame is there already
					dark = max(0, 1-(1-dark)/(1-dusk(down, shadow)))
				}
				alpha = part + (1-part)*dark
			}
			if alpha *= solid; alpha <= 0.002 {
				row[x] = 0
				continue
			}
			row[x] = blend(0, colour, uint32(part*solid*256))&0xffffff | min(uint32(alpha*256), 255)<<24
		}
	}
	p.put(rect{})
}

// put shows what is composed. If only a part of it changed, that is enough.
func (p *panel) put(changed rect) {
	at, size, zero := p.at, point{p.out.area.right, p.out.area.bottom}, point{}
	mode := uint32(0x01ff0000)
	if !changed.empty() {
		how := struct {
			bytes    uint32
			screen   uintptr
			at, size *point
			from     uintptr
			zero     *point
			key      uint32
			mode     *uint32
			flags    uint32
			changed  *rect
		}{at: &at, size: &size, from: p.out.dc, zero: &zero, mode: &mode, flags: 2, changed: &changed}
		how.bytes = uint32(unsafe.Sizeof(how))
		call(pUpdateLayeredPart, p.window, ptr(&how))
		return
	}
	call(pUpdateLayered, p.window, 0, ptr(&at), ptr(&size), p.out.dc, ptr(&zero), 0, ptr(&mode), 2)
}

func (p *panel) move(to float64) {
	p.from, p.to, p.began = p.depth, to, time.Now()
	p.step()
	if p.window != 0 && p.depth != p.to {
		call(pSetTimer, p.window, panelMove, 10, 0)
	}
}

func (p *panel) step() {
	since := time.Since(p.began)
	done := !p.config.motion || since >= p.config.panelTime()
	p.depth = p.from + (p.to-p.from)*p.config.along(since)
	if p.to == 0 { // it leaves without a bounce
		p.depth = max(p.depth, 0)
	}
	if done {
		p.depth = p.to
		if p.to == 0 {
			call(pKillTimer, p.window, panelMove)
			p.destroy()
			return
		}
		if !p.was.empty() && p.config.motion && time.Since(p.grew) < p.config.panelTime() || p.mark.moving(p.config) {
			done = false
		} else {
			p.was = p.body
		}
	}
	if done {
		call(pKillTimer, p.window, panelMove)
	} else if p.mark.moving(p.config) {
		p.render()
	}
	p.compose()
}

func (p *panel) close() {
	if p.to == 1 {
		if p.focus {
			p.focus = false
			if inFront() == p.window && p.before != 0 && isTrue(pIsWindow, p.before) {
				activate(p.before)
			} else if pretend.on && pretend.front == p.window {
				pretend.front = 0
			}
		}
		p.move(0)
	}
}

func (p *panel) destroy() {
	delete(theShell.open, p.conf.name)
	window := p.window
	p.window = 0
	call(pDestroyWindow, window)
	if p.content != nil {
		p.content.free()
	}
	if p.out != nil {
		p.out.free()
	}
	dim := false
	for _, one := range theShell.open {
		dim = dim || one.conf.dim > 0 && one.to == 1
	}
	if !dim && theShell.dim != 0 {
		call(pDestroyWindow, theShell.dim)
		theShell.dim = 0
	}
	if len(theShell.open) == 0 {
		shelf.Lock()
		shelf.list, shelf.told, shelf.name = nil, nil, nil
		shelf.Unlock()
		dropPictures()
		for _, it := range p.config.items {
			it.month = 0
		}
		call(pPostMessage, app.window, msgTidy, 0, 0)
	}
}

func (p *panel) handle(id uint32, w, l uintptr) uintptr {
	side, down := p.body.left-p.at.x, p.body.top-p.at.y
	x, y := int32(int16(l))-side, int32(int16(l>>16))-down
	switch id {
	case wmTimer:
		switch w {
		case panelMove:
			p.step()
		case panelLook:
			p.look()
		case panelRefresh:
			p.render()
			p.compose()
		case panelFilm:
			p.patch(p.pen.restless())
		}
		return 0
	case wmMouseMove:
		if p.mouse == (point{-1, -1}) {
			track := struct {
				size, what uint32
				window     uintptr
				wait       uint32
			}{size: 24, what: 2, window: p.window}
			call(pTrackMouse, ptr(&track))
		}
		p.mouse = point{x, y}
		if p.drag != nil {
			p.slide(p.drag, x, y)
			return 0
		}
		p.fresh()
		return 0
	case wmMouseLeave:
		p.mouse = point{-1, -1} // nothing is lit up any more
		p.fresh()
		return 0
	case wmLeftDown:
		for _, s := range p.pen.spots {
			if s.item != nil && s.item.drags() && s.at.has(x, y) {
				p.drag = s.item
				call(pSetCapture, p.window)
				p.slide(p.drag, x, y)
			}
		}
		return 0
	case wmLeftUp, wmRightUp:
		if one := p.drag; one != nil {
			p.drag = nil
			call(pReleaseCapture)
			p.slid(one)
			return 0
		}
		p.click(x, y, id == wmRightUp)
		return 0
	case wmWheel:
		at := point{int32(int16(l)) - p.body.left, int32(int16(l>>16)) - p.body.top}
		notches(w, func(up bool) { p.wheel(at, up) })
		return 0
	case wmCapture:
		if p.drag != nil {
			delete(trial, p.drag.setting)
		}
		p.drag = nil
		return 0
	case wmKeyDown:
		p.key(uint32(w))
		return 0
	case wmChar:
		p.typed(rune(w))
		return 0
	case wmActivate:
		if w&0xffff == 0 && p.focus && !pretend.on {
			p.focus = false
			p.close()
			theShell.left[p.conf.name] = time.Now()
		}
		return 0
	}
	return otherwise(p.window, id, w, l)
}

func (p *panel) wheel(at point, up bool) {
	step := 1
	if up {
		step = -1
	}
	if p.window == 0 {
		return
	}
	if p.has("apps") || p.has("wallpapers") {
		p.choose(step)
		return
	}
	for _, s := range p.pen.spots {
		if s.item == nil || !s.at.has(at.x, at.y) {
			continue
		}
		if s.item.kind == "calendar" {
			s.item.month += step
			p.fresh()
			return
		} else if listKinds[s.item.kind] && p.scrolls != nil {
			p.scrolls[s.item.name] += step
			p.fresh()
			return
		} else if name := s.item.value; s.item.kind == "slider" && s.item.up.action == "" && (name == "volume" || name == "brightness") {
			app.do(bind{action: name, more: fmt.Sprintf("%+d", -5*step)})
			return
		}
	}
	scrolled(p.pen.spots, at.x, at.y, up)
}

func (p *panel) fresh() {
	p.render()
	p.compose()
}

// look closes the panel once the mouse is away for a moment.
func (p *panel) look() {
	if !p.until.IsZero() {
		if time.Now().After(p.until) {
			p.close()
		} else if p.conf.message && unsay() {
			p.fresh()
		}
		return
	}
	if !p.hovered || p.drag != nil {
		return
	}
	at := cursor()
	space := aboutMonitor(primaryMonitor()).full
	zone := p.body
	switch p.edge { // up to the edge of the screen
	case "top":
		zone.top = space.top
	case "bottom":
		zone.bottom = space.bottom
	case "left":
		zone.left = space.left
	case "right":
		zone.right = space.right
	}
	if zone.has(at.x, at.y) || p.near.has(at.x, at.y) {
		p.left = time.Time{}
		return
	}
	if p.left.IsZero() {
		p.left = time.Now()
	} else if time.Since(p.left) > 200*time.Millisecond {
		p.close()
	}
}

// drags tells what can be moved with the mouse.
func (it *item) drags() bool {
	if it.kind == "option" {
		o, known := findOption(it.setting)
		return known && o.slides()
	}
	return it.kind == "slider"
}

func (p *panel) slide(it *item, x, y int32) {
	r := it.place
	part := float64(x-r.left) / float64(max(1, r.width()))
	if r.height() > r.width() {
		part = float64(r.bottom-y) / float64(max(1, r.height()))
	}
	if part = min(max(part, 0), 1); it.kind == "option" {
		p.slideOption(it, part)
	} else {
		setFact(it.value, part)
	}
	p.fresh()
}

// setFact changes what can be changed.
func setFact(name string, part float64) {
	if name == "volume" {
		writeSound(sound{level: part})
		delete(factCache, "volume")
		if app.bar != nil {
			app.bar.redraw()
		}
	} else if name == "brightness" {
		setBrightness(part)
		delete(factCache, name)
	} else if name == "song_time" {
		if pretend.on {
			did(fmt.Sprintf("seek %.2f", part))
			return
		}
		media.Lock()
		media.seek = max(part*100, 0.001)
		media.now.at, media.now.from = time.Duration(part*float64(media.now.length)), time.Now()
		media.Unlock()
		delete(factCache, name)
	}
}

func (p *panel) click(x, y int32, right bool) {
	for i := len(p.pen.spots) - 1; i >= 0; i-- {
		s := p.pen.spots[i]
		if !s.at.has(x, y) {
			continue
		}
		if s.number < 0 {
			p.turnTo(-1 - s.number)
			return
		}
		if s.item != nil && (s.item.kind == "apps" || s.item.kind == "wallpapers") {
			if p.chosen = s.number; right && s.item.kind == "apps" {
				if one := p.entries[min(p.chosen, len(p.entries)-1)]; one.id != "" {
					p.config.turnFavorite(one.name)
				}
				p.fresh()
				return
			}
			p.start()
			return
		}
		if clicked(s, right, false) {
			if b := s.item.click; !right && (b.action == "power" || b.action == "exec" || b.action == "settings") {
				p.close()
			}
			if s.act != nil && p.window != 0 {
				p.fresh()
			}
			return
		}
	}
}

func (p *panel) turnTo(which int) {
	if which >= 0 && which < len(p.conf.tabs) && which != p.tab {
		p.tab, p.chosen, p.query = which, 0, ""
		call(pSetTimer, p.window, panelMove, 10, 0)
		call(pKillTimer, p.window, panelRefresh)
		if every := p.config.uses(p.names(), 0); every > 0 {
			call(pSetTimer, p.window, panelRefresh, 1000, 0)
		}
		if p.has("apps") || p.has("cover") {
			loadPrograms()
		}
		p.fresh()
	}
}

func (p *panel) key(key uint32) {
	switch key {
	case 0x1B:
		p.close()
	case 0x0D:
		p.start()
	case 0x26, 0x28:
		step := 1
		if key == 0x26 {
			step = -1
		}
		if count := len(p.conf.tabs); p.side() && !p.has("apps") {
			p.turnTo((p.tab + step + count) % count)
		} else {
			p.choose(step)
		}
	case 0x25, 0x27, 0x09:
		step := 1
		if key == 0x25 {
			step = -1
		}
		if p.has("wallpapers") && key != 0x09 {
			p.choose(step)
		} else if count := len(p.conf.tabs); count > 1 {
			p.turnTo((p.tab + step + count) % count)
		} else {
			p.choose(step)
		}
	}
}

func (p *panel) typed(letter rune) {
	if !p.has("apps") {
		return
	}
	list := []rune(p.query)
	switch {
	case letter == 8 && len(list) > 0:
		list = list[:len(list)-1]
	case letter == 0x7F: // ctrl and backspace
		list = nil
	case letter >= 32 && len(list) < 60:
		list = append(list, letter)
	default:
		return
	}
	p.query, p.chosen, p.scroll = string(list), 0, 0
	p.fresh()
}

func (p *panel) choose(step int) {
	count := len(p.entries)
	if p.has("wallpapers") {
		count = len(wallpapers(p.config))
	}
	if count > 0 {
		p.chosen = min(max(p.chosen+step, 0), count-1)
		p.fresh()
	}
}

// start opens what is chosen.
func (p *panel) start() {
	if p.has("wallpapers") {
		if list := wallpapers(p.config); p.chosen < len(list) {
			setWallpaper(list[p.chosen])
			p.fresh()
		}
		return
	}
	if p.chosen >= len(p.entries) {
		return
	}
	one := p.entries[p.chosen]
	p.close()
	if one.id == "" {
		app.do(one.act)
		return
	}
	if pretend.on {
		did("start " + one.name)
		return
	}
	call(pShellExecute, 0, 0, wide(installed{id: one.id}.path()), 0, 0, 1)
}

// entry is a line in the list of programs: one of them, or a command.
type entry struct {
	name, more, icon, id string
	favorite             bool
	act                  bind
}

var programs struct {
	sync.Mutex
	list []installed
	busy bool
	at   time.Time
}

// loadPrograms reads which programs there are, beside the rest.
func loadPrograms() {
	programs.Lock()
	defer programs.Unlock()
	if programs.busy || time.Since(programs.at) < time.Minute {
		return
	}
	programs.busy = true
	withObjects(func() {
		list := installedPrograms()
		sort.Slice(list, func(a, b int) bool { return strings.ToLower(list[a].name) < strings.ToLower(list[b].name) })
		programs.Lock()
		programs.list, programs.busy, programs.at = list, false, time.Now()
		programs.Unlock()
		call(pPostMessage, app.window, msgFresh, 0, 0)
	})
}

// match tells how well a name fits to what was typed. 0 is not at all.
func match(name, query string) int {
	name, query = strings.ToLower(name), strings.ToLower(strings.TrimSpace(query))
	switch {
	case query == "":
		return 1
	case name == query:
		return 6
	case strings.HasPrefix(name, query):
		return 5
	case strings.Contains(name, " "+query):
		return 4
	case strings.Contains(name, query):
		return 3
	}
	// The letters in the right order, such as vsc for Visual Studio Code.
	rest := []rune(query)
	for i, word := range strings.Fields(name) {
		if len(rest) > 0 && strings.HasPrefix(word, string(rest[0])) {
			rest = rest[1:]
		} else if i == 0 {
			break
		}
	}
	if len(rest) == 0 {
		return 2
	}
	return 0
}

func (p *panel) find() {
	p.entries = p.entries[:0]
	var score []int
	add := func(e entry, n int) {
		if n > 0 {
			p.entries, score = append(p.entries, e), append(score, n)
		}
	}
	query := p.query
	if strings.HasPrefix(query, ">") {
		for _, one := range p.config.commands {
			add(entry{name: one.name, more: one.more, icon: one.icon, act: one.act}, match(one.name, query[1:]))
		}
	} else {
		programs.Lock()
		for _, one := range programs.list {
			if holds(p.config.hiddenApps, one.name) {
				continue
			}
			e, score := entry{name: one.name, id: one.id}, match(one.name, query)*2
			if e.favorite = p.config.favorite(one.name); e.favorite && score > 0 {
				score++ // before others that fit as well
			}
			add(e, score)
		}
		programs.Unlock()
	}
	sort.Stable(byScore{p.entries, score})
	p.chosen = min(p.chosen, max(0, len(p.entries)-1))
}

type byScore struct {
	list  []entry
	score []int
}

func (b byScore) Len() int           { return len(b.list) }
func (b byScore) Less(i, j int) bool { return b.score[i] > b.score[j] }
func (b byScore) Swap(i, j int) {
	b.list[i], b.list[j] = b.list[j], b.list[i]
	b.score[i], b.score[j] = b.score[j], b.score[i]
}

func (p *panel) drawApps(pen *pen, it *item, r rect, text, active, track uint32) {
	row, tall := pen.listLine(it), pen.searchHeight(it)
	count := int((r.height() - tall - scaled(10)) / row)
	gap, radius := scaled(4), float64(scaled(12))
	if it.gap > 0 {
		gap = scaled(it.gap)
	}
	if it.round >= 0 {
		radius = float64(min(scaled(it.round), (row-gap)/2))
	}
	side, picture := scaled(10), scaled(26)
	if it.iconSize > 0 {
		side, picture = scaled(14), it.iconSize*dots()/72
	}
	p.scroll = max(min(p.scroll, p.chosen), p.chosen-count+1, 0)
	muted := blend(p.back(), text, 160)
	font, small := pen.font(it, 1), pen.font(it, 0.85)
	if it.labelSize > 0 {
		less := *it
		less.fontSize = it.labelSize
		small = pen.font(&less, 1)
	}
	search := rect{r.left, r.bottom - tall, r.right, r.bottom}
	list := rect{r.left, r.top, r.right, search.top - scaled(10)}
	if p.edge == "top" { // the search is always at the side of the edge
		search = rect{r.left, r.top, r.right, r.top + tall}
		list = rect{r.left, search.bottom + scaled(10), r.right, r.bottom}
	}
	for i := 0; i < count && p.scroll+i < len(p.entries); i++ {
		at := rect{list.left, list.top + row*int32(i), list.right, list.top + row*int32(i+1) - gap}
		one := p.entries[p.scroll+i]
		if p.scroll+i == p.chosen {
			p.content.curve(at, radius, track)
		} else if at.has(p.mouse.x, p.mouse.y) {
			p.content.curve(at, radius, blend(p.back(), track, 120))
		}
		pen.spot(it, at, spot{number: p.scroll + i})
		_, y := at.middle()
		size := picture
		icon := rect{at.left + side, y - size/2, at.left + side + size, y - size/2 + size}
		if one.id != "" {
			p.content.picture(shelved(installed{id: one.id}.path(), size), icon, 0)
			if it.labelSize > 0 {
				one.more = told(installed{id: one.id}.path(), one.name)
			}
		} else if sign, _ := glyph(one.icon); sign != "" {
			signs, _ := pen.signs(it, 1.6)
			p.content.text(icon, sign, signs, text, textCentre)
		}
		words := rect{icon.right + scaled(12), at.top, at.right - scaled(10), at.bottom}
		if one.favorite {
			signs, size := pen.signs(it, 0.9)
			words.right -= size + scaled(10)
			p.content.text(rect{words.right, at.top, at.right - scaled(6), at.bottom}, string(glyphs["star"]), signs, active, textCentre)
		}
		if one.more == "" {
			p.content.text(words, one.name, font, text, textLeft)
		} else {
			half := (row - gap) * 2 / 5
			p.content.text(rect{words.left, y - half, words.right, y + scaled(1)}, one.name, font, text, textLeft)
			p.content.text(rect{words.left, y - scaled(1), words.right, y + half}, one.more, small, muted, textLeft)
		}
	}
	if len(p.entries) == 0 {
		words := "Nothing found"
		programs.Lock()
		if programs.busy && len(programs.list) == 0 {
			words = "Looking..."
		}
		programs.Unlock()
		p.content.text(list, words, font, muted, textCentre)
	}
	p.content.curve(search, float64(search.height())/2, track)
	signs, size := pen.signs(it, 1.2)
	if it.line > 0 { // the pictures have a size of their own
		plain := *it
		plain.iconSize = 0
		signs, size = pen.signs(&plain, 1.1)
	}
	x := search.left + scaled(14)
	p.content.text(rect{x, search.top, x + size + scaled(4), search.bottom}, string(glyphs["search"]), signs, muted, textCentre)
	x += size + scaled(12)
	if p.query == "" {
		p.content.text(rect{x, search.top, search.right, search.bottom}, "Type to search, or > for commands", font, muted, textLeft)
	} else {
		p.content.text(rect{x, search.top, search.right - scaled(10), search.bottom}, p.query, font, text, textLeft)
		x += p.content.width(p.query, font)
	}
	if p.focus {
		_, y := search.middle()
		p.content.fill(rect{x, y - scaled(8), x + scaled(1), y + scaled(8)}, active)
	}
}

// listLine is the height of a line in the list of programs.
func (p *pen) listLine(it *item) int32 {
	if it.line > 0 {
		return scaled(it.line)
	}
	return scaled(46)
}

func (p *pen) searchHeight(it *item) int32 {
	if it.line > 0 {
		return scaled(it.line) * 11 / 16
	}
	return scaled(38)
}

// lines tells how many programs there is room for.
func (p *pen) listLines(it *item, count int32) int32 {
	if it.style == "fit" && p.panel != nil { // not more than were found
		return min(count, int32(max(1, len(p.panel.entries))))
	}
	return count
}

// wallpapers lists the pictures in the folder of the user.
func wallpapers(c *config) []string {
	folder := filled(c.pictures)
	files, _ := os.ReadDir(folder)
	var list []string
	for _, file := range files {
		switch strings.ToLower(filepath.Ext(file.Name())) {
		case ".jpg", ".jpeg", ".png", ".bmp", ".webp":
			list = append(list, filepath.Join(folder, file.Name()))
		}
	}
	return list
}

func (p *panel) drawWallpapers(pen *pen, it *item, r rect, text, active, track uint32) {
	list := wallpapers(p.config)
	if len(list) == 0 {
		p.content.text(r, "No pictures in "+filled(p.config.pictures), pen.font(it, 1), text, textCentre)
		return
	}
	count := it.shown
	if count < 1 {
		count = 5
	}
	p.chosen = min(p.chosen, len(list)-1)
	first := min(max(0, p.chosen-count/2), max(0, len(list)-count))
	wide := r.width() / int32(count)
	for i := 0; i < count && first+i < len(list); i++ {
		at := rect{r.left + wide*int32(i) + scaled(4), r.top + scaled(4), r.left + wide*int32(i+1) - scaled(4), r.bottom - scaled(26)}
		if first+i == p.chosen {
			at = rect{at.left - scaled(4), at.top - scaled(4), at.right + scaled(4), at.bottom + scaled(4)}
			p.content.curve(at, float64(scaled(12)), active)
			at = rect{at.left + scaled(2), at.top + scaled(2), at.right - scaled(2), at.bottom - scaled(2)}
		} else {
			p.content.curve(at, float64(scaled(10)), track)
		}
		p.content.picture(shelved(list[first+i], 256), at, float64(scaled(10)))
		pen.spot(it, at, spot{number: first + i})
		name := strings.TrimSuffix(filepath.Base(list[first+i]), filepath.Ext(list[first+i]))
		p.content.text(rect{at.left, r.bottom - scaled(20), at.right, r.bottom}, name, pen.font(it, 0.85), text, textCentre)
	}
}

// shelf keeps the pictures of open panels.
var shelf struct {
	sync.Mutex
	list map[string]*image
	todo []string
	size map[string]int32
	told map[string]string // a line about each program
	name map[string]string
	busy bool
}

// told gives a line about a program, or nothing yet.
func told(path, name string) string {
	shelf.Lock()
	defer shelf.Unlock()
	if shelf.name == nil {
		shelf.name = map[string]string{}
	}
	shelf.name[path] = name
	return shelf.told[path]
}

// shelved gives a picture, or nothing yet while it is still being read.
func shelved(name string, size int32) *image {
	shelf.Lock()
	defer shelf.Unlock()
	if one, known := shelf.list[name]; known {
		return one
	}
	if shelf.list == nil {
		shelf.list, shelf.size = map[string]*image{}, map[string]int32{}
	}
	if len(shelf.list) > 120 {
		clear(shelf.list)
	}
	shelf.list[name], shelf.size[name] = nil, size
	shelf.todo = append(shelf.todo, name)
	if !shelf.busy {
		shelf.busy = true
		withObjects(func() {
			for {
				shelf.Lock()
				if len(shelf.todo) == 0 {
					shelf.busy = false
					shelf.Unlock()
					return
				}
				name := shelf.todo[len(shelf.todo)-1] // the newest first
				shelf.todo = shelf.todo[:len(shelf.todo)-1]
				size, last := shelf.size[name], len(shelf.todo)%4 == 0
				wanted := shelf.list != nil
				shelf.Unlock()
				if !wanted {
					continue
				}
				one := shellImage(name, size)
				shelf.Lock()
				title := shelf.name[name]
				shelf.Unlock()
				about := ""
				if title != "" {
					about = aboutProgram(name, title)
				}
				shelf.Lock()
				if shelf.list != nil {
					shelf.list[name] = one
				}
				if about != "" {
					if shelf.told == nil {
						shelf.told = map[string]string{}
					}
					shelf.told[name] = about
				}
				shelf.Unlock()
				if last {
					call(pPostMessage, app.window, msgFresh, 0, 0)
				}
			}
		})
	}
	return nil
}

// nextWallpaper takes the one after the present one, or any.
func nextWallpaper(c *config, how string) {
	list := wallpapers(c)
	if how != "next" && how != "random" {
		setWallpaper(filled(how))
		return
	}
	if len(list) == 0 {
		return
	}
	now, at := wallpaper(), -1
	for i, one := range list {
		if strings.EqualFold(one, now) {
			at = i
		}
	}
	if how == "random" && len(list) > 1 {
		at = (at + 1 + rand.Intn(len(list)-1)) % len(list)
	} else {
		at = (at + 1) % len(list)
	}
	setWallpaper(list[at])
}

// build makes the frame and the places at the edge that open a panel.
func (s *shell) build(c *config) {
	for _, one := range s.frame {
		if !pretend.on {
			appBarMessage(1, &appBar{window: one})
		}
		call(pDestroyWindow, one)
	}
	for one := range s.edges {
		call(pDestroyWindow, one)
	}
	s.frame, s.edges = nil, map[uintptr]*panelConf{}
	full := aboutMonitor(primaryMonitor()).full
	if size := scaled(c.frame); size > 0 {
		for edge, name := range []string{"left", "top", "right", "bottom"} {
			if c.bar == "own" && c.position == name {
				continue
			}
			r := edgeOf(full, name, size)
			one := newWindow("voidtile.frame", "", s.frameProc, wsPopup, exTool|exTop|exNoActivate, r)
			if !pretend.on {
				data := appBar{window: one, edge: uint32(edge), area: r}
				appBarMessage(0, &appBar{window: one, callback: barCallback})
				appBarMessage(2, &data)
				appBarMessage(3, &data)
				call(pSetWindowPos, one, num(-1), num(r.left), num(r.top), num(r.width()), num(r.height()), posNoActivate)
			}
			call(pShowWindow, one, swShowNoFocus)
			s.frame = append(s.frame, one)
		}
		corners(c, func(picture *canvas, place point) {
			one := newWindow("voidtile.corner", "", otherwise, wsPopup, exTool|exTop|exNoActivate|exLayered|exThrough, rect{place.x, place.y, place.x + picture.area.right, place.y + picture.area.bottom})
			area, zero, mode := point{picture.area.right, picture.area.bottom}, point{}, uint32(0x01ff0000)
			call(pUpdateLayered, one, 0, ptr(&place), ptr(&area), picture.dc, ptr(&zero), 0, ptr(&mode), 2)
			picture.free()
			call(pShowWindow, one, swShowNoFocus)
			s.frame = append(s.frame, one)
		})
	}
	thick := max(scaled(c.frame), 2)
	if c.bar == "own" && c.frame == 0 {
		thick = 2
	}
	for _, conf := range c.panels {
		if !conf.hover || conf.edge == "middle" {
			continue
		}
		p := &panel{conf: conf, config: c, edge: conf.edge, round: scaled(conf.round)}
		p.settle(scaled(conf.width), max(scaled(conf.height), scaled(200)))
		r := edgeOf(full, conf.edge, thick)
		if conf.edge == "left" || conf.edge == "right" {
			r.top, r.bottom = p.body.top, p.body.bottom
		} else {
			r.left, r.right = p.body.left, p.body.right
		}
		one := newWindow("voidtile.edge", "voidtile edge "+conf.name, s.edgeProc, wsPopup, exTool|exTop|exNoActivate|exLayered, r)
		call(pSetLayered, one, 0, 1, 2) // it can't be seen, but it feels the mouse
		call(pShowWindow, one, swShowNoFocus)
		s.edges[one] = conf
	}
	s.below = false
}

func edgeOf(r rect, name string, size int32) rect {
	switch name {
	case "left":
		r.right = r.left + size
	case "top":
		r.bottom = r.top + size
	case "right":
		r.left = r.right - size
	default:
		r.top = r.bottom - size
	}
	return r
}

func (s *shell) edgeProc(window uintptr, id uint32, w, l uintptr) uintptr {
	if conf := s.edges[window]; conf != nil && id == wmMouseMove && !s.below {
		if s.open[conf.name] == nil {
			s.show(conf.name, true, outerRect(window), false)
		}
		return 0
	}
	return otherwise(window, id, w, l)
}

func (s *shell) frameProc(window uintptr, id uint32, w, l uintptr) uintptr {
	if id == wmPaint {
		c := startPaint(window)
		c.fill(c.area, app.config.frameColour())
		c.finish()
		return 0
	}
	return otherwise(window, id, w, l)
}

func (c *config) frameColour() uint32 {
	if c.colFrame >= 0 {
		return uint32(c.colFrame)
	}
	return c.back
}

// corners round off the inside of the frame.
func corners(c *config, put func(*canvas, point)) {
	shadow := scaled(c.shadow)
	size := max(scaled(c.frameRound), shadow)
	if size < 2 {
		return
	}
	r := inner(c)
	if shadow > 0 { // between the corners
		for _, edge := range []string{"left", "top", "right", "bottom"} {
			at := edgeOf(r, edge, shadow)
			upright := edge == "left" || edge == "right"
			if upright {
				at.top, at.bottom = at.top+size, at.bottom-size
			} else {
				at.left, at.right = at.left+size, at.right-size
			}
			if at.empty() {
				continue
			}
			strip := newCanvas(at.width(), at.height())
			for y := int32(0); y < at.height() && strip.bits != nil; y++ {
				row := strip.row(y)
				for x := range row {
					away := int32(x)
					switch edge {
					case "right":
						away = at.width() - 1 - away
					case "top":
						away = y
					case "bottom":
						away = at.height() - 1 - y
					}
					row[x] = uint32(dusk(float64(away)+0.5, shadow)*255) << 24
				}
			}
			put(strip, point{at.left, at.top})
		}
	}
	for _, at := range []point{{0, 0}, {1, 0}, {0, 1}, {1, 1}} {
		put(corner(size, scaled(c.frameRound), shadow, at, c.frameColour()), point{r.left + at.x*(r.width()-size), r.top + at.y*(r.height()-size)})
	}
}

// corner draws what lies around a quarter of a circle.
func corner(size, curve, shadow int32, at point, colour uint32) *canvas {
	c := newCanvas(size, size)
	colour = swapped(colour)
	radius := float64(curve)
	for y := int32(0); y < size && c.bits != nil; y++ {
		row := c.row(y)
		for x := range row {
			// How far it is from the frame. Below 0 is on it.
			dx, dy := float64(x)+0.5, float64(y)+0.5
			if at.x == 1 {
				dx = float64(size) - dx
			}
			if at.y == 1 {
				dy = float64(size) - dy
			}
			distance := min(dx, dy)
			if dx < radius && dy < radius {
				distance = radius - math.Hypot(radius-dx, radius-dy)
			}
			part := float64(covered(distance)) / 256
			alpha := part + (1-part)*dusk(distance, shadow)
			if alpha > 0 {
				row[x] = blend(0, colour, uint32(part*256))&0xffffff | min(uint32(alpha*256), 255)<<24
			}
		}
	}
	return c
}

// makeWay goes behind a game or video, or comes back.
func (s *shell) makeWay(below bool) {
	if s.below == below {
		return
	}
	s.below = below
	order := layer(below)
	if below {
		s.closeAll()
	}
	for _, one := range s.frame {
		call(pSetWindowPos, one, order, 0, 0, 0, 0, posNoSize|posNoMove|posNoActivate)
	}
	for one := range s.edges {
		call(pSetWindowPos, one, order, 0, 0, 0, 0, posNoSize|posNoMove|posNoActivate)
	}
}

func (s *shell) end() {
	for _, one := range s.frame {
		if !pretend.on {
			appBarMessage(1, &appBar{window: one})
		}
		call(pDestroyWindow, one)
	}
	s.frame = nil
}

// did notes what a test would have done for real.
func did(what string) {
	file, err := os.OpenFile(os.Getenv("VOIDTILE_STATE")+".did", os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o644)
	if err == nil {
		file.WriteString(what + "\n")
		file.Close()
	}
}
