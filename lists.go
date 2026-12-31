package main

import (
	"fmt"
	"strings"
	"time"
)

// Lists in a panel: networks, devices, notifications and messages. They look
// the same and work the same.

type line struct {
	icon, picture     string
	head, title, more string
	button            string // a sign at the end of the line
	on                bool   // in use
	quiet             bool   // the button only shows when the mouse is there
	act, press        func()
}

var listKinds = map[string]bool{"networks": true, "devices": true, "notifications": true, "messages": true}

// entries gives what is in a list now, or the words for when there is nothing.
func (p *pen) entries(it *item) (all []line, empty string, click func()) {
	switch it.kind {
	case "networks":
		now := networksNow()
		empty = "No networks found"
		if radiosNow().wifi && !radiosNow().wifiOn {
			empty = "Wi-Fi is off"
		} else if now.denied {
			return nil, "Windows wants you to allow this first", func() { openPage("ms-settings:privacy-location") }
		}
		for _, one := range now.list {
			next := line{icon: one.sign(), title: one.name, button: "link", on: one.on, act: one.join, press: one.join}
			switch {
			case one.waiting:
				next.more = "Connecting..."
			case one.on:
				next.more, next.button, next.act, next.press = "Connected", "unlink", nil, one.leave
			case one.profile != "":
				next.more = "Saved"
			case one.locked:
				next.more = "Needs a password"
			default:
				next.more = "Open to everybody"
			}
			all = append(all, next)
		}
	case "devices":
		empty = "No devices"
		if radiosNow().blue && !radiosNow().blueOn {
			empty = "Bluetooth is off"
		}
		for _, one := range devicesNow() {
			next := line{icon: one.sign, title: one.name, button: "link", on: one.on, more: "Not connected"}
			next.press = func() { one.connect(!one.on) }
			switch {
			case one.waiting:
				next.more = "One moment..."
			case one.on:
				next.more, next.button = "Connected", "unlink"
			default:
				next.act = next.press
			}
			all = append(all, next)
		}
	case "notifications":
		now := noticesNow()
		if empty = "Nothing new"; now.denied {
			return nil, "Windows wants you to allow this first", func() { openPage("ms-settings:privacy-notifications") }
		}
		for _, one := range now.list {
			next := line{icon: "bell", head: one.app, title: one.title, more: one.text, button: "close", quiet: true, act: one.open, press: func() { dismiss(one.id) }}
			if one.appID != "" {
				next.picture = installed{id: one.appID}.path()
			}
			if one.when > 0 {
				next.head += fmt.Sprintf("  %02d:%02d", one.hour, one.minute)
			}
			all = append(all, next)
		}
	case "messages":
		for _, one := range messages {
			next := line{icon: one.icon, head: one.head, title: one.title, more: one.more, act: func() { p.panel.forget(one) }}
			if note := one.note; note != nil {
				next.act = func() { note.open(); p.panel.forget(one) }
				next.button, next.quiet, next.press = "close", true, func() { dismiss(note.id); p.panel.forget(one) }
				if note.appID != "" {
					next.picture = installed{id: note.appID}.path()
				}
			}
			all = append(all, next)
		}
	}
	if it.text != "" {
		empty = p.words(it)
	}
	return all, empty, nil
}

// forget takes a message away before its time.
func (p *panel) forget(which said) {
	if len(messages) < 2 {
		p.until = time.Now() // the panel goes, and the message with it
		for i := range messages {
			messages[i].until = p.until
		}
		return
	}
	rest := messages[:0]
	for _, one := range messages {
		if one != which {
			rest = append(rest, one)
		}
	}
	messages, p.until = rest, rest[0].until
}

// listCount tells how many lines there is room for.
func (p *pen) listCount(it *item) int32 {
	most := int32(it.shown)
	if most < 1 {
		most = 5
	}
	if it.style == "fit" || it.kind == "messages" {
		all, _, _ := p.entries(it)
		return min(most, int32(max(1, len(all))))
	}
	return most
}

func (p *pen) list(it *item, r rect, text, active, track uint32) {
	all, empty, click := p.entries(it)
	font, muted := p.font(it, 1), blend(p.under(it), text, 165)
	less := *it
	if less.labelSize < 1 {
		less.labelSize = max(6, p.conf.fontSize*85/100)
	}
	less.fontSize = less.labelSize
	small, smallHigh, high := p.font(&less, 1), p.lineHeight(&less), p.lineHeight(it)
	if len(all) == 0 {
		p.spot(it, r, spot{})
		if click != nil {
			p.spots[len(p.spots)-1].act = func(int) { click() }
		}
		p.c.text(r, empty, small, muted, textCentre)
		return
	}
	row, gap := p.listLine(it), scaled(4)
	if it.gap > 0 {
		gap = scaled(it.gap)
	}
	radius := float64(min(scaled(12), (row-gap)/2))
	if it.round >= 0 {
		radius = float64(min(scaled(it.round), (row-gap)/2))
	}
	count := max(1, int((r.height()+gap)/row))
	from := min(max(p.panel.scrolls[it.name], 0), max(0, len(all)-count))
	if p.panel.scrolls == nil {
		p.panel.scrolls = map[string]int{}
	}
	p.panel.scrolls[it.name] = from
	cards := it.kind == "notifications" || it.kind == "messages"
	signs, signSize := p.signs(it, 1.4)
	pad := scaled(12)
	p.spot(it, r, spot{}) // for the wheel
	for i := 0; i < count && from+i < len(all); i++ {
		one := all[from+i]
		at := rect{r.left, r.top + row*int32(i), r.right, min(r.bottom, r.top+row*int32(i+1)-gap)}
		if at.empty() {
			return
		}
		hot := at.has(p.panel.mouse.x, p.panel.mouse.y)
		under := p.under(it)
		if cards {
			under = track
		}
		if hot && one.act != nil {
			under = blend(under, text, 20)
		}
		if cards || hot && one.act != nil {
			p.c.curve(at, radius, under)
		}
		if one.act != nil {
			p.spot(it, at, spot{act: func(which int) {
				if which == rightButton && one.press != nil && one.quiet {
					one.press()
				} else if which == leftButton {
					one.act()
				}
			}})
		}
		_, y := at.middle()
		mark := text
		if one.on {
			mark = active
		}
		icon := rect{at.left + pad, y - signSize/2, at.left + pad + signSize, y - signSize/2 + signSize}
		if picture := shelvedIf(one.picture, signSize); picture != nil {
			p.c.picture(picture, icon, 0)
		} else if sign, _ := glyph(one.icon); sign != "" {
			p.c.text(rect{icon.left - scaled(4), at.top, icon.right + scaled(4), at.bottom}, sign, signs, mark, textCentre)
		}
		words := rect{icon.right + pad, at.top, at.right - pad, at.bottom}
		if one.button != "" {
			size := min(scaled(30), at.height())
			button := rect{at.right - pad/2 - size, y - size/2, at.right - pad/2, y - size/2 + size}
			words.right = button.left - scaled(6)
			if !one.quiet || hot {
				over := button.has(p.panel.mouse.x, p.panel.mouse.y)
				colour := text
				if one.on {
					p.c.curve(button, float64(size)/2, active)
					colour = p.panel.back()
				} else if over {
					p.c.curve(button, float64(size)/2, blend(under, text, 40))
				}
				sign, _ := glyph(one.button)
				font, _ := p.signs(&less, 1.2)
				p.c.text(button, sign, font, colour, textCentre)
			}
			if one.press != nil {
				p.spot(it, button, spot{act: func(which int) {
					if which == leftButton {
						one.press()
					}
				}})
			}
		}
		// The head, the title, and as much of the rest as there is room for.
		all := high
		if one.head != "" {
			all += smallHigh
		}
		var rest []string
		if one.more != "" {
			rest = p.wrap(one.more, small, words.width(), int(max(1, (at.height()-all-scaled(8))/max(1, smallHigh))))
			all += smallHigh * int32(len(rest))
		}
		top := y - all/2
		put := func(text string, font uintptr, colour uint32, high int32) {
			p.c.text(rect{words.left, top, words.right, top + high}, text, font, colour, textLeft)
			top += high
		}
		if one.head != "" {
			put(one.head, small, muted, smallHigh)
		}
		put(one.title, font, mark, high)
		for _, line := range rest {
			put(line, small, muted, smallHigh)
		}
	}
	if len(all) > count { // how far down this is
		size := max(scaled(16), r.height()*int32(count)/int32(len(all)))
		top := r.top + (r.height()-size)*int32(from)/int32(len(all)-count)
		p.c.curve(rect{r.right - scaled(3), top, r.right, top + size}, float64(scaled(3))/2, blend(p.under(it), text, 90))
	}
}

func shelvedIf(name string, size int32) *image {
	if name == "" || pretend.on {
		return nil
	}
	return shelved(name, size)
}

// wrap divides a text over a few lines.
func (p *pen) wrap(text string, font uintptr, room int32, most int) (lines []string) {
	now := ""
	words := strings.Fields(text)
	for i, word := range words {
		next := strings.TrimSpace(now + " " + word)
		if now == "" || p.c.width(next, font) <= room {
			now = next
			continue
		}
		if len(lines) == most-1 { // the last one gets all of it, and is cut off
			return append(lines, now+" "+strings.Join(words[i:], " "))
		}
		lines, now = append(lines, now), word
	}
	return append(lines, now)
}
