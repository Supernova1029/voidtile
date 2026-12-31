package main

import (
	_ "embed"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

// voidtile has parts of its own for what Windows shows around the programs: the
// Start menu, Alt+Tab, the volume, quick settings, notifications and the power
// menu. How they look is written down in shell.conf. Nothing of Windows is
// changed for that: its parts just don't come up while this program runs.

//go:embed shell.conf
var shellText string

var partNames = []string{"start", "switcher", "volume", "quick", "notifications", "power"}

// setReplace reads: replace = start, switcher
func (c *config) setReplace(value string) error {
	if value == "all" {
		c.replace = partNames
		return nil
	}
	return listOf(func(c *config, l []string) { c.replace = l }, partNames...)(c, value)
}

// replaced is how the settings window shows that.
func (c *config) replaced() string {
	switch len(c.replace) {
	case 0:
		return "none"
	case len(partNames):
		return "all"
	}
	return strings.Join(c.replace, ", ")
}

// openPanel is called where a panel stands in the settings.
func (c *config) openPanel(name string) {
	if c.panels[name] == nil {
		c.panels[name] = newPanelConf(name)
		c.panels[name].part = c.part
	}
}

// setPanel changes a panel. One of ours keeps its rows, until the user writes
// down others: then nothing is left of it but what the user said.
func (c *config) setPanel(name, setting, value string, set func(*panelConf, string) error) error {
	p := c.panels[name]
	if p.part != "" && c.part == "" {
		if setting == "row" || setting == "tab" {
			fresh := newPanelConf(name)
			for _, again := range p.changes {
				again(fresh)
			}
			c.panels[name], p = fresh, fresh
		} else {
			p.changes = append(p.changes, func(p *panelConf) { set(p, value) })
		}
	}
	return set(p, value)
}

// joinParts is for when everything has been read.
func (c *config) joinParts() {
	for _, b := range c.own {
		if contains(c.replace, b.part) {
			c.binds = append(c.binds, b)
		}
	}
	c.own = nil
	volume, message := false, false // the user has one for that
	for _, p := range c.panels {
		volume = volume || p.part == "" && p.volume
		message = message || p.part == "" && p.message
	}
	for _, p := range c.panels {
		if p.part != "" {
			p.volume = p.volume && !volume && contains(c.replace, p.part)
			p.message = p.message && !message && contains(c.replace, p.part)
		}
	}
}

// startMenu opens ours, or that of Windows.
func (p *program) startMenu(which string) {
	if which == "" && contains(p.config.replace, "start") {
		theShell.toggle("start")
	} else if pretend.on {
		did("startmenu")
	} else {
		pressAll(input{kind: 1, key: 0x5B, extra: notForUs}, input{kind: 1, key: 0x5B, flags: 2, extra: notForUs})
	}
}

const notForUs = 0x666F6375 // marks a key that we pressed for Windows

// The pop-ups of Windows. When one comes, we hide it, read what it says and
// show that in our own way. If we can't, it comes back.
var popups struct {
	sync.Mutex
	known  map[uint32]int64 // with the time, because one can take the place of another
	ready  atomic.Bool      // the ones from before are known, and Windows lets us
	window atomic.Uint64
}

// takesPopups reports whether we show the notifications.
func (c *config) takesPopups() bool {
	if !contains(c.replace, "notifications") || !contains(c.messages, "notifications") {
		return false
	}
	for _, p := range c.panels {
		if p.message {
			return true
		}
	}
	return false
}

// prime learns what is there already, so that only new ones come up.
func (p *program) prime() {
	if pretend.on || p.manager.only != "" || !p.config.takesPopups() || popups.ready.Load() {
		return
	}
	withObjects(func() {
		if _, allowed := newNotices(); allowed {
			popups.ready.Store(true)
		}
	})
}

// newNotices gives those that weren't there before, the oldest first.
func newNotices() (fresh []notice, allowed bool) {
	popups.Lock()
	defer popups.Unlock()
	next := map[uint32]int64{}
	allowed = withNotices(func(keeper object) {
		var work object
		ask(keeper, 10, 1, ptr(&work))
		everyOne(await(work), func(one object) {
			var id uint32
			var when int64
			ask(one, 8, ptr(&id))
			ask(one, 9, ptr(&when))
			next[id] = when
			if before, known := popups.known[id]; (!known || before != when) && popups.known != nil {
				fresh = append(fresh, readNotice(one))
			}
		})
	})
	if allowed {
		popups.known = next
	}
	return fresh, allowed
}

// isPopup tells the window in which Windows shows a notification. Its title
// depends on the language, so this goes by the program and the place: the
// notification center is as high as the screen, and jump lists aren't at the
// edge.
func isPopup(window uintptr) bool {
	if classOf(window) != "Windows.UI.Core.CoreWindow" || !strings.EqualFold(programOf(processOf(window)), "ShellExperienceHost.exe") {
		return false
	}
	if textOf(window) == "New notification" {
		return true
	}
	r, full := outerRect(window), aboutMonitor(primaryMonitor()).full
	return r.right == full.right && r.width() > full.width()/8 && r.width() < full.width()/2 && r.height() > 20 && r.height() < full.height()*3/4
}

// popup is called when a window of Windows itself comes up.
func (p *program) popup(window uintptr) {
	if p.manager.only != "" || !popups.ready.Load() || !p.config.takesPopups() || theShell.below || !isPopup(window) {
		return
	}
	call(pShowWindowAsync, window, swHide)
	if popups.window.Swap(uint64(window)) != 0 {
		return // it is being read
	}
	withObjects(func() {
		defer popups.window.Store(0)
		for try := 0; try < 12; try++ {
			fresh, allowed := newNotices()
			if !allowed {
				popups.ready.Store(false)
				break
			}
			if len(fresh) > 0 {
				var list []said
				for _, one := range fresh {
					one := one
					list = append(list, said{kind: "notifications", icon: "bell", head: one.app, title: one.title, more: one.text, note: &one})
				}
				sayLater(list...)
				theNotices.again()
				return
			}
			time.Sleep(80 * time.Millisecond)
		}
		if !hiddenBySystem(window) { // so the user still sees it
			call(pShowWindowAsync, window, swShowNoFocus)
		}
	})
}
