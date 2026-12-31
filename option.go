package main

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

// moreOptions are not in the settings window, but a panel can have them.
var moreOptions = []option{
	{label: "Frame around the screen", section: "frame", name: "size", high: 40, now: func(c *config) string { return number(c.frame) }},
	{label: "How round it is", section: "frame", name: "rounding", high: 60, now: func(c *config) string { return number(c.frameRound) }},
	{label: "How long movements take", section: "animations", name: "duration", high: 1000, unit: " ms", now: func(c *config) string { return fmt.Sprint(c.duration) }},
	{label: "How long messages stay", section: "messages", name: "duration", low: 1000, high: 15000, unit: " ms", now: func(c *config) string { return fmt.Sprint(c.messageTime) }},
	{label: "Colours", section: "colors", name: "source", choices: []string{"From the wallpaper", "One colour"}, values: []string{"wallpaper", "accent"}, now: func(c *config) string { return c.colours }},
	{label: "Size of everything", section: "general", name: "scale", low: 50, high: 200, unit: "%", now: func(c *config) string { return number(c.zoom) }},
}

// An item of the type option shows one setting, and changes it: a switch, a
// line to drag, or a few choices. It can be a setting of voidtile, such as
// general.gaps_in, or one of Windows, such as windows.sleep.

// find gives the option with a name such as general.gaps_in.
func findOption(name string) (option, bool) {
	for _, list := range [][]option{options, moreOptions, systemOptions} {
		for _, o := range list {
			if o.section+"."+o.name == name {
				return o, true
			}
		}
	}
	return option{}, false
}

func optionNames() (all []string) {
	for _, list := range [][]option{options, moreOptions, systemOptions} {
		for _, o := range list {
			all = append(all, o.section+"."+o.name)
		}
	}
	return all
}

func (o option) turns() bool  { return len(o.values) == 2 && o.values[0] == "true" }
func (o option) slides() bool { return len(o.values) == 0 }

// choose makes a value count.
func (o option) choose(value string) {
	if o.set != nil {
		o.set(value)
		return
	}
	if err := storeOption(app.path, o, value); err != nil {
		tell("The settings couldn't be saved.\n\n" + err.Error())
		return
	}
	trial[o.section+"."+o.name] = value // until the file was read again
	call(pPostMessage, app.window, msgReload, 0, 0)
}

// trial has what the user chose just now, as long as it isn't true yet.
var trial = map[string]string{}

func (o option) value(c *config) string {
	if value, known := trial[o.section+"."+o.name]; known {
		return value
	}
	return o.now(c)
}

// storeOption writes one value to the file. The program notices and applies it.
func storeOption(path string, o option, value string) error {
	raw, err := readShared(path)
	if err != nil {
		return err
	}
	return os.WriteFile(path, []byte(changeFor(string(raw), filepath.Dir(path), o, value)), 0o644)
}

// slideOption is called while the user drags the line of an option.
func (p *panel) slideOption(it *item, part float64) {
	o, _ := findOption(it.setting)
	value := nearest(part, o)
	if o.live {
		o.set(value)
		return
	}
	trial[it.setting] = value
}

// slid is for when they let go.
func (p *panel) slid(it *item) {
	o, _ := findOption(it.setting)
	if value, known := trial[it.setting]; known && !o.live {
		delete(trial, it.setting)
		o.choose(value)
		if o.set != nil {
			p.fresh()
		}
	}
}

const optionHigh, slideHigh = 56, 74

func (p *pen) option(it *item, r rect, text, active, track uint32) {
	o, known := findOption(it.setting)
	if known && len(it.values) > 0 {
		o.choices, o.values = it.choices, it.values
	}
	pad := scaled(it.pad)
	if !it.padded {
		pad = scaled(18)
	}
	if far(track, p.under(it)) < 60 { // or nobody would see it
		track = blend(p.under(it), text, 40)
	}
	on := p.under(it) // the words and the knob on the active colour
	if it.colHere >= 0 {
		on = uint32(it.colHere)
	} else if far(on, active) < 300 {
		on = text
	}
	mark := blend(p.under(it), text, 170)
	if it.colIcon >= 0 {
		mark = uint32(it.colIcon)
	}
	left, right, high := r.left+pad, r.right-pad, r.height()
	head := r
	if known && o.slides() {
		head.bottom = r.top + high*11/20
		head.top += scaled(4)
	}
	if sign := p.sign(it); sign != "" {
		font, size := p.signs(it, 1.4)
		p.c.text(rect{left - scaled(2), r.top, left + size + scaled(2), r.bottom}, sign, font, mark, textCentre)
		left += size + scaled(14)
	}
	label := p.words(it)
	if label == "" {
		label = o.label
	}
	small := *it
	small.fontSize = max(6, it.labelSize)
	if it.labelSize == 0 {
		small.fontSize = max(6, p.conf.fontSize*8/10)
	}
	end := right // where the words have to end
	value := ""
	if known {
		value = o.value(p.conf)
	}
	font := p.font(it, 1)
	_, middle := r.middle()
	switch {
	case !known: // it leads somewhere else
		p.c.text(rect{right - scaled(14), r.top, right, r.bottom}, "›", fontFor(fontKey{name: p.conf.font, size: 15, weight: 400}), mark, textRight)
		p.spot(it, r, spot{})
		end -= scaled(24)
	case o.slides():
		n := 0
		fmt.Sscan(value, &n)
		p.c.text(rect{right - scaled(90), head.top, right, head.bottom}, value+o.unit, font, mark, textRight)
		end -= scaled(94)
		line := rect{left, head.bottom - scaled(2), right, r.bottom - scaled(8)}
		_, y := line.middle()
		it.place = line
		thick := scaled(8)
		at := line.left + int32(float64(line.width()-scaled(6))*float64(min(max(n, o.low), o.high)-o.low)/float64(max(1, o.high-o.low)))
		p.c.curve(rect{line.left, y - thick/2, max(line.left, at-scaled(5)), y - thick/2 + thick}, float64(thick)/2, active)
		p.c.curve(rect{min(line.right, at+scaled(11)), y - thick/2, line.right, y - thick/2 + thick}, float64(thick)/2, track)
		p.c.curve(rect{at, y - scaled(10), at + scaled(6), y + scaled(10)}, float64(scaled(3)), active)
		p.spot(it, rect{line.left - scaled(8), line.top, line.right + scaled(8), r.bottom}, spot{})
	case o.turns():
		wide, tall := scaled(46), scaled(26)
		at := rect{right - wide, middle - tall/2, right, middle - tall/2 + tall}
		is, knob, dot := value == "true", mark, scaled(14)
		back := track
		if is {
			back, dot, knob = active, scaled(18), on
		}
		p.c.curve(at, float64(tall)/2, back)
		x := at.left + tall/2
		if is {
			x = at.right - tall/2
		}
		p.c.curve(rect{x - dot/2, middle - dot/2, x - dot/2 + dot, middle - dot/2 + dot}, float64(dot)/2, knob)
		p.spot(it, r, spot{act: func(button int) {
			if button == leftButton {
				o.choose(fmt.Sprint(!is))
			}
		}})
		end = at.left - scaled(12)
	default:
		wide := make([]int32, len(o.choices))
		all := int32(0)
		for i, one := range o.choices {
			wide[i] = p.c.width(one, font) + scaled(22)
			all += wide[i] + scaled(4)
		}
		tall := min(scaled(34), high-scaled(8))
		x := max(left, right-all+scaled(4))
		end = x - scaled(12)
		for i, one := range o.choices {
			if x+wide[i] > right+scaled(4) {
				break
			}
			at := rect{x, middle - tall/2, x + wide[i], middle - tall/2 + tall}
			back, colour := track, text
			if o.values[i] == value {
				back, colour = active, on
			} else if hot := p.panel.mouse; at.has(hot.x, hot.y) {
				back = blend(track, text, 26)
			}
			round := scaled(8)
			if o.values[i] == value {
				round = tall / 2
			}
			p.c.curve(at, float64(round), back)
			p.c.text(at, one, font, colour, textCentre)
			pick := o.values[i]
			p.spot(it, rect{at.left - scaled(2), r.top, at.right + scaled(2), r.bottom}, spot{act: func(button int) {
				if button == leftButton {
					o.choose(pick)
				}
			}})
			x += wide[i] + scaled(4)
		}
	}
	below := p.conf.expand(it, it.label)
	if below == "" || known && o.slides() {
		p.c.text(rect{left, head.top, end, head.bottom}, p.shorten(label, font, end-left), font, text, textLeft)
		return
	}
	first, second := p.lineHeight(it), p.lineHeight(&small)
	top := middle - (first+second)/2
	p.c.text(rect{left, top, end, top + first}, p.shorten(label, font, end-left), font, text, textLeft)
	low := p.font(&small, 1)
	p.c.text(rect{left, top + first, end, top + first + second}, p.shorten(strings.ReplaceAll(below, "\n", " "), low, end-left), low, mark, textLeft)
}

// plate draws the background of an item. With corners = top, only those are
// round, so that several of them look like one.
func (p *pen) plate(it *item, r rect, colour uint32) {
	big := p.corner(it, r)
	small := min(big, float64(scaled(4)))
	_, middle := r.middle()
	switch it.corners {
	case "none":
		p.c.curve(r, small, colour)
		return
	case "top":
		p.c.curve(rect{r.left, middle - int32(small) - 1, r.right, r.bottom}, small, colour)
		p.c.curve(r, big, colour)
	case "bottom":
		p.c.curve(rect{r.left, r.top, r.right, middle + int32(small) + 1}, small, colour)
		p.c.curve(r, big, colour)
	default:
		p.c.curve(r, big, colour)
		return
	}
	p.c.fill(rect{r.left, middle - scaled(2), r.right, middle + scaled(2)}, colour)
}

// far is how much two colours differ, from 0 to 765.
func far(a, b uint32) int {
	sum := 0
	for i := 0; i < 24; i += 8 {
		d := int(a>>i&255) - int(b>>i&255)
		sum += max(d, -d)
	}
	return sum
}
