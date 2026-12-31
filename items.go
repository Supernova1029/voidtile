package main

import (
	_ "embed"
	"fmt"
	"math"
	"sort"
	"strconv"
	"strings"
	"syscall"
	"time"
)

// Everything on the bar and in the panels is an item. The ones that are there
// from the start are written down in items.conf, in the same way as those in
// the settings of the user.

//go:embed items.conf
var ownItems string

type item struct {
	name, kind          string
	text, side, label   string
	icon, value, style  string
	run                 string
	every               int
	width, height       int32
	fontSize, round     int32 // -1: as elsewhere
	pad                 int32
	bold, rotate, stack bool
	shown               int
	inside              []string
	colText, colBack    int64 // -1: none of its own
	colActive, colTrack int64
	click, rightClick   bind
	up, down            bind
	hover               string
	place               rect // of the slider, when it was last drawn

	when, file, font        string
	text2, label2, value2   string
	gap, thick, weight      int32
	labelSize, iconSize     int32
	line                    int32 // the height of a line in a list
	align                   string
	grow, padded            bool
	colIcon, colKnob        int64
	colSecond               int64
	colSecondTrack, colHere int64
	full, empty, here       string   // signs for workspaces
	active                  string   // the item is lit up if this isn't empty
	hide                    []string // programs whose icons are left out
	all                     bool     // the windows that can be seen too
	month                   int      // of the calendar, from this one
	setting                 string   // of an option
	first                   []string // of the tray
	perSpace                int      // the most signs in one workspace
	choices, values         []string // that it has, instead of the usual ones
	corners                 string   // which are round
}

func newItem(name string) *item {
	return &item{name: name, kind: "text", every: 10, fontSize: -1, round: -1, pad: 9, shown: -1, colText: -1, colBack: -1, colActive: -1, colTrack: -1, colIcon: -1, colKnob: -1, colSecond: -1, colSecondTrack: -1, colHere: -1, align: "center"}
}

var itemKinds = []string{"text", "ring", "slider", "line", "group", "start", "workspaces", "windows", "apps", "wallpapers", "space", "column", "calendar", "picture", "cover", "overview", "tray", "networks", "devices", "notifications", "messages", "option"}

func colourOf(set func(*item, int64)) func(*item, string) error {
	return colour(func(i *item, n uint32) { set(i, int64(n)) })
}

func sign(set func(*item, string)) func(*item, string) error {
	return func(i *item, value string) error { set(i, value); _, err := glyph(value); return err }
}

func template(set func(*item, string)) func(*item, string) error {
	return func(i *item, value string) error { set(i, value); return checkText(value) }
}

func doing(set func(*item, bind)) func(*item, string) error {
	return func(i *item, value string) error {
		b, err := parseAction(value)
		if err == nil {
			set(i, b)
		}
		return err
	}
}

// itemSettings lists what can stand in an item.
var itemSettings = map[string]func(*item, string) error{
	"type":      oneOf(func(i *item, s string) { i.kind = s }, itemKinds...),
	"text":      template(func(i *item, s string) { i.text, i.side = s, "" }),
	"text_side": template(func(i *item, s string) { i.side = s }),
	"label":     template(func(i *item, s string) { i.label = s }),
	"icon": func(i *item, s string) error {
		i.icon = s
		if strings.Contains(s, "{") {
			return checkText(s)
		}
		_, err := glyph(s)
		return err
	},
	"icon_full":  sign(func(i *item, s string) { i.full = s }),
	"icon_empty": sign(func(i *item, s string) { i.empty = s }),
	"icon_here":  sign(func(i *item, s string) { i.here = s }),
	"icon_size":  whole(6, 400, func(i *item, n int) { i.iconSize = int32(n) }),
	"active":     template(func(i *item, s string) { i.active = s }),
	"hide":       func(i *item, s string) error { i.hide = pieces(s); return nil },
	"first":      func(i *item, s string) error { i.first = pieces(s); return nil },
	"signs":      whole(1, 9, func(i *item, n int) { i.perSpace = n }),
	"show":       oneOf(func(i *item, s string) { i.all = s == "all" }, "all", "hidden"),
	"setting": func(i *item, s string) error {
		if i.setting = s; s != "" {
			if _, known := findOption(s); !known {
				return fmt.Errorf("doesn't know the setting %q", s)
			}
		}
		return nil
	},
	"choices": func(i *item, s string) error {
		i.choices, i.values = nil, nil
		for _, one := range pieces(s) {
			name, value, two := strings.Cut(one, ":")
			if !two {
				return fmt.Errorf("must look like: Name: value, Other name: value")
			}
			i.choices, i.values = append(i.choices, strings.TrimSpace(name)), append(i.values, strings.TrimSpace(value))
		}
		return nil
	},
	"corners":             oneOf(func(i *item, s string) { i.corners = s }, "all", "top", "bottom", "none"),
	"when":                template(func(i *item, s string) { i.when = s }),
	"file":                words(func(i *item, s string) { i.file = s }),
	"font":                words(func(i *item, s string) { i.font = s }),
	"weight":              whole(100, 900, func(i *item, n int) { i.weight = int32(n) }),
	"text2":               template(func(i *item, s string) { i.text2 = s }),
	"label2":              template(func(i *item, s string) { i.label2 = s }),
	"value2":              func(i *item, s string) error { i.value2 = s; return checkText("{" + s + "}") },
	"label_size":          whole(6, 200, func(i *item, n int) { i.labelSize = int32(n) }),
	"line_height":         whole(16, 300, func(i *item, n int) { i.line = int32(n) }),
	"gap":                 whole(0, 200, func(i *item, n int) { i.gap = int32(n) }),
	"thickness":           whole(1, 200, func(i *item, n int) { i.thick = int32(n) }),
	"align":               oneOf(func(i *item, s string) { i.align = s }, "left", "center", "right"),
	"grow":                yesNo(func(i *item, b bool) { i.grow = b }),
	"col.icon":            colourOf(func(i *item, n int64) { i.colIcon = n }),
	"col.knob":            colourOf(func(i *item, n int64) { i.colKnob = n }),
	"col.active_text":     colourOf(func(i *item, n int64) { i.colHere = n }),
	"col.second":          colourOf(func(i *item, n int64) { i.colSecond = n }),
	"col.second_inactive": colourOf(func(i *item, n int64) { i.colSecondTrack = n }),
	"value":               func(i *item, s string) error { i.value = s; return checkText("{" + s + "}") },
	"style":               oneOf(func(i *item, s string) { i.style = s }, "numbers", "dots", "icons", "signs", "plain", "double", "bars", "handle", "fit"),
	"run":                 words(func(i *item, s string) { i.run = s }),
	"every":               whole(1, 86400, func(i *item, n int) { i.every = n }),
	"width":               whole(0, 4000, func(i *item, n int) { i.width = int32(n) }),
	"height":              whole(0, 4000, func(i *item, n int) { i.height = int32(n) }),
	"font_size":           whole(6, 200, func(i *item, n int) { i.fontSize = int32(n) }),
	"rounding":            whole(0, 200, func(i *item, n int) { i.round = int32(n) }),
	"padding":             whole(0, 200, func(i *item, n int) { i.pad, i.padded = int32(n), true }),
	"bold":                yesNo(func(i *item, b bool) { i.bold = b }),
	"rotate":              yesNo(func(i *item, b bool) { i.rotate = b }),
	"stack":               yesNo(func(i *item, b bool) { i.stack = b }),
	"count":               whole(0, 30, func(i *item, n int) { i.shown = n }),
	"items":               func(i *item, s string) error { i.inside = pieces(s); return nil },
	"col.text":            colourOf(func(i *item, n int64) { i.colText = n }),
	"col.background":      colourOf(func(i *item, n int64) { i.colBack = n }),
	"col.active":          colourOf(func(i *item, n int64) { i.colActive = n }),
	"col.inactive":        colourOf(func(i *item, n int64) { i.colTrack = n }),
	"click":               doing(func(i *item, b bind) { i.click = b }),
	"right_click":         doing(func(i *item, b bind) { i.rightClick = b }),
	"scroll_up":           doing(func(i *item, b bind) { i.up = b }),
	"scroll_down":         doing(func(i *item, b bind) { i.down = b }),
	"hover":               words(func(i *item, s string) { i.hover = s }),
}

func pieces(text string) []string {
	list := []string{}
	for _, one := range strings.Split(text, ",") {
		if one = strings.TrimSpace(one); one != "" {
			list = append(list, one)
		}
	}
	return list
}

// glyphs are names for signs in the icon font of Windows. Others can be given
// by their number, such as e701.
var glyphs = map[string]rune{
	"wifi": 0xE701, "bluetooth": 0xE702, "power": 0xE7E8, "search": 0xE721, "settings": 0xE713,
	"volume": 0xE767, "mute": 0xE74F, "battery": 0xE83F, "play": 0xE768, "pause": 0xE769,
	"next": 0xE893, "previous": 0xE892, "lock": 0xE72E, "sleep": 0xE708, "restart": 0xE777,
	"logout": 0xF3B1, "home": 0xE80F, "calendar": 0xE787, "clock": 0xE917, "music": 0xEC4F,
	"picture": 0xE8B9, "folder": 0xE8B7, "terminal": 0xE756, "cpu": 0xE950, "ram": 0xEEA0,
	"disk": 0xEDA2, "apps": 0xE71D, "gauge": 0xEC4A, "brightness": 0xE706, "close": 0xE711,
	"user": 0xE77B, "game": 0xE7FC, "chat": 0xE8BD, "globe": 0xE774, "heart": 0xEB51,
	"star": 0xE734, "desktop": 0xE7F4, "moon": 0xE708, "sun": 0xE706, "download": 0xE896,
	"camera": 0xE722, "microphone": 0xE720, "bell": 0xEA8F, "keyboard": 0xE765, "refresh": 0xE72C,
	"wifi1": 0xE872, "wifi2": 0xE873, "wifi3": 0xE874, "capslock": 0xE752, "numlock": 0xE75F,
	"headphones": 0xE7F6, "speaker": 0xE7F5, "phone": 0xE8EA, "mouse": 0xE962, "link": 0xE71B,
	"unlink": 0xE8CD, "microphone_off": 0xF781, "quiet": 0xE7ED, "add": 0xE710, "clear": 0xE894,
	"windows": 0xE782, "dashboard": 0xF246, "colours": 0xE790, "menu": 0xE700,
}

func glyph(name string) (string, error) {
	if name == "" || name == "none" {
		return "", nil
	}
	if sign, known := glyphs[name]; known {
		return string(sign), nil
	}
	if n, err := strconv.ParseUint(name, 16, 16); err == nil && len(name) == 4 {
		return string(rune(n)), nil
	}
	return "", fmt.Errorf("doesn't know the icon %q", name)
}

type fontKey struct {
	name          string
	size, weight  int32
	turned, signs bool
}

var fonts = map[fontKey]uintptr{}

func fontFor(k fontKey) uintptr {
	if f, known := fonts[k]; known {
		return f
	}
	angle, name, quality := uintptr(0), k.name, uintptr(5)
	if greyText {
		quality = 4
	}
	if k.turned {
		angle = 2700
	}
	if k.signs {
		quality = 4
		if name == "" {
			name = "Segoe Fluent Icons"
		}
	}
	height := -k.size * dots() / 72
	f := call(pCreateFont, num(height), 0, angle, angle, num(k.weight), 0, 0, 0, 1, 0, 0, quality, 0, wide(name))
	fonts[k] = f
	return f
}

func dropFonts() {
	for k, f := range fonts {
		call(pDeleteObject, f)
		delete(fonts, k)
	}
}

// pen draws items, on the bar or in a panel.
type pen struct {
	c       *canvas
	conf    *config
	m       *manager
	upright bool
	panel   *panel // nil on the bar
	spots   []spot
	pill    *slide
	few     bool    // no signs of programs in the other workspaces
	movers  []mover // what never stands still
	crowded bool    // the bar can't have all icons of the tray
	most    int32   // so this is how many places they get
}

func (p *pen) colours(it *item) (text, back, active, track uint32) {
	pick := func(own int64, other uint32) uint32 {
		if own >= 0 {
			return uint32(own)
		}
		return other
	}
	text, active, track = p.conf.text, p.conf.barOn, p.conf.barOff
	if p.panel != nil && p.panel.conf.text >= 0 {
		text = uint32(p.panel.conf.text)
	}
	return pick(it.colText, text), pick(it.colBack, 0), pick(it.colActive, active), pick(it.colTrack, track)
}

func (p *pen) font(it *item, scale float64) uintptr {
	size, weight := p.conf.fontSize, int32(400)
	if it.fontSize > 0 {
		size = it.fontSize
	}
	if it.bold {
		weight = 600
	}
	if it.weight > 0 {
		weight = it.weight
	}
	return fontFor(fontKey{name: p.face(it), size: max(5, int32(float64(size)*scale)), weight: weight})
}

func (p *pen) face(it *item) string {
	if it.font != "" {
		return it.font
	}
	return p.conf.font
}

func (p *pen) signs(it *item, scale float64) (uintptr, int32) {
	size := p.conf.fontSize
	if it.fontSize > 0 {
		size = it.fontSize
	}
	size = int32(float64(size) * scale)
	if it.iconSize > 0 {
		size = it.iconSize
	}
	return fontFor(fontKey{name: p.conf.signFont, size: size, weight: 400, signs: true}), size * dots() / 72
}

func (p *pen) lineHeight(it *item) int32 {
	size := p.conf.fontSize
	if it.fontSize > 0 {
		size = it.fontSize
	}
	return size * dots() * 4 / 72 / 3
}

func (p *pen) corner(it *item, r rect) float64 {
	radius := p.conf.barRound / 2
	if it.round >= 0 {
		radius = it.round
	}
	return float64(min(scaled(radius), r.width()/2, r.height()/2))
}

// words gives the text of an item as it is now.
func (p *pen) words(it *item) string {
	text := it.text
	if p.upright && p.panel == nil && it.side != "" {
		text = it.side
	}
	return p.conf.expand(it, text)
}

func (p *pen) wideText(text string, font uintptr) int32 {
	most := int32(0)
	for _, line := range strings.Split(text, "\n") {
		most = max(most, p.c.width(line, font))
	}
	return most
}

// long gives the room that an item needs along the bar, 0 to leave it out.
func (p *pen) long(it *item, thick int32) int32 {
	pad := scaled(it.pad)
	if p.absent(it) {
		return 0
	}
	fixed := func(n int32) int32 {
		if it.width > 0 {
			return scaled(it.width)
		}
		return n
	}
	if panelOnly[it.kind] {
		return 0
	}
	switch it.kind {
	case "tray":
		n := int32(len(theTray.shown(it)))
		if it.shown > 0 {
			n = min(n, int32(it.shown))
		}
		if p.crowded {
			n = min(n, p.most)
		}
		if n > 0 {
			return n*p.trayStep(it) + 2*it.room()
		}
		return 0
	case "picture", "cover":
		return fixed(thick)
	case "start":
		return fixed(thick)
	case "space":
		return fixed(scaled(10))
	case "workspaces":
		all := int32(0)
		for _, n := range p.spaces(it) {
			all += p.cell(it, n) + scaled(4)
		}
		if it.style == "signs" {
			return all - int32(len(p.spaces(it)))*scaled(4) + 2*it.room()
		}
		return max(0, all-scaled(4))
	case "ring":
		return thick
	case "slider", "line":
		return fixed(scaled(100))
	case "group":
		all := int32(0)
		for _, name := range it.inside {
			if one := p.conf.items[name]; one != nil && one != it {
				if n := p.long(one, thick); n > 0 {
					all += n
				}
			}
		}
		if all > 0 {
			all += 2 * it.room()
		}
		return all
	}
	text := p.words(it)
	sign := p.sign(it)
	if text == "" && (it.text != "" || sign == "") {
		return 0
	}
	_, signSize := p.signs(it, 1.3)
	switch {
	case it.rotate:
		n := 2 * pad
		if text != "" {
			n += p.wideText(text, p.font(it, 1))
		}
		if sign != "" {
			n += signSize + scaled(8)
		}
		if it.width > 0 {
			n = min(n, scaled(it.width))
		}
		return n
	case p.upright:
		n := pad
		if text != "" {
			n += p.lineHeight(it) * int32(1+strings.Count(text, "\n"))
		}
		if sign != "" {
			n += signSize + scaled(4)
		}
		return n
	}
	n := 2 * pad
	if text != "" {
		n += p.wideText(text, p.font(it, 1))
	}
	if sign != "" {
		n += signSize
		if text != "" {
			n += scaled(6)
		}
	}
	if it.width > 0 {
		n = min(n, scaled(it.width))
	}
	return n
}

// tall gives the height that an item needs in a panel, if it is so wide.
func (p *pen) tall(it *item, wide int32) int32 {
	if p.absent(it) {
		return 0
	}
	if it.height > 0 {
		return scaled(it.height)
	}
	count := int32(it.shown)
	switch it.kind {
	case "ring":
		return min(wide, scaled(120))
	case "slider", "line":
		return scaled(26)
	case "option":
		if o, known := findOption(it.setting); known && o.slides() {
			return scaled(slideHigh)
		}
		return scaled(optionHigh)
	case "apps":
		if count < 1 {
			count = 7
		}
		return p.listLine(it)*p.listLines(it, count) + p.searchHeight(it) + scaled(10)
	case "wallpapers":
		if count < 1 {
			count = 5
		}
		return (wide/count-scaled(8))*9/16 + scaled(30)
	case "space":
		return scaled(10)
	case "workspaces", "windows", "start", "tray":
		return scaled(34)
	case "networks", "devices", "notifications", "messages":
		return p.listLine(it) * p.listCount(it)
	case "group":
		most := int32(0)
		for _, name := range it.inside {
			if one := p.conf.items[name]; one != nil && one != it {
				most = max(most, p.tall(one, wide/int32(max(1, len(it.inside)))))
			}
		}
		return most + 2*it.room()
	case "column":
		all, n := int32(0), int32(0)
		for _, name := range it.inside {
			if one := p.conf.items[name]; one != nil && one != it {
				if high := p.tall(one, wide-2*it.room()); high > 0 {
					all, n = all+high, n+1
				}
			}
		}
		return all + max(0, n-1)*scaled(it.gap) + 2*it.room()
	case "calendar":
		return 7*p.lineHeight(it)*3/2 + 2*scaled(it.pad)
	case "picture", "cover":
		return min(wide, scaled(120))
	case "overview":
		screen := aboutMonitor(primaryMonitor()).full
		return wide/max(1, max(count, 5))*screen.height()/max(1, screen.width()) + scaled(16)
	}
	text := p.words(it)
	if text == "" && it.text != "" {
		return 0
	}
	n := 2 * scaled(it.pad)
	if text != "" {
		n += p.lineHeight(it) * int32(1+strings.Count(text, "\n"))
	}
	if sign := p.sign(it); sign != "" {
		_, size := p.signs(it, 1.3)
		if it.stack && text != "" {
			n += size + scaled(5)
		} else {
			n = max(n, size+2*scaled(it.pad))
		}
	}
	return n
}

func (p *pen) spot(it *item, r rect, more spot) {
	more.at, more.item = r, it
	p.spots = append(p.spots, more)
}

func (it *item) clickable() bool { return it.click.action != "" || it.rightClick.action != "" }

// draw puts an item in its place.
func (p *pen) draw(it *item, r rect) {
	if r.empty() || p.panel == nil && panelOnly[it.kind] || p.absent(it) {
		return
	}
	if it.active != "" && p.conf.expand(it, it.active) != "" { // it is on
		_, _, active, _ := p.colours(it)
		lit := *it
		lit.colBack = int64(active)
		if it.colHere >= 0 {
			lit.colText, lit.colIcon = it.colHere, it.colHere
		}
		it = &lit
	}
	text, back, active, track := p.colours(it)
	if it.colBack >= 0 {
		p.plate(it, r, back)
	}
	if hot := p.panel; hot != nil && it.clickable() && r.has(hot.mouse.x, hot.mouse.y) {
		under := back
		if it.colBack < 0 {
			under = p.panel.back()
		}
		p.plate(it, r, blend(under, text, 26))
	}
	switch it.kind {
	case "option":
		p.option(it, r, text, active, track)
		return
	case "space":
		return
	case "column":
		p.spot(it, r, spot{})
		p.column(it, r)
		return
	case "calendar":
		p.spot(it, r, spot{})
		p.calendar(it, r, text, active, track)
		return
	case "picture":
		p.spot(it, r, spot{})
		p.photo(it, r, text)
		return
	case "cover":
		p.spot(it, r, spot{})
		p.cover(it, r, text, active, track)
		return
	case "overview":
		p.overview(it, r, text, active, track)
		return
	case "start":
		p.spot(it, r, spot{})
		p.startSign(r, text)
		return
	case "workspaces":
		p.workspaces(it, r, text, active, track)
		return
	case "windows":
		p.windows(it, r)
		return
	case "tray":
		p.tray(it, r)
		return
	case "networks", "devices", "notifications", "messages":
		p.list(it, r, text, active, track)
		return
	case "ring":
		p.spot(it, r, spot{})
		if it.style == "double" {
			p.double(it, r, text, active, track)
			return
		}
		p.ringItem(it, r, text, active, track)
		return
	case "slider", "line":
		p.spot(it, r, spot{})
		p.slider(it, r, text, active, track)
		return
	case "apps":
		p.panel.drawApps(p, it, r, text, active, track)
		return
	case "wallpapers":
		p.panel.drawWallpapers(p, it, r, text, active, track)
		return
	case "group":
		p.spot(it, r, spot{})
		p.group(it, r)
		return
	}
	p.spot(it, r, spot{})
	words := p.words(it)
	sign := p.sign(it)
	if words == "" && it.text != "" {
		return
	}
	mark := text
	if it.colIcon >= 0 {
		mark = uint32(it.colIcon)
	}
	signFont, signSize := p.signs(it, 1.3)
	font := p.font(it, 1)
	x, y := r.middle()
	pad := scaled(it.pad)
	switch {
	case it.rotate:
		size := p.conf.fontSize
		if it.fontSize > 0 {
			size = it.fontSize
		}
		weight := int32(400)
		if it.bold {
			weight = 600
		}
		if it.weight > 0 {
			weight = it.weight
		}
		at := r.top + pad
		if sign != "" {
			p.c.text(rect{r.left, at, r.right, at + signSize}, sign, signFont, mark, textCentre)
			at += signSize + scaled(8)
		}
		words = p.shorten(plainWords(words), font, r.bottom-at-pad/2)
		p.c.turned(x+p.lineHeight(it)/2, at, words, fontFor(fontKey{name: p.face(it), size: size, weight: weight, turned: true}), text)
	case sign != "" && words == "":
		p.c.text(r, sign, signFont, mark, textCentre)
	case sign != "" && (it.stack || p.upright && p.panel == nil):
		high := p.lineHeight(it) * int32(1+strings.Count(words, "\n"))
		top := y - (signSize+scaled(4)+high)/2
		p.c.text(rect{r.left, top, r.right, top + signSize}, sign, signFont, mark, textCentre)
		p.lines(rect{r.left, top + signSize + scaled(4), r.right, top + signSize + scaled(4) + high}, words, font, text, p.lineHeight(it), textCentre)
	case sign != "":
		wide := min(p.wideText(words, font), r.width()-2*pad-signSize-scaled(6))
		left := x - (wide+signSize+scaled(6))/2
		if it.align == "left" {
			left = r.left + pad
		} else if it.align == "right" {
			left = r.right - pad - wide - signSize - scaled(6)
		}
		p.c.text(rect{left - scaled(2), r.top, left + signSize + scaled(2), r.bottom}, sign, signFont, mark, textCentre)
		p.c.text(rect{left + signSize + scaled(6), r.top, r.right - pad/2, r.bottom}, words, font, text, textLeft)
	default:
		how := uint32(textCentre)
		if p.panel != nil && it.align != "center" {
			r.left, r.right = r.left+pad, r.right-pad
			if how = textLeft; it.align == "right" {
				how = textRight
			}
		}
		p.lines(r, words, font, text, p.lineHeight(it), how)
	}
}

// greyText draws text without the coloured edges that Windows gives it.
var greyText bool

// panelOnly are the kinds that need the room of a panel.
var panelOnly = map[string]bool{"apps": true, "wallpapers": true, "column": true, "calendar": true, "overview": true, "networks": true, "devices": true, "notifications": true, "messages": true, "option": true}

func (p *pen) lines(r rect, text string, font uintptr, colour uint32, high int32, how uint32) {
	list := strings.Split(text, "\n")
	_, y := r.middle()
	top := y - high*int32(len(list))/2
	for i, line := range list {
		p.c.text(rect{r.left, top + high*int32(i), r.right, top + high*int32(i+1)}, line, font, colour, how)
	}
}

// shorten cuts a text off with three dots.
func (p *pen) shorten(text string, font uintptr, room int32) string {
	if p.c.width(text, font) <= room {
		return text
	}
	list := []rune(text)
	for len(list) > 0 && p.c.width(string(list)+"…", font) > room {
		list = list[:len(list)-1]
	}
	return string(list) + "…"
}

// turned writes from top to bottom.
// plainWords leaves out small pictures, such as emoji. Turned text can't take
// them from another font, and would show an empty box.
func plainWords(text string) string {
	return strings.TrimSpace(strings.Map(func(r rune) rune {
		if r >= 0x2190 && r < 0x2E80 || r >= 0xFE00 && r < 0xFE10 || r >= 0x1F000 || r == 0x200D {
			return -1
		}
		return r
	}, text))
}

func (c *canvas) turned(x, y int32, text string, font uintptr, colour uint32) {
	if greyText && c.bits != nil && inkwell.bits == nil {
		high := scaled(60)
		c.ink(rect{x - high, y, x, min(c.area.bottom, y+c.width(text, font)+high)}, colour, func(on *canvas, at rect) { on.turned(at.right, 0, text, font, 0xffffff) })
		return
	}
	old := call(pSelectObject, c.dc, font)
	call(pSetTextColor, c.dc, uintptr(colour))
	list, _ := syscall.UTF16FromString(text)
	call(pTextOut, c.dc, num(x), num(y), ptr(&list[0]), uintptr(len(list)-1))
	call(pSelectObject, c.dc, old)
}

func (p *pen) group(it *item, r rect) {
	if p.panel != nil {
		inset := it.room()
		p.across(it.inside, rect{r.left + inset, r.top + inset, r.right - inset, r.bottom - inset}, scaled(it.gap))
		return
	}
	from, end := r.left+it.room(), r.right
	thick := r.height()
	if p.upright {
		from, end, thick = r.top+it.room(), r.bottom, r.width()
	}
	for _, name := range it.inside {
		one := p.conf.items[name]
		if one == nil || one == it {
			continue
		}
		n := p.long(one, thick)
		if n <= 0 || from >= end {
			continue
		}
		part := rect{from, r.top, min(end, from+n), r.bottom}
		if p.upright {
			part = rect{r.left, from, r.right, min(end, from+n)}
		}
		p.draw(one, part)
		from += n
	}
}

// across divides a row of a panel. Items with a width of their own get that,
// and the others share the rest.
func (p *pen) across(names []string, r rect, gap int32) {
	var list []*item
	rest, free := r.width(), int32(0)
	for _, name := range names {
		one := p.conf.items[name]
		if one == nil || p.absent(one) || !one.grow && p.tall(one, r.width()) == 0 {
			continue
		}
		list = append(list, one)
		if one.width > 0 {
			rest -= scaled(one.width)
		} else {
			free++
		}
	}
	rest -= gap * int32(len(list)-1)
	x := r.left
	if free == 0 {
		x += max(0, rest) / 2
	}
	for _, one := range list {
		n := max(1, scaled(one.width))
		if one.width == 0 {
			n = max(0, rest) / free
		}
		p.draw(one, rect{x, r.top, min(x+n, r.right), r.bottom})
		x += n + gap
	}
}

func (p *pen) part(it *item) float64 {
	if it.value == "" {
		return 0
	}
	return min(max(factOf(it.value).part, 0), 1)
}

func (p *pen) ringItem(it *item, r rect, text, active, track uint32) {
	x, y := r.middle()
	size := float64(min(r.width(), r.height()))
	thick := max(2, size*0.075)
	radius := size/2 - thick/2 - 1
	const open = 0.18 // of the circle, at the bottom
	from := 0.5 + open/2
	p.c.ring(float64(x), float64(y), radius, thick, from, 1-open, track)
	if part := p.part(it); part > 0.005 {
		p.c.ring(float64(x), float64(y), radius, thick, from, (1-open)*part, active)
	}
	if sign, _ := glyph(it.icon); sign != "" && it.text == "" {
		font, _ := p.signs(it, 1.3)
		p.c.text(r, sign, font, text, textCentre)
	} else if words := p.words(it); words != "" {
		if it.label == "" {
			p.c.text(r, words, p.font(it, 1), text, textCentre)
			return
		}
		high := p.lineHeight(it)
		p.c.text(rect{r.left, y - high*3/2, r.right, y + high/2}, words, p.font(it, 1.5), text, textCentre)
		p.c.text(rect{r.left, y + high*2/5, r.right, y + high*7/5}, p.conf.expand(it, it.label), p.font(it, 0.85), blend(p.panelBack(), text, 180), textCentre)
	}
}

func (p *pen) panelBack() uint32 {
	if p.panel != nil {
		return p.panel.back()
	}
	return p.conf.back
}

func (p *pen) slider(it *item, r rect, text, active, track uint32) {
	part := p.part(it)
	mark, knob := text, active
	if it.colIcon >= 0 {
		mark = uint32(it.colIcon)
	}
	if it.colKnob >= 0 {
		knob = uint32(it.colKnob)
	}
	if r.height() > r.width() { // upright
		wide := scaled(34)
		if it.thick > 0 {
			wide = scaled(it.thick)
		}
		wide = min(r.width(), wide)
		x, _ := r.middle()
		r.left, r.right = x-wide/2, x-wide/2+wide
		it.place = r
		p.c.curve(r, float64(wide)/2, track)
		full := r
		full.top = r.bottom - max(wide, int32(part*float64(r.height())))
		p.c.curve(full, float64(wide)/2, active)
		if it.colKnob >= 0 {
			p.c.curve(rect{r.left, full.top, r.right, full.top + wide}, float64(wide)/2, knob)
		}
		if sign := p.sign(it); sign != "" {
			font, _ := p.signs(it, 1.2)
			p.c.text(rect{r.left, full.top, r.right, full.top + wide}, sign, font, mark, textCentre)
		}
		return
	}
	if sign := p.sign(it); sign != "" {
		font, size := p.signs(it, 1.3)
		p.c.text(rect{r.left, r.top, r.left + size + scaled(6), r.bottom}, sign, font, mark, textCentre)
		r.left += size + scaled(12)
	}
	it.place = r
	_, y := r.middle()
	high := scaled(8)
	if it.kind == "line" {
		high = scaled(5)
	}
	if it.thick > 0 {
		high = scaled(it.thick)
	}
	bar := rect{r.left, y - high/2, r.right, y - high/2 + high}
	if it.style == "handle" { // a small upright bar, with room around it
		slim, room := scaled(6), scaled(5)
		at := r.left + int32(part*float64(r.width()-slim))
		if left := (rect{bar.left, bar.top, at - room, bar.bottom}); left.width() > 1 {
			p.c.curve(left, float64(high)/2, active)
		}
		if right := (rect{at + slim + room, bar.top, bar.right, bar.bottom}); right.width() > 1 {
			p.c.curve(right, float64(high)/2, track)
		}
		tall := min(high*3, r.height())
		p.c.curve(rect{at, y - tall/2, at + slim, y - tall/2 + tall}, float64(slim)/2, knob)
		return
	}
	p.c.curve(bar, float64(high)/2, track)
	end := r.left + int32(part*float64(r.width()))
	if end-r.left >= high {
		p.c.curve(rect{r.left, bar.top, end, bar.bottom}, float64(high)/2, active)
	}
	if it.kind == "slider" {
		size := max(scaled(16), high)
		at := min(max(end-size/2, r.left), r.right-size)
		p.c.curve(rect{at, y - size/2, at + size, y - size/2 + size}, float64(size)/2, knob)
	}
}

func (p *pen) startSign(r rect, colour uint32) {
	x, y := r.middle()
	size, gap := scaled(6), scaled(1)
	for _, at := range []point{{x - size - gap, y - size - gap}, {x + gap, y - size - gap}, {x - size - gap, y + gap}, {x + gap, y + gap}} {
		p.c.fill(rect{at.x, at.y, at.x + size, at.y + size}, colour)
	}
}

// spaces gives the workspaces to show: those with windows, the one on the
// screen, and the first few if the user wants that.
func (p *pen) spaces(it *item) []int {
	has := map[int]bool{p.m.workspace: true}
	for _, t := range p.m.tiles {
		has[t.workspace] = true
	}
	var list []int
	for n := 1; n <= 9; n++ {
		if has[n] || n <= it.shown {
			list = append(list, n)
		}
	}
	return list
}

func (p *pen) inSpace(n int) []*tile {
	var list []*tile
	for _, t := range p.m.tiles {
		if t.workspace == n && t.icon != 0 && len(list) < 5 {
			list = append(list, t)
		}
	}
	return list
}

// signsIn gives the ones that get a sign of their own.
func (p *pen) signsIn(it *item, n int) []*tile {
	if p.few && n != p.m.workspace {
		return nil
	}
	list := p.inSpace(n)
	if it.perSpace > 0 && len(list) > it.perSpace {
		sort.SliceStable(list, func(a, b int) bool { return list[a].used > list[b].used })
		list = list[:it.perSpace]
	}
	return list
}

func (p *pen) cell(it *item, n int) int32 {
	if it.style == "signs" {
		step := it.step()
		if count := int32(len(p.signsIn(it, n))); count > 0 {
			return step + scaled(2) + count*step + scaled(7)
		}
		return step + scaled(2)
	}
	size := scaled(26)
	if it.style == "dots" || it.style == "icons" {
		size = scaled(20)
	}
	if it.style == "icons" {
		size += max(0, int32(len(p.inSpace(n)))-1) * scaled(20)
	}
	return size
}

// step is the room of one sign.
func (it *item) step() int32 {
	if it.line > 0 {
		return scaled(it.line)
	}
	return scaled(28)
}

// signed draws a sign for each workspace and for the programs in it. What
// marks the one on the screen slides from the last one.
func (p *pen) signed(it *item, r rect, text, active, track uint32) {
	from := r.left + it.room()
	if p.upright {
		from = r.top + it.room()
	}
	step := it.step()
	font, _ := p.signs(it, 1.3)
	type mark struct {
		at     rect
		sign   string
		colour uint32
	}
	var marks []mark
	place := func(from, size int32) rect {
		x, y := r.middle()
		if p.upright {
			return rect{x - step/2, from, x - step/2 + step, from + size}
		}
		return rect{from, y - step/2, from + size, y - step/2 + step}
	}
	var pill [2]float64
	for _, n := range p.spaces(it) {
		size := p.cell(it, n)
		windows := p.signsIn(it, n)
		here := n == p.m.workspace
		first, colour, one := it.empty, track, from+scaled(1)
		if len(p.inSpace(n)) > 0 {
			first, colour = it.full, text
		}
		if here {
			colour = text
			if it.colHere >= 0 {
				colour = uint32(it.colHere)
			}
			if it.here != "" {
				first = it.here
			}
			pill = [2]float64{float64(one), float64(size - scaled(2))}
		}
		sign, _ := glyph(first)
		marks = append(marks, mark{place(one, step), sign, colour})
		for i, t := range windows {
			marks = append(marks, mark{place(one+step*int32(i+1), step), p.conf.signOf(t.exe), colour})
		}
		p.spot(it, place(from, size), spot{number: n})
		from += size
	}
	if p.pill != nil {
		pill = p.pill.now(pill, p.conf)
	}
	if pill[1] > 0 {
		at := place(round(pill[0]), round(pill[1]))
		p.c.curve(at, float64(step)/2, active)
	}
	for _, one := range marks {
		if one.sign != "" {
			p.c.text(one.at, one.sign, font, one.colour, textCentre)
		} else if one.colour != 0 { // a dot
			x, y := one.at.middle()
			dot := scaled(8)
			p.c.curve(rect{x - dot/2, y - dot/2, x - dot/2 + dot, y - dot/2 + dot}, float64(dot)/2, one.colour)
		}
	}
}

// slide is something that goes from one place to another: where it begins, and
// how long it is.
type slide struct {
	from, to [2]float64
	began    time.Time
	known    bool
}

func (s *slide) now(to [2]float64, c *config) [2]float64 {
	if !s.known {
		s.from, s.to, s.known = to, to, true
	}
	at := func() [2]float64 {
		part := c.along(time.Since(s.began))
		return [2]float64{s.from[0] + (s.to[0]-s.from[0])*part, s.from[1] + (s.to[1]-s.from[1])*part}
	}
	if s.to != to {
		s.from, s.to, s.began = at(), to, time.Now()
	}
	return at()
}

func (s *slide) moving(c *config) bool {
	return s.known && c.motion && time.Since(s.began) < c.panelTime()+20*time.Millisecond
}

func (p *pen) workspaces(it *item, r rect, text, active, track uint32) {
	if it.style == "signs" {
		p.signed(it, r, text, active, track)
		return
	}
	list := p.spaces(it)
	from := r.left
	if p.upright {
		from = r.top
	}
	font := fontFor(fontKey{name: p.conf.font, size: p.conf.fontSize, weight: 600})
	for _, n := range list {
		size := p.cell(it, n)
		at := rect{from, r.top, from + size, r.bottom}
		if p.upright {
			at = rect{r.left, from, r.right, from + size}
		}
		from += size + scaled(4)
		here := n == p.m.workspace
		windows := p.inSpace(n)
		x, y := at.middle()
		if it.style == "dots" || it.style == "icons" {
			slim := scaled(20)
			pill := rect{x - slim/2, y - slim/2, x - slim/2 + slim, y - slim/2 + slim}
			if p.upright {
				pill.top, pill.bottom = at.top, at.bottom
			} else {
				pill.left, pill.right = at.left, at.right
			}
			if here {
				p.c.curve(pill, float64(slim)/2, active)
			}
			if it.style == "icons" && len(windows) > 0 {
				for i, t := range windows {
					sx, sy := at.left+scaled(2)+int32(i)*scaled(20), y-scaled(8)
					if p.upright {
						sx, sy = x-scaled(8), at.top+scaled(2)+int32(i)*scaled(20)
					}
					p.c.icon(t.icon, sx, sy, scaled(16))
				}
			} else {
				dot, colour := scaled(6), track
				if here || len(windows) > 0 {
					dot, colour = scaled(8), text
				}
				p.c.curve(rect{x - dot/2, y - dot/2, x - dot/2 + dot, y - dot/2 + dot}, float64(dot)/2, colour)
			}
		} else {
			back := track
			if here {
				back = active
			}
			p.c.curve(at, p.corner(it, at), back)
			p.c.text(at, strconv.Itoa(n), font, text, textCentre)
		}
		p.spot(it, at, spot{number: n})
	}
}

// windows draws a button for every window. The one in use is the widest, like
// on the screen itself.
// listed gives the windows of this workspace that get a button: those that are
// minimized or wait for room. The others are in front of the user anyway.
func (p *pen) listed(it *item) (tiles []*tile) {
	for _, t := range p.m.tiles {
		if t.workspace == p.m.workspace && (it.all || t.waiting || isTrue(pIsIconic, t.window)) {
			tiles = append(tiles, t)
		}
	}
	return tiles
}

func (p *pen) windows(it *item, r rect) {
	tiles := p.listed(it)
	if len(tiles) == 0 {
		return
	}
	text, _, active, track := p.colours(it)
	from, to, thick := r.left, r.right, r.height()
	if p.upright {
		from, to, thick = r.top, r.bottom, r.width()
	}
	edge := scaled(4)
	front := inUse()
	small, big := scaled(150), scaled(280)
	if p.upright {
		small, big = thick, thick*3/2
	}
	need := small*int32(len(tiles)-1) + big + edge*int32(len(tiles)-1)
	if free := to - from; need > free {
		big = max(thick, big*free/need)
		small = max(scaled(10), (free-big-edge*int32(len(tiles)-1))/int32(max(1, len(tiles)-1)))
	}
	icon := scaled(16)
	for _, t := range tiles {
		size, back, weight := small, track, int32(400)
		if t.window == front {
			size, back, weight = big, active, 600
		} else if it.all && isTrue(pIsIconic, t.window) {
			back = p.panelBack() // minimized, or waiting for room
		}
		if from+size > to+edge {
			return // no room for more
		}
		at := rect{from, r.top, from + size, r.bottom}
		if p.upright {
			at = rect{r.left, from, r.right, from + size}
		}
		p.c.curve(at, p.corner(it, at), back)
		p.spot(it, at, spot{window: t.window})
		from += size + edge
		x, y := at.middle()
		if !p.upright && at.width() > scaled(60) {
			x = at.left + scaled(8) + icon/2
			words := rect{x + icon/2 + scaled(7), at.top, at.right - scaled(8), at.bottom}
			p.c.text(words, t.title, fontFor(fontKey{name: p.conf.font, size: p.conf.fontSize, weight: weight}), text, textLeft)
		}
		if t.icon != 0 {
			p.c.icon(t.icon, x-icon/2, y-icon/2, icon)
		}
	}
}

// usesKind tells whether the bar or a panel has an item of some kind.
func (c *config) usesKind(kind string) bool {
	seen := map[string]bool{}
	var look func(names []string) bool
	look = func(names []string) bool {
		for _, name := range names {
			it := c.items[name]
			if it == nil || seen[name] {
				continue
			}
			seen[name] = true
			if it.kind == kind || (it.kind == "group" || it.kind == "column") && look(it.inside) {
				return true
			}
		}
		return false
	}
	if c.bar == "own" && (look(c.left) || look(c.centre) || look(c.right)) {
		return true
	}
	for _, panel := range c.panels {
		for _, page := range panel.tabs {
			for _, row := range page.rows {
				if look(row) {
					return true
				}
			}
		}
	}
	return false
}

// uses reports how often items have to be drawn again, in seconds. 0 means
// only when something happens, 60 is for the clock.
func (c *config) uses(names []string, deep int) int {
	soonest := 0
	sooner := func(n int) {
		if n > 0 && (soonest == 0 || n < soonest) {
			soonest = n
		}
	}
	for _, name := range names {
		it := c.items[name]
		if it == nil || deep > 5 {
			continue
		}
		if it.kind == "group" || it.kind == "column" {
			sooner(c.uses(it.inside, deep+1))
		}
		if it.kind == "cover" {
			sooner(1)
		}
		if strings.HasPrefix(it.setting, "windows.") {
			sooner(2)
		}
		if listKinds[it.kind] && it.kind != "messages" {
			sooner(5)
		}
		text := it.active + it.text + it.side + it.label + it.text2 + it.label2 + it.when + it.icon
		if it.value2 != "" {
			text += "{" + it.value2 + "}"
		}
		if it.value != "" {
			text += "{" + it.value + "}"
		}
		for _, match := range factPlace.FindAllStringSubmatch(text, -1) {
			switch {
			case match[1] == "time" && strings.Contains(match[2], "%S"), match[1] == "clock" && strings.Contains(c.clock, "%S"):
				sooner(1)
			case match[1] == "time" || match[1] == "clock":
				sooner(60)
			case strings.HasPrefix(match[1], "song"), match[1] == "artist", match[1] == "playing":
				sooner(min(it.every, 5))
			case !quiet[match[1]]:
				sooner(it.every)
			}
		}
	}
	return soonest
}

func round(f float64) int32 { return int32(math.Floor(f + 0.5)) }
