package main

import (
	"fmt"
	"strings"
)

// option is one line in the settings window. A slider has low and high, the
// others have choices.
type option struct {
	label, section, name string
	low, high            int
	unit                 string
	choices, values      []string
	now                  func(c *config) string
	set                  func(value string) // for what isn't in the settings file
	live                 bool               // it follows while the user drags
}

func number(n int32) string { return fmt.Sprint(n) }

var options = []option{
	{label: "Layout", section: "general", name: "layout", choices: []string{"Like Hyprland", "The one in use grows"}, values: []string{"dwindle", "follow"}, now: func(c *config) string { return c.layout }},
	{label: "Size of the one that grows", section: "follow", name: "size", low: 30, high: 90, unit: "%", now: func(c *config) string { return fmt.Sprintf("%.0f", c.share*100) }},
	{label: "Wait before it grows", section: "follow", name: "delay", high: 1000, unit: " ms", now: func(c *config) string { return fmt.Sprint(c.delay) }},
	{label: "Gaps between windows", section: "general", name: "gaps_in", high: 60, now: func(c *config) string { return number(c.gapsIn) }},
	{label: "Gaps at the edge", section: "general", name: "gaps_out", high: 80, now: func(c *config) string { return number(c.gapsOut) }},
	{label: "Use a window when", section: "general", name: "follow_mouse", choices: []string{"Clicked", "The mouse is over it"}, values: []string{"false", "true"}, now: func(c *config) string { return fmt.Sprint(c.followMouse) }},
	{label: "Coloured border", section: "general", name: "border", choices: []string{"On", "Off"}, values: []string{"true", "false"}, now: func(c *config) string { return fmt.Sprint(c.border) }},
	{label: "Animations", section: "animations", name: "enabled", choices: []string{"On", "Off"}, values: []string{"true", "false"}, now: func(c *config) string { return fmt.Sprint(c.motion) }},
	{label: "Desktop icons", section: "general", name: "desktop_icons", choices: []string{"Hidden", "Shown"}, values: []string{"false", "true"}, now: func(c *config) string { return fmt.Sprint(c.icons) }},
	{label: "Start, Alt+Tab and the like", section: "general", name: "replace", choices: []string{"Ours", "Windows"}, values: []string{"all", "none"}, now: func(c *config) string { return c.replaced() }},
	{label: "Terminal of Win+T", section: "general", name: "terminal", choices: []string{"PowerShell", "Command Prompt"}, values: []string{"powershell", "cmd"}, now: func(c *config) string { return c.terminal }},
	{label: "Taskbar", section: "bar", name: "mode", choices: []string{"Ours", "Windows", "None"}, values: []string{"own", "windows", "none"}, now: func(c *config) string { return c.bar }},
	{label: "Place of our bar", section: "bar", name: "position", choices: []string{"Bottom", "Top", "Left", "Right"}, values: []string{"bottom", "top", "left", "right"}, now: func(c *config) string { return c.position }},
	{label: "Thickness of our bar", section: "bar", name: "size", low: 24, high: 80, now: func(c *config) string { return number(c.size) }},
}

// settingsWindow only exists while it is open.
type settingsWindow struct {
	path   string
	config *config
	window uintptr
	font   uintptr
	bold   uintptr
	drag   int // the slider being moved, or -1
}

var theSettings *settingsWindow

const (
	settingsWidth  = 560
	settingsRow    = 38
	settingsTop    = 190
	settingsMargin = 24
)

func openSettings(path string, c *config) {
	if theSettings != nil {
		activate(theSettings.window)
		return
	}
	s := &settingsWindow{path: path, config: c, drag: -1}
	theSettings = s
	s.font, s.bold = newFont("Segoe UI", 10, 400), newFont("Segoe UI", 10, 600)
	wide, high := scaled(settingsWidth+16), scaled(int32(settingsTop+settingsRow*len(options)+70))
	work := aboutMonitor(primaryMonitor()).work
	x, y := work.middle()
	s.window = newWindow("voidtile.settings", "voidtile settings", func(window uintptr, id uint32, w, l uintptr) uintptr {
		if theSettings == nil {
			return otherwise(window, id, w, l)
		}
		return theSettings.handle(window, id, w, l)
	}, wsCaption|wsSysMenu, exTop, rect{x - wide/2, y - high/2, x + wide/2, y + high/2})
	setAttribute(s.window, 20, 1) // a dark title
	call(pShowWindow, s.window, 1)
	activate(s.window)
}

func (s *settingsWindow) handle(window uintptr, id uint32, w, l uintptr) uintptr {
	x, y := int32(int16(l)), int32(int16(l>>16))
	switch id {
	case wmPaint:
		s.paint()
		return 0
	case wmEraseBkgnd:
		return 1
	case wmLeftDown:
		s.press(x, y)
		return 0
	case wmMouseMove:
		if s.drag >= 0 {
			s.slide(x)
		}
		return 0
	case wmLeftUp:
		if s.drag >= 0 {
			o := options[s.drag]
			s.drag = -1
			call(pReleaseCapture)
			s.store(o, o.now(s.config))
		}
		return 0
	case wmCapture:
		s.drag = -1
		return 0
	case wmDestroy:
		call(pDeleteObject, s.font)
		call(pDeleteObject, s.bold)
		theSettings = nil
		return 0
	}
	return otherwise(window, id, w, l)
}

func (s *settingsWindow) update(c *config) {
	if s.drag < 0 {
		s.config = c
		call(pInvalidateRect, s.window, 0, 0)
	}
}

// control gives the place of the slider or the choices in a line.
func (s *settingsWindow) control(i int) rect {
	top := scaled(int32(settingsTop + settingsRow*i))
	return rect{scaled(230), top + scaled(7), scaled(settingsWidth - settingsMargin), top + scaled(settingsRow-7)}
}

func track(r rect) rect { return rect{r.left, r.top, r.right - scaled(64), r.bottom} }

func (s *settingsWindow) press(x, y int32) {
	for i, o := range options {
		r := s.control(i)
		if y < r.top || y >= r.bottom || x < r.left-scaled(8) || x >= r.right {
			continue
		}
		if o.choices == nil {
			s.drag = i
			call(pSetCapture, s.window)
			s.slide(x)
			return
		}
		one := (x - r.left) * int32(len(o.choices)) / r.width()
		one = min(max(one, 0), int32(len(o.choices)-1))
		s.try(o, o.values[one])
		s.store(o, o.values[one])
		return
	}
}

func (s *settingsWindow) slide(x int32) {
	o, r := options[s.drag], track(s.control(s.drag))
	part := float64(x-r.left) / float64(r.width())
	s.try(o, fmt.Sprint(o.low+int(min(1, max(0, part))*float64(o.high-o.low)+0.5)))
}

// try shows a value in the window, without saving it.
func (s *settingsWindow) try(o option, value string) {
	copied := *s.config
	settings[o.section+":"+o.name](&copied, value)
	s.config = &copied
	call(pInvalidateRect, s.window, 0, 0)
}

// store writes one value to the file. The program notices and applies it.
func (s *settingsWindow) store(o option, value string) {
	if err := storeOption(s.path, o, value); err != nil {
		tell("The settings couldn't be saved.\n\n" + err.Error())
	}
}

func (s *settingsWindow) paint() {
	c := startPaint(s.window)
	defer c.finish()
	conf := s.config
	c.fill(c.area, conf.back)
	s.preview(c, rect{scaled(settingsMargin), scaled(20), scaled(settingsWidth - settingsMargin), scaled(settingsTop - 16)})

	for i, o := range options {
		r := s.control(i)
		c.text(rect{scaled(settingsMargin), r.top, r.left - scaled(8), r.bottom}, o.label, s.font, conf.text, textLeft)
		value := o.now(conf)
		if o.choices == nil {
			t := track(r)
			_, y := t.middle()
			var n int
			fmt.Sscan(value, &n)
			x := t.left + int32(float64(t.width())*float64(n-o.low)/float64(o.high-o.low))
			x = min(max(x, t.left), t.right)
			c.round(rect{t.left, y - scaled(2), t.right, y + scaled(2)}, scaled(4), conf.barOff)
			c.round(rect{t.left, y - scaled(2), x, y + scaled(2)}, scaled(4), conf.active)
			c.round(rect{x - scaled(8), y - scaled(8), x + scaled(8), y + scaled(8)}, scaled(16), conf.text)
			c.text(rect{t.right, r.top, r.right, r.bottom}, value+o.unit, s.bold, conf.text, textRight)
			continue
		}
		for j, choice := range o.choices {
			edges := split(r.left, r.right, scaled(4), len(o.choices), j)
			back := conf.barOff
			if value == o.values[j] {
				back = conf.barOn
			}
			one := rect{edges[0], r.top, edges[1], r.bottom}
			c.round(one, scaled(8), back)
			c.text(one, choice, s.font, conf.text, textCentre)
		}
	}
	foot := scaled(int32(settingsTop + settingsRow*len(options)))
	c.text(rect{scaled(settingsMargin), foot, scaled(settingsWidth - settingsMargin), foot + scaled(28)},
		"Colours, shortcuts and everything else are in voidtile.conf.", s.font, conf.text, textLeft)
}

// preview draws a small screen with the settings as they are now.
func (s *settingsWindow) preview(c *canvas, room rect) {
	conf := s.config
	x, _ := room.middle()
	wide := room.height() * 16 / 9
	screen := rect{x - wide/2, room.top, x + wide/2, room.bottom}
	c.round(screen, scaled(6), conf.passive)
	inside := screen.shrink(scaled(2))
	c.fill(inside, conf.barOff)
	small := func(n int32) int32 { return (scaled(n) + 5) / 6 } // about the scale of the picture
	if conf.bar == "own" || conf.bar == "windows" {
		strip, size := inside, max(small(conf.size), 3)
		position := conf.position
		if conf.bar == "windows" {
			position, size = "bottom", small(48)
		}
		switch position {
		case "left":
			strip.right = strip.left + size
			inside.left = strip.right
		case "right":
			strip.left = strip.right - size
			inside.right = strip.left
		case "top":
			strip.bottom = strip.top + size
			inside.top = strip.bottom
		default:
			strip.top = strip.bottom - size
			inside.bottom = strip.top
		}
		c.fill(strip, conf.back)
	}
	area, gap := inside.shrink(small(conf.gapsOut)), small(conf.gapsIn)
	list := arrange(area, 3, 0, false, conf.share, gap, conf.column)
	if conf.layout == "dwindle" {
		var root, at *node
		for range list {
			t := &tile{}
			root = root.split(at, t, false)
			root.turn(area, gap)
			at = root.find(t)
		}
		root.place(area, gap)
		for i, leaf := range root.leaves() {
			list[i] = leaf.box
		}
	}
	for i, r := range list {
		edge, back := conf.passive, conf.back
		if i == 0 {
			edge, back = conf.active, conf.barOn
		}
		if conf.border {
			c.round(r, scaled(4), edge)
			r = r.shrink(max(1, scaled(1)))
		}
		c.round(r, scaled(4), back)
	}
}

func tell(text string) {
	go func() {
		message, title := wide(strings.TrimSpace(text)), wide("voidtile")
		call(pMessageBox, 0, message, title, 0x40000|0x40)
	}()
}
