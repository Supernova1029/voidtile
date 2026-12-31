package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"time"
	"unsafe"
)

// A new window gets its place before anybody can see it. Programs make their
// window first and show it a moment later, when they are ready. In between we
// work out where it will be, and put it there.

// expected is a window that isn't on the screen yet.
type expected struct {
	before placement // as the program made it
	at     rect
	sent   rect // where we put it, on the outside
	since  time.Time
}

// habit is what we learned about the windows of a program, so that we don't
// have to ask the next one.
type habit struct {
	least point
	edge  rect // how far its invisible edge goes, on each side
	known bool // the edge
}

func habitOf(exe string, window uintptr) string { return exe + "|" + classOf(window) }

// shaped tells the windows of programs by what they look like, also if they
// can't be seen.
func shaped(window uintptr) bool {
	style := uint32(call(pGetWindowLongPtr, window, num(-16)))
	extra := uint32(call(pGetWindowLongPtr, window, num(-20)))
	if style&wsChild != 0 || style&wsThick == 0 || extra&(exTool|exNoActivate) != 0 || extra&exTop != 0 {
		return false
	}
	if call(pGetWindow, window, 4) != 0 && extra&exAppWindow == 0 {
		return false // it belongs to another window
	}
	return processOf(window) != ourProcess
}

// expect is called when a window was made. It may never be shown: many programs
// have some that nobody sees. For those it changes nothing.
func (m *manager) expect(window uintptr) {
	if !m.ready || m.paused || m.dragging || m.slide != nil || m.skip[window] || m.find(window) != nil || m.expected[window] != nil {
		return
	}
	style := uint32(call(pGetWindowLongPtr, window, num(-16)))
	if style&wsCaption != wsCaption || style&0x20000000 != 0 || !shaped(window) || ofWindows(window) { // or it starts minimized
		return
	}
	if isTrue(pIsWindowVisible, window) && !hiddenBySystem(window) {
		return // too late
	}
	title := textOf(window)
	if m.only != "" && (len(title) < len(m.only) || title[:len(m.only)] != m.only) {
		return
	}
	process := processOf(window)
	exe := programIn(window, process)
	if m.config.treat(exe, title) != "" {
		return
	}
	workspace := m.workspace
	if m.special != 0 {
		workspace = m.special
	}
	if home := m.home(exe, title); home != 0 && home != workspace {
		return
	}
	if front := m.find(inFront()); front != nil && (front.whole || front.big || front.full()) {
		return // it covers the rest
	}
	known := m.habits[habitOf(exe, window)]
	t := &tile{window: window, process: process, exe: exe, title: title, workspace: workspace, monitor: monitorOf(window), used: m.uses + 1, least: known.least}
	if t.least == (point{}) { // it is too busy now to be asked
		t.least = point{scaled(m.config.leastWide), scaled(m.config.leastHigh)}
	}
	slot := m.guess(t)
	if slot.empty() {
		return
	}
	if style&0x01000000 != 0 {
		m.awaited[window] = true
		awaited.Store(window, rect{}) // maximized, so it can't be moved before it shows
		return
	}
	if how := m.config.moveOf("windowsIn"); how.ms > 0 {
		slot = how.start(slot)
	}
	one := &expected{since: time.Now(), at: outerRect(window)}
	one.before.Size = uint32(unsafe.Sizeof(one.before))
	call(pGetWindowPlacement, window, ptr(&one.before))
	one.before.Show = 1
	edge := known.edge
	if !known.known {
		edge = rect{scaled(7), 0, scaled(7), scaled(7)} // as Windows makes it
	}
	one.sent = rect{slot.left - edge.left, slot.top - edge.top, slot.right + edge.right, slot.bottom + edge.bottom}
	if m.expected == nil {
		m.expected = map[uintptr]*expected{}
	}
	m.expected[window], m.awaited[window] = one, true
	m.gave(t, one.sent)
	awaited.Store(window, one.sent)
	call(pSetWindowPos, window, 0, num(one.sent.left), num(one.sent.top), num(one.sent.width()), num(one.sent.height()), posNoOrder|posNoActivate|posAsync)
}

// guess gives the place that a window would get if it came now. Nothing changes.
func (m *manager) guess(t *tile) rect {
	key := screenKey{t.monitor, t.workspace}
	all := m.sharing(key, t.window)
	area := m.areaFor(key, len(all)+1)
	if area.empty() {
		return rect{}
	}
	tree, tried, near, screen := m.trees[key], m.tried[key], m.near[key], *m.screen(t.monitor, t.workspace)
	m.trees[key] = tree.copy(nil)
	defer func() {
		m.trees[key], m.tried[key], m.near[key], *m.screen(t.monitor, t.workspace) = tree, tried, near, screen
	}()
	m.screen(t.monitor, t.workspace).focus = t.window
	return m.slots(append(all[:len(all):len(all)], t), area, key)[t]
}

// sharing lists the windows of a screen that want a place there.
func (m *manager) sharing(key screenKey, front uintptr) (all []*tile) {
	for _, t := range m.tiles {
		if t.monitor == key.monitor && t.workspace == key.workspace && m.takesPart(t, front) {
			all = append(all, t)
		}
	}
	return all
}

// areaFor gives the part of a screen that so many windows share.
func (m *manager) areaFor(key screenKey, count int) rect {
	work := aboutMonitor(key.monitor).work
	if m.only != "" { // tests don't take room from the real screen
		work = m.config.leaves(aboutMonitor(key.monitor).full, work)
	}
	edge := m.config.gapsOut
	if key.workspace >= firstSpecial {
		edge = m.config.gapsSpecial
	} else if count == 1 && m.config.gapsAlone >= 0 {
		edge = m.config.gapsAlone
	}
	return work.shrink(scaled(edge))
}

// origin gives what a window was like before we put it somewhere, now that
// it is on the screen.
func (m *manager) origin(window uintptr) (placement, rect, bool) {
	one := m.expected[window]
	if one == nil {
		return placement{}, rect{}, false
	}
	delete(m.expected, window)
	if outerRect(window) != one.sent {
		return placement{}, rect{}, false // it has chosen another place since
	}
	return one.before, one.at, true
}

// natural gives a window a size of its own, for when it is no longer tiled. What
// it had can be nonsense: some programs begin as a strip, and only then think of
// their size. Others begin with the size of their last window, and that was a
// place of ours. And one that hangs over the edge of the screen moves inside. No
// others are changed.
func (m *manager) natural(t *tile, before *placement, at *rect) {
	if before.Show != 1 || t.floating {
		return
	}
	odd := at.width() < scaled(m.config.leastWide) || at.height() < scaled(m.config.leastHigh)
	name := habitOf(t.exe, t.window)
	for _, one := range m.given[name] {
		odd = odd || one == *at
	}
	screen := aboutMonitor(monitorOf(t.window))
	work := screen.work
	if strings.HasSuffix(name, "|CabinetWClass") {
		// Folders may remember a place from long ago.
		odd = odd || at.width() < work.width()/2 || at.height() < work.height()/2
	}
	if odd {
		wide, high := work.width()*7/10, work.height()*3/4
		x := work.left + (work.width()-wide)/2 + scaled(24)*int32(m.odd%4)
		y := work.top + (work.height()-high)/2 + scaled(24)*int32(m.odd%4)
		m.odd++
		*at = rect{x, y, x + wide, y + high}
	} else {
		inside := at.within(work.shrink(-scaled(8))) // with the invisible edges
		if inside == *at {
			return
		}
		*at = inside
	}
	// These count from where the taskbar of Windows ends.
	left, top := work.left-screen.full.left, work.top-screen.full.top
	before.Normal = [4]int32{at.left - left, at.top - top, at.right - left, at.bottom - top}
}

// within moves it into an area, and makes it smaller only if it has to.
func (r rect) within(area rect) rect {
	wide, high := min(r.width(), area.width()), min(r.height(), area.height())
	x := max(area.left, min(r.left, area.right-wide))
	y := max(area.top, min(r.top, area.bottom-high))
	return rect{x, y, x + wide, y + high}
}

// The places are kept for the next time, because programs keep them too.
func givenFile() string {
	return filepath.Join(filepath.Dir(stateFile()), filepath.Base(stateFile())+".places")
}

func (m *manager) readGiven() {
	var all map[string][][4]int32
	if raw, err := os.ReadFile(givenFile()); err != nil || json.Unmarshal(raw, &all) != nil {
		return
	}
	for name, list := range all {
		for _, r := range list {
			m.given[name] = append(m.given[name], rect{r[0], r[1], r[2], r[3]})
		}
	}
}

func (m *manager) keepGiven() {
	all := map[string][][4]int32{}
	for name, list := range m.given {
		for _, r := range list {
			all[name] = append(all[name], [4]int32{r.left, r.top, r.right, r.bottom})
		}
	}
	if raw, err := json.Marshal(all); err == nil {
		os.WriteFile(givenFile(), raw, 0o644)
	}
}

// gave writes down where we put the windows of a program.
func (m *manager) gave(t *tile, place rect) {
	name := habitOf(t.exe, t.window)
	list := m.given[name]
	if i := slices.Index(list, place); i >= 0 {
		list = slices.Delete(list, i, i+1) // the latest ones are at the end
	}
	if len(list) > 30 {
		list = list[1:]
	}
	m.given[name] = append(list, place)
}

// learn remembers what the windows of a program are like.
func (m *manager) learn(t *tile) {
	if m.habits == nil {
		m.habits = map[string]habit{}
	}
	one := habit{least: t.least}
	if outer, seen := outerRect(t.window), seenRect(t.window); outer != seen {
		one.edge, one.known = rect{seen.left - outer.left, seen.top - outer.top, outer.right - seen.right, outer.bottom - seen.bottom}, true
	}
	if e := one.edge; e.left < 0 || e.top < 0 || e.right < 0 || e.bottom < 0 || max(e.left, e.top, e.right, e.bottom) > scaled(40) {
		one.edge, one.known = rect{}, false // measured at different moments
	}
	m.habits[habitOf(t.exe, t.window)] = one
}
