package main

import (
	"math"
	"path/filepath"
	"strconv"
	"strings"
	"time"
)

// The items with more in them: columns, the calendar, pictures, the cover of a
// song, double rings and the overview of the workspaces.

// zoom makes everything larger or smaller, in percent.
var zoom int32 = 100

// dots is how many pixels an inch has, with that.
func dots() int32 { return (int32(call(pGetDpiForSystem))*zoom + 50) / 100 }

// column puts items above each other. The ones that can grow share what is
// left; without any, all of it stands in the middle.
func (p *pen) column(it *item, r rect) {
	inset, gap := it.room(), scaled(it.gap)
	r = rect{r.left + inset, r.top + inset, r.right - inset, r.bottom - inset}
	type part struct {
		one  *item
		high int32
	}
	var list []part
	rest, grows := r.height(), int32(0)
	for _, name := range it.inside {
		one := p.conf.items[name]
		if one == nil || one == it || p.absent(one) {
			continue
		}
		high := p.tall(one, r.width())
		if one.grow {
			grows++
			high = 0
		} else if high == 0 {
			continue
		}
		rest -= high
		list = append(list, part{one, high})
	}
	rest -= gap * int32(max(0, len(list)-1))
	y := r.top
	if grows == 0 {
		y += max(0, rest) / 2
	}
	for _, one := range list {
		if one.one.grow {
			one.high = max(0, rest) / grows
		}
		p.draw(one.one, rect{r.left, y, r.right, min(y+one.high, r.bottom)})
		y += one.high + gap
	}
}

// room is the padding of a group or column, which only have one if the user
// says so.
func (it *item) room() int32 {
	if it.padded {
		return scaled(it.pad)
	}
	return 0
}

// absent reports whether an item has nothing to show now.
func (p *pen) absent(it *item) bool {
	return it.when != "" && p.conf.expand(it, it.when) == ""
}

// sign gives the icon of an item, which may come from a command.
func (p *pen) sign(it *item) string {
	name := it.icon
	if strings.Contains(name, "{") {
		name = p.conf.expand(it, name)
	}
	sign, _ := glyph(name)
	return sign
}

// calendar draws a month. The wheel goes to another one.
func (p *pen) calendar(it *item, r rect, text, active, track uint32) {
	inset := scaled(it.pad)
	r = rect{r.left + inset, r.top + inset, r.right - inset, r.bottom - inset}
	today := time.Now()
	month := time.Date(today.Year(), today.Month()+time.Month(it.month), 1, 12, 0, 0, 0, time.Local)
	muted := blend(p.under(it), text, 130)
	font := p.font(it, 1)
	strong := *it
	strong.weight = max(600, it.weight)
	heavy := p.font(&strong, 1)
	rows := int32(7)
	if it.month != 0 {
		rows = 8
		p.c.text(rect{r.left, r.top, r.right, r.top + r.height()/rows}, month.Format("January 2006"), heavy, active, textCentre)
		r.top += r.height() / rows
		rows = 7
	}
	at := func(column, row int32) rect {
		return rect{r.left + r.width()*column/7, r.top + r.height()*row/rows, r.left + r.width()*(column+1)/7, r.top + r.height()*(row+1)/rows}
	}
	for i, name := range []string{"Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"} {
		p.c.text(at(int32(i), 0), name, heavy, text, textCentre)
	}
	day := month.AddDate(0, 0, -(int(month.Weekday())+6)%7)
	for i := int32(0); i < 42; i++ {
		place := at(i%7, i/7+1)
		colour := text
		if day.Month() != month.Month() {
			colour = muted
		}
		if day.YearDay() == today.YearDay() && day.Year() == today.Year() {
			x, y := place.middle()
			half := min(p.lineHeight(it)*3/4, place.height()/2)
			p.c.curve(rect{x - half, y - half, x + half, y + half}, float64(half), active)
			if colour = track; it.colTrack < 0 {
				colour = p.panelBack()
			}
		}
		p.c.text(place, strconv.Itoa(day.Day()), font, colour, textCentre)
		day = day.AddDate(0, 0, 1)
	}
}

// under is the colour that an item stands on.
func (p *pen) under(it *item) uint32 {
	if it.colBack >= 0 {
		return uint32(it.colBack)
	}
	return p.panelBack()
}

// photo draws a picture from a file.
func (p *pen) photo(it *item, r rect, text uint32) {
	inset := it.room()
	r = rect{r.left + inset, r.top + inset, r.right - inset, r.bottom - inset}
	radius := 0.0
	if it.round >= 0 {
		radius = p.corner(it, r)
		if it.round >= 100 { // a circle
			x, y := r.middle()
			half := min(r.width(), r.height()) / 2
			r, radius = rect{x - half, y - half, x + half, y + half}, float64(half)
		}
	}
	if it.height > 0 && r.height() > scaled(it.height) {
		_, y := r.middle()
		r.top, r.bottom = y-scaled(it.height)/2, y+scaled(it.height)/2
	}
	f := filmOf(it.file, max(r.width(), r.height()))
	if f == nil || len(f.frames) == 0 {
		if sign := p.sign(it); sign != "" {
			font, _ := p.signs(it, 1)
			p.c.text(r, sign, font, text, textCentre)
		}
		return
	}
	now := f.now(time.Since(born))
	if len(f.frames) > 1 {
		p.keep(r, func() bool {
			next := f.now(time.Since(born))
			if next == now {
				return false
			}
			now = next
			p.c.smooth(now, r, radius, radius == 0)
			return true
		})
	}
	p.c.smooth(now, r, radius, radius == 0)
}

// across is how large something round gets: its own height, or what fits.
func (it *item) across(r rect) float64 {
	size := min(r.width(), r.height())
	if it.height > 0 {
		size = min(size, scaled(it.height))
	}
	return float64(size)
}

var born = time.Now()

// cover draws the picture of the song that plays, in a circle. Around it is
// how far the song is, or bars that move with the sound.
func (p *pen) cover(it *item, r rect, text, active, track uint32) {
	p.coverNow(it, r, text, active, track)
	if it.style != "bars" {
		return
	}
	x, y := r.middle()
	size := it.across(r)
	thick, gap := float64(scaled(max(it.thick, 1))), float64(scaled(it.gap))
	most := size * 0.25
	from := size/2 - thick - most
	bars := func() {
		for i, one := range heard() {
			turn := float64(i)/soundBars*2*math.Pi - math.Pi/2
			long := thick/2 + one*most
			cx, cy := float64(x), float64(y)
			p.c.stroke(cx+from*math.Cos(turn), cy+from*math.Sin(turn), cx+(from+long)*math.Cos(turn), cy+(from+long)*math.Sin(turn), thick, active)
		}
	}
	if from > gap {
		half := round(size/2) + 1
		p.keep(rect{x - half, y - half, x + half, y + half}, func() bool { bars(); return true })
		bars()
	}
}

// mover is a part of a panel that moves by itself: what is below it, and how
// to draw it again. That tells whether it changed.
type mover struct {
	at    rect
	under []uint32
	again func() bool
}

// keep remembers what is below something that moves, before it is drawn.
func (p *pen) keep(r rect, again func() bool) {
	if p.panel == nil || p.c.bits == nil {
		return
	}
	call(pGdiFlush)
	m := mover{at: p.c.clip(r), again: again}
	if m.at.empty() {
		return
	}
	for y := m.at.top; y < m.at.bottom; y++ {
		m.under = append(m.under, p.c.row(y)[m.at.left:m.at.right]...)
	}
	p.movers = append(p.movers, m)
}

// restless draws only what moves again, and gives the places that changed.
func (p *pen) restless() (all []rect) {
	call(pGdiFlush)
	for _, m := range p.movers {
		before := make([]uint32, len(m.under))
		wide := int(m.at.width())
		for y := range int(m.at.height()) {
			row := p.c.row(m.at.top + int32(y))[m.at.left:m.at.right]
			copy(before[y*wide:], row)
			copy(row, m.under[y*wide:])
		}
		if m.again() {
			all = append(all, m.at)
			continue
		}
		for y := range int(m.at.height()) {
			copy(p.c.row(m.at.top + int32(y))[m.at.left:m.at.right], before[y*wide:])
		}
	}
	call(pGdiFlush)
	return all
}

func (p *pen) coverNow(it *item, r rect, text, active, track uint32) {
	x, y := r.middle()
	size := it.across(r)
	cx, cy := float64(x), float64(y)
	thick := float64(scaled(max(it.thick, 1)))
	half := size/2 - thick - float64(scaled(it.gap))
	if it.style == "bars" {
		most := size * 0.25
		half = size/2 - thick - most - float64(scaled(it.gap))
	} else if it.value != "" {
		p.c.ring(cx, cy, size/2-thick/2, thick, 0.75, 0.5, track)
		p.c.ring(cx, cy, size/2-thick/2, thick, 0.75, max(0.001, 0.5*p.part(it)), active)
	}
	n := round(half)
	place := rect{x - n, y - n, x + n, y + n}
	now := nowPlaying()
	if now.cover == nil || len(now.cover.frames) == 0 {
		p.c.curve(place, half, track)
		if sign := p.sign(it); sign != "" {
			font, _ := p.signs(it, 1)
			p.c.text(place, sign, font, text, textCentre)
		}
		return
	}
	p.c.smooth(now.cover.frames[0], place, half, false)
}

// stroke draws a line with round ends.
func (c *canvas) stroke(x1, y1, x2, y2, thick float64, colour uint32) {
	if c.bits == nil {
		return
	}
	colour = swapped(colour)
	half := thick/2 + 1
	in := c.clip(rect{int32(min(x1, x2) - half), int32(min(y1, y2) - half), int32(max(x1, x2)+half) + 1, int32(max(y1, y2)+half) + 1})
	dx, dy := x2-x1, y2-y1
	long := max(dx*dx+dy*dy, 0.0001)
	for y := in.top; y < in.bottom; y++ {
		row := c.row(y)
		for x := in.left; x < in.right; x++ {
			px, py := float64(x)+0.5-x1, float64(y)+0.5-y1
			part := min(max((px*dx+py*dy)/long, 0), 1)
			ox, oy := px-part*dx, py-part*dy
			if ox*ox+oy*oy >= half*half {
				continue
			}
			if n := covered(math.Sqrt(ox*ox+oy*oy) - thick/2); n > 0 {
				row[x] = blend(row[x], colour, n)
			}
		}
	}
}

// double draws two measurements around one circle: the first along the bottom
// and the left, the second along the top.
func (p *pen) double(it *item, r rect, text, active, track uint32) {
	x, y := r.middle()
	size := it.across(r)
	thick := float64(scaled(max(it.thick, 2)))
	radius := size/2 - thick/2
	cx, cy := float64(x), float64(y)
	pick := func(own int64, other uint32) uint32 {
		if own >= 0 {
			return uint32(own)
		}
		return other
	}
	second, secondTrack := pick(it.colSecond, text), pick(it.colSecondTrack, track)
	part := func(name string) float64 {
		if name == "" {
			return 0
		}
		return min(max(factOf(name).part, 0), 1)
	}
	const from, sweep, from2, sweep2 = 0.375, 0.487, 0.892, 0.358 // of the circle, from the top
	p.c.ring(cx, cy, radius, thick, from, sweep, track)
	p.c.ring(cx, cy, radius, thick, from, max(0.001, sweep*part(it.value)), active)
	p.c.ring(cx, cy, radius, thick, from2, sweep2, secondTrack)
	p.c.ring(cx, cy, radius, thick, from2, max(0.001, sweep2*part(it.value2)), second)

	small := *it
	small.fontSize = it.labelSize
	if small.fontSize < 1 {
		small.fontSize = max(6, it.fontSize*2/5)
	}
	big, low := p.lineHeight(it), p.lineHeight(&small)
	muted := blend(p.under(it), text, 185)
	middle := y - big/8
	p.c.text(rect{r.left, middle - big*2/3, r.right, middle + big*2/3}, p.words(it), p.font(it, 1), text, textCentre)
	p.c.text(rect{r.left, middle + big/2, r.right, middle + big/2 + low*4/3}, p.conf.expand(it, it.label), p.font(&small, 1), muted, textCentre)
	at := round(cx + size/2*0.975)
	top := y + round(size/2*0.22) - low*2/3
	side := rect{at - low*4, top, at + low*4, top + low*4/3}
	p.c.text(side, p.conf.expand(it, it.text2), p.font(&small, 0.95), text, textCentre)
	p.c.text(rect{side.left, side.bottom - low/4, side.right, side.bottom + low}, p.conf.expand(it, it.label2), p.font(&small, 0.95), muted, textCentre)
}

// overview draws the workspaces as small screens, with their windows.
func (p *pen) overview(it *item, r rect, text, active, track uint32) {
	count := int32(it.shown)
	if count < 1 {
		count = 5
	}
	screen := aboutMonitor(primaryMonitor()).full
	gap := scaled(max(it.gap, 8))
	wide := (r.width() - gap*(count-1)) / count
	high := wide * screen.height() / max(1, screen.width())
	_, y := r.middle()
	for n := int32(1); n <= count; n++ {
		at := rect{r.left + (wide+gap)*(n-1), y - high/2, r.left + (wide+gap)*(n-1) + wide, y - high/2 + high}
		here := int(n) == p.m.workspace
		if here {
			edge := scaled(3)
			p.c.curve(rect{at.left - edge, at.top - edge, at.right + edge, at.bottom + edge}, float64(scaled(14)), active)
		}
		back := track
		if at.has(p.panel.mouse.x, p.panel.mouse.y) {
			back = blend(track, text, 20)
		}
		p.c.curve(at, float64(scaled(12)), back)
		empty := true
		for _, t := range p.m.tiles {
			if t.workspace != int(n) || t.waiting || t.monitor != primaryMonitor() || isTrue(pIsIconic, t.window) {
				continue
			}
			spot := t.slot
			if spot.empty() { // it floats, or was just sent there
				spot = outerRect(t.window)
			}
			spot = rect{max(spot.left, screen.left), max(spot.top, screen.top), min(spot.right, screen.right), min(spot.bottom, screen.bottom)}
			if spot.empty() {
				continue
			}
			empty = false
			small := func(v, from, all, to int32) int32 { return (v - from) * to / max(1, all) }
			one := rect{at.left + small(spot.left, screen.left, screen.width(), wide), at.top + small(spot.top, screen.top, screen.height(), high),
				at.left + small(spot.right, screen.left, screen.width(), wide), at.top + small(spot.bottom, screen.top, screen.height(), high)}
			colour := blend(back, active, 70)
			p.c.curve(rect{one.left + 1, one.top + 1, one.right - 1, one.bottom - 1}, float64(scaled(6)), colour)
			ix, iy := one.middle()
			if size := min(scaled(20), one.width()-2, one.height()-2); size > 6 && t.icon != 0 {
				p.c.icon(t.icon, ix-size/2, iy-size/2, size)
			}
		}
		if empty {
			p.c.text(at, strconv.Itoa(int(n)), p.font(it, 1), blend(back, text, 110), textCentre)
		}
		p.spot(it, at, spot{number: int(n)})
	}
}

// signOf gives the sign that the user chose for a program.
func (c *config) signOf(exe string) string {
	name := strings.ToLower(strings.TrimSuffix(filepath.Base(exe), filepath.Ext(exe)))
	sign, known := c.signs[name]
	if !known {
		sign = c.signs["default"]
	}
	out, _ := glyph(sign)
	return out
}
