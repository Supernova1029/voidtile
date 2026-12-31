package main

import (
	"fmt"
	"os"
	"sort"
	"strconv"
	"strings"
	"syscall"
	"time"
	"unsafe"
)

// tile is a window that we look after.
type tile struct {
	window   uintptr
	process  uint32
	exe      string
	title    string
	icon     uintptr
	monitor  uintptr
	before   placement
	slot     rect // where we put it, empty if nowhere
	floating bool
	colour   uint32 // of the border we gave it, if known
	known    bool

	workspace int
	used      int       // higher: used more recently
	waiting   bool      // minimized by us, because there is no room
	least     point     // the smallest size it can have, zero if not known yet
	big       bool      // maximized by the user, and not just opened like that
	asked     time.Time // when that was changed with the shortcut
	wish      uintptr   // how we last asked it to be shown, and when
	wished    time.Time
	coming    int // how often it was still minimized or maximized
	glide     glide
	sent      rect // where we last sent it
	sentAt    time.Time
	lastSeen  rect      // by settle
	busy      int       // how often it didn't answer
	wasFull   bool      // it filled the screen when we last looked
	misses    int       // how often it wasn't where we put it
	fixed     bool      // we can't hide it, so it is in every workspace
	stays     int       // how often it was still there when it should be hidden
	fresh     bool      // it was opened just now, and has no place yet
	whole     bool      // we let it fill the screen
	from      rect      // where it was before that
	pinned    bool      // over all others, in every workspace
	loose     time.Time // when that ended, which takes a moment
	byPin     bool      // it only floats because of that
	tint      tint      // its border is changing
	slow      bool      // it was late
	tinted    uint32    // the colour it has just now
	trim      trim      // what makes its corners rounder
}

// screenState is what we remember for each monitor in each workspace.
type screenState struct {
	focus uintptr // the last window in use there
	atEnd bool    // the big window is on the right (or at the bottom)
}

type screenKey struct {
	monitor   uintptr
	workspace int
}

type manager struct {
	config  *config
	tiles   []*tile
	screens map[screenKey]*screenState
	trees   map[screenKey]*node      // for the dwindle layout
	tried   map[screenKey]string     // what better looked at last
	veils   map[uintptr]*veil        // new windows that nobody can see yet
	given   map[string][]rect        // where we put windows, for each program
	odd     int                      // how many got a size from us
	awaited map[uintptr]bool         // new windows that the watcher takes care of
	veiling func()                   // to look at them soon
	near    map[screenKey][2]uintptr // the newest window, and the one it was opened from
	skip    map[uintptr]bool         // windows that Windows won't let us move
	// Where windows were at first. A window that hides for a while, as on
	// another virtual desktop, leaves the list of tiles but not this one.
	first      map[uintptr]savedWindow
	workspace  int                  // the one on the screen
	special    int                  // the one that lies over it, or 0
	specials   []string             // their names, the first is number 101
	called     map[string]time.Time // when the programs of one were started
	lived      bool                 // a window of the special one had the focus
	behind     uintptr              // the dark window under the special one
	backdrop   backdrop
	slide      *slider // workspaces are changing just now
	ready      bool    // windows that come now are new
	open       func(string)
	settleSoon func()
	refused    []string // moves that Windows didn't allow
	moving     func()   // called when windows start to glide
	live       bool     // the user is resizing, so no gliding
	expected   map[uintptr]*expected
	habits     map[string]habit
	held       *held
	pending    int       // how often settle still has to look
	switched   time.Time // when that changed
	uses       int       // counts how often a window got the focus
	share      float64   // changed with the resize shortcut or the mouse
	room       [4]int32  // that the taskbar left for windows
	paused     bool
	dragging   bool
	hidden     bool // we hid the taskbar
	taskbar    uint32
	noIcons    bool   // we hid the shortcuts on the wallpaper
	only       string // in tests: leave all windows alone except these
	changed    func() // called when the list of windows or the focus changed
}

func newManager(c *config) *manager {
	return &manager{config: c, workspace: 1, share: c.share, screens: map[screenKey]*screenState{}, trees: map[screenKey]*node{}, tried: map[screenKey]string{}, near: map[screenKey][2]uintptr{}, veils: map[uintptr]*veil{}, awaited: map[uintptr]bool{}, given: map[string][]rect{}, veiling: func() {}, first: map[uintptr]savedWindow{}, skip: map[uintptr]bool{}, only: os.Getenv("VOIDTILE_ONLY"), changed: func() {}, moving: func() {}, open: func(string) {}, settleSoon: func() {}, called: map[string]time.Time{}}
}

func (m *manager) find(window uintptr) *tile {
	for _, t := range m.tiles {
		if t.window == window {
			return t
		}
	}
	return nil
}

func (m *manager) screen(monitor uintptr, workspace int) *screenState {
	key := screenKey{monitor, workspace}
	s := m.screens[key]
	if s == nil {
		s = &screenState{}
		m.screens[key] = s
	}
	return s
}

var ourProcess = uint32(os.Getpid())

// wanted tells normal program windows from menus, tooltips, pop-ups, parts of
// Windows itself and the like.
func (m *manager) wanted(window uintptr) bool {
	return !m.skip[window] && m.program(window)
}

// program is that without what the settings say.
func (m *manager) program(window uintptr) bool {
	if !isTrue(pIsWindowVisible, window) || hiddenBySystem(window) {
		return false
	}
	if !shaped(window) {
		return false
	}
	title := textOf(window)
	if title == "" || m.only != "" && !strings.HasPrefix(title, m.only) {
		return false
	}
	return !ofWindows(window)
}

// ofWindows tells the desktop, the taskbar, the Start menu, Alt+Tab and the
// like. Some of them cover the whole screen.
func ofWindows(window uintptr) bool {
	switch classOf(window) {
	case "Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Windows.UI.Core.CoreWindow", "XamlExplorerHostIslandWindow", "MultitaskingViewFrame", "ForegroundStaging":
		return true
	}
	return false
}

// game tells programs that fill the whole screen. They look different from
// normal windows, but belong to a workspace just the same.
func (m *manager) game(window uintptr) bool {
	if m.skip[window] || !isTrue(pIsWindowVisible, window) || hiddenBySystem(window) || !fullScreen(window) {
		return false
	}
	extra := uint32(call(pGetWindowLongPtr, window, num(-20)))
	if extra&(exTool|exNoActivate|exThrough) != 0 || call(pGetWindow, window, 4) != 0 && extra&exAppWindow == 0 {
		return false // drawn over the screen by other programs
	}
	title := textOf(window)
	return processOf(window) != ourProcess && title != "" && (m.only == "" || strings.HasPrefix(title, m.only))
}

// full reports whether a window fills the screen by itself, and not because we
// gave it that place. Such a window is never moved.
func (t *tile) full() bool { return fullScreen(t.window) && seenRect(t.window) != t.slot }

// refresh brings the list of windows up to date.
func (m *manager) refresh() {
	var now []uintptr
	collect := func(window uintptr) { now = append(now, window) }
	collecting = collect
	call(pEnumWindows, enumProc, 0)

	exists := map[uintptr]bool{}
	for _, window := range now {
		exists[window] = true
	}
	for window := range m.skip {
		if !exists[window] {
			delete(m.skip, window)
		}
	}
	for window := range m.awaited {
		if !exists[window] {
			delete(m.awaited, window)
			awaited.Delete(window)
		}
	}
	for window := range m.expected {
		if !exists[window] {
			delete(m.expected, window)
		}
	}
	changed := false
	for window := range m.first {
		if !exists[window] {
			delete(m.first, window)
			changed = true
		}
	}
	kept := m.tiles[:0]
	for _, t := range m.tiles {
		// Those in another workspace are hidden, but not gone. And after a switch it takes a moment until they can be seen.
		if exists[t.window] && (!m.on(t) || m.coming(t) || isTrue(pIsWindowVisible, t.window) && !hiddenBySystem(t.window)) {
			kept = append(kept, t)
			continue
		}
		t.trim.drop()
		changed = true
	}
	m.tiles = kept
	// The order is from front to back. New windows join at the end.
	m.uses += len(now)
	for i, window := range now {
		if m.find(window) != nil || !m.wanted(window) && !m.game(window) {
			continue
		}
		t := &tile{window: window, process: processOf(window), title: textOf(window), workspace: m.workspace, used: m.uses - i}
		t.exe = programIn(window, t.process)
		how := m.config.treat(t.exe, t.title)
		if how == "ignore" {
			m.skip[window] = true
			continue
		}
		t.floating, t.fresh = how == "float", m.ready
		if m.special != 0 {
			t.workspace = m.special
		}
		if home := m.home(t.exe, t.title); home != 0 {
			t.workspace = home
		}
		t.icon = iconOf(window)
		if old, known := m.first[window]; known && old.Process == t.process {
			t.before = old.Place
		} else {
			t.before.Size = uint32(unsafe.Sizeof(t.before))
			call(pGetWindowPlacement, window, ptr(&t.before))
			one := savedWindow{Window: uint64(window), Process: t.process, Place: t.before}
			r := outerRect(window)
			if before, at, ours := m.origin(window); ours {
				t.before, r = before, at
			}
			if m.ready {
				m.natural(t, &t.before, &r)
				one.Place = t.before
			}
			if t.before.Show == 1 {
				one.At = [4]int32{r.left, r.top, r.right, r.bottom}
			}
			m.first[window] = one
			m.save() // before it is touched, for the helper
		}
		m.tiles = append(m.tiles, t)
		changed = true
		if !m.on(t) {
			m.away(t, true)
			m.ask(t, swHide)
		}
	}
	m.ready = true
	if changed {
		m.save()
	}
}

var collecting func(uintptr)

var enumProc = syscall.NewCallback(func(window, _ uintptr) uintptr {
	collecting(window)
	return 1
})

func (m *manager) save() {
	s := saved{Process: ourProcess, Hidden: m.hidden, Taskbar: m.taskbar, Room: m.room, Icons: m.noIcons}
	for _, one := range m.first {
		s.Windows = append(s.Windows, one)
	}
	veiled.Range(func(window, _ any) bool { // also those that are about to be shown
		s.Veiled = append(s.Veiled, uint64(window.(uintptr)))
		return true
	})
	s.write()
}

// placed gives the windows of a monitor that have a place there now.
func (m *manager) placed(monitor uintptr, workspace int) []*tile {
	var list []*tile
	for _, t := range m.tiles {
		if t.monitor == monitor && t.workspace == workspace && !t.slot.empty() {
			list = append(list, t)
		}
	}
	return list
}

// coming tells a window of this workspace that hasn't shown itself yet since we
// asked for it. A busy program takes its time.
func (m *manager) coming(t *tile) bool {
	return time.Since(m.switched) < 3*time.Second && m.on(t) && !isTrue(pIsWindowVisible, t.window)
}

// late is that for one that has a place, and doesn't wait for room.
func (m *manager) late(t *tile) bool {
	return m.coming(t) && !t.waiting && !isTrue(pIsIconic, t.window)
}

// takesPart reports whether a window wants a place. A window that the user
// minimized doesn't, and one that waits for room does.
func (m *manager) takesPart(t *tile, front uintptr) bool {
	if !m.on(t) || t.floating || isTrue(pIsIconic, t.window) && !t.waiting {
		return false
	}
	if m.late(t) {
		return true // or it would lose its place, and get another one later
	}
	if t.whole || t.full() {
		t.wasFull = true       // so that settle notices when it stops
		return !t.slot.empty() // its place stays free for when it is done
	}
	return time.Since(t.loose) < 2*time.Second || m.wanted(t.window)
}

// fullScreen reports whether the window in front covers a whole monitor, as
// games and videos do. Then nothing should move.
func fullScreen(front uintptr) bool {
	if front == 0 || isTrue(pIsZoomed, front) || isTrue(pIsIconic, front) || ofWindows(front) {
		return false
	}
	full, r := aboutMonitor(monitorOf(front)).full, seenRect(front)
	return r.left <= full.left && r.top <= full.top && r.right >= full.right && r.bottom >= full.bottom
}

// update looks at all windows again and gives each its place.
func (m *manager) update() {
	front := inFront()
	m.refresh()
	defer m.changed()
	defer m.trims()
	if m.paused || m.dragging {
		return
	}
	monitors := map[uintptr]bool{}
	for _, t := range m.tiles {
		if t.fixed {
			t.workspace, t.floating, t.waiting = m.workspace, true, false
			m.away(t, false)
		}
		if !m.on(t) && m.slide == nil && time.Since(m.switched) > 300*time.Millisecond {
			if !isTrue(pIsWindowVisible, t.window) {
				t.stays = 0
			} else {
				m.ask(t, swHide) // it showed itself again
				if time.Since(m.switched) > 3*time.Second && call(pIsHung, t.window) == 0 && answers(t.window) {
					t.stays++
				}
				t.fixed = t.fixed || t.stays > 14 // or we would try that for ever
			}
		}
		if !isTrue(pIsIconic, t.window) || t.monitor == 0 || aboutMonitor(t.monitor).full.empty() { // or its screen is gone
			t.monitor = monitorOf(t.window)
		}
		monitors[t.monitor] = true
	}
	if m.overlook(m.find(front)) {
		return // that looked at everything again
	}
	if t := m.find(front); t != nil && m.on(t) {
		for _, other := range m.tiles {
			if other.whole && other != t && other.workspace == t.workspace && !t.floating {
				m.uncover(other)
			}
		}
		m.uses++
		t.used = m.uses
		if t.waiting && !isTrue(pIsIconic, t.window) {
			// The user went to it. It may be about to be minimized, so ask
			// for the opposite.
			t.waiting = false
			m.away(t, false)
			m.ask(t, swShowNoFocus)
		}
		if s := m.screen(t.monitor, t.workspace); !t.floating {
			if s.focus != t.window && !t.slot.empty() {
				// It grows on the side where it is.
				s.atEnd = m.isAtEnd(t.monitor, t.slot)
			}
			s.focus = t.window
		}
		if t.full() {
			t.wasFull = true
			return // nothing moves behind a game
		}
	}
	for monitor := range monitors {
		m.place(monitor, front, m.workspace)
		if m.special != 0 {
			m.place(monitor, front, m.special)
		}
	}
	m.borders(front)
}

func (m *manager) isAtEnd(monitor uintptr, r rect) bool {
	work := aboutMonitor(monitor).work
	x, y := r.middle()
	centreX, centreY := work.middle()
	if work.height() > work.width() {
		return y > centreY
	}
	return x > centreX
}

// leaves takes our bar and the frame off the screen, as Windows does when it
// isn't a test.
func (c *config) leaves(full, work rect) rect {
	room := func(edge string) int32 {
		if c.bar == "own" && c.position == edge {
			return scaled(c.size)
		}
		return scaled(c.frame)
	}
	return rect{
		max(work.left, full.left+room("left")), max(work.top, full.top+room("top")),
		min(work.right, full.right-room("right")), min(work.bottom, full.bottom-room("bottom")),
	}
}

func (m *manager) place(monitor, front uintptr, workspace int) {
	s := m.screen(monitor, workspace)
	for _, t := range m.tiles {
		if !t.big || t.monitor != monitor || t.workspace != workspace {
			continue
		}
		if t.window == s.focus && !isTrue(pIsIconic, t.window) && (isTrue(pIsZoomed, t.window) || time.Since(t.asked) < 400*time.Millisecond) {
			return // it covers the rest until they go on
		}
		t.big = false
	}
	var all []*tile
	for _, t := range m.tiles {
		if t.monitor == monitor && t.workspace == workspace && m.takesPart(t, front) {
			all = append(all, t)
		} else if t.monitor == monitor && t.workspace == workspace {
			t.slot = rect{}
		}
	}
	key := screenKey{monitor, workspace}
	if area := m.areaFor(key, len(all)); !area.empty() && len(all) > 0 {
		m.show(all, m.slots(all, area, key))
	}
}

// slots gives each window its place. Those that aren't in there have to wait.
func (m *manager) slots(all []*tile, area rect, key screenKey) map[*tile]rect {
	s := m.screen(key.monitor, key.workspace)
	if m.config.layout == "dwindle" {
		return m.plan(all, area, s.focus, key)
	}
	// The one in use comes first, then the others, the last used ones first.
	// Those that no longer fit have to wait on the bar.
	turn := append([]*tile(nil), all...)
	sort.SliceStable(turn, func(a, b int) bool {
		if (turn[a].window == s.focus) != (turn[b].window == s.focus) {
			return turn[a].window == s.focus
		}
		return turn[a].used > turn[b].used
	})
	in := map[*tile]bool{}
	var places []rect
	var list []*tile
	for _, t := range turn {
		in[t] = true
		var some []*tile
		var least []point
		focus := 0
		for _, other := range all { // in their own order
			if in[other] {
				if other == turn[0] {
					focus = len(some)
				}
				some, least = append(some, other), append(least, m.leastOf(other))
			}
		}
		slots, ok := fit(area, least, focus, s.atEnd, m.share, scaled(m.config.gapsIn), m.config.column)
		if !ok {
			delete(in, t)
			continue
		}
		list, places = some, slots
	}
	slots := map[*tile]rect{}
	for i, t := range list {
		slots[t] = places[i]
	}
	return slots
}

// plan brings the tree of a screen up to date, and gives the places.
func (m *manager) plan(all []*tile, area rect, focus uintptr, key screenKey) map[*tile]rect {
	root, gap := m.trees[key], scaled(m.config.gapsIn)
	wants := map[*tile]bool{}
	for _, t := range all {
		wants[t] = true
		t.least = m.leastOf(t)
	}
	changed := false
	for _, leaf := range root.leaves() {
		if !wants[leaf.tile] {
			root = root.remove(leaf)
			changed = true
		}
	}
	// If there is no room for all, the one that wasn't used for the longest
	// time has to wait on the bar.
	giveUp := func(before int) bool {
		var last *node
		for _, leaf := range root.leaves() {
			if t := leaf.tile; t.window != focus && t.used < before && (last == nil || t.used < last.tile.used) {
				last = leaf
			}
		}
		if last == nil {
			return false
		}
		root = root.remove(last)
		return true
	}
	if changed || !root.fits(area, gap) {
		for !root.turn(area, gap) && giveUp(m.uses+1) {
		}
	}
	root.place(area, gap)

	var missing []*tile
	for _, t := range all {
		if root.find(t) == nil {
			missing = append(missing, t)
		}
	}
	sort.SliceStable(missing, func(a, b int) bool { return missing[a].used > missing[b].used })
	var last *tile
	for _, t := range missing {
		before := root.copy(nil)
		for {
			// It shares the place of the last one in use, or else of the
			// nearest one where it fits.
			targets := root.leaves()
			var from *node
			for _, leaf := range targets {
				if last != nil && leaf.tile == last || last == nil && (from == nil || leaf.tile.used > from.tile.used) {
					from = leaf
				}
			}
			var near uintptr
			if from != nil {
				nearestFirst(from, targets)
				near = from.tile.window
			}
			next, done := root.add(t, targets, area, gap, goodEnough, near)
			root = next
			if done {
				if last == nil && from != nil {
					m.near[key] = [2]uintptr{from.tile.window, t.window}
				}
				last = t
				root.place(area, gap)
				break
			}
			// A window that waits only comes back by itself if there is room.
			if t.waiting && t.window != focus || !giveUp(t.used) {
				root = before // so the others don't have to go for nothing
				break
			}
		}
	}
	root.place(area, gap)
	root = m.better(root, all, focus, area, gap, key)
	m.trees[key] = root
	slots := map[*tile]rect{}
	for _, leaf := range root.leaves() {
		slots[leaf.tile] = leaf.box
	}
	return slots
}

// better looks for a wholly different arrangement if this one has windows that
// are very small or don't fit. It leaves alone what the user arranged.
func (m *manager) better(root *node, all []*tile, focus uintptr, area rect, gap int32, key screenKey) *node {
	now, count := root.balance(area), len(root.leaves())
	if len(all) > 9 || count == len(all) && now >= goodEnough || root.touched() {
		return root
	}
	// It takes a moment, so only once for the same windows.
	tried := fmt.Sprint(area, count, int(now*100))
	for _, t := range all {
		tried += fmt.Sprint(" ", t.window, t.least)
	}
	if m.tried[key] == tried {
		return root
	}
	m.tried[key] = tried
	next, score := anew(all, area, gap, m.near[key])
	if next == nil && count < len(all) {
		var some []*tile
		for _, leaf := range root.leaves() {
			some = append(some, leaf.tile)
		}
		next, score = anew(some, area, gap, m.near[key])
	}
	if next == nil || len(next.leaves()) == count && score < now+0.1 {
		return root
	}
	return next
}

// show moves the windows to their places. Those without one have to wait.
func (m *manager) show(all []*tile, slots map[*tile]rect) {
	for _, t := range all {
		slot, in := slots[t]
		if !in {
			continue
		}
		if t.whole || t.full() {
			t.slot = slot
			continue
		}
		if isTrue(pIsIconic, t.window) && !t.waiting {
			continue // the user minimized it just now
		}
		if isTrue(pIsIconic, t.window) || isTrue(pIsZoomed, t.window) {
			// It gets its place when it is back to normal, see settle.
			t.slot, t.misses = slot, 0
			if t.waiting {
				t.waiting = false
				m.away(t, false)
			}
			m.ask(t, swShowNoFocus)
			continue
		}
		if t.waiting {
			t.waiting = false
			m.away(t, false)
			m.ask(t, swShowNoFocus)
		}
		m.move(t, slot)
	}
	for _, t := range all {
		if _, in := slots[t]; in {
			continue
		}
		full := t.whole || t.full()
		t.slot = rect{}
		if full {
			continue
		}
		if !t.waiting || !isTrue(pIsIconic, t.window) {
			t.waiting = true
			m.away(t, true)
			m.ask(t, swMinimize)
		}
	}
}

// ask changes how a window is shown. The program does that itself, when it has
// time. So settle has to look a few times whether it worked out. Asking again too
// soon would only make a queue, in which old wishes undo new ones.
func (m *manager) ask(t *tile, how uintptr) {
	m.pending = 10
	if t.wish == how && time.Since(t.wished) < time.Second {
		return
	}
	t.wish, t.wished = how, time.Now()
	if done, _, problem := pShowWindowAsync.Call(t.window, how); done == 0 && problem == accessDenied {
		t.fixed = true // it runs as administrator, and then we may not touch it
	}
}

// away writes down that we took a window off the screen, before we do. So the
// helper can bring it back.
func (m *manager) away(t *tile, away bool) {
	if one, known := m.first[t.window]; known && one.Away != away {
		one.Away = away
		m.first[t.window] = one
		m.save()
	}
}

// leastOf gives the smallest size that a window can have, without its
// invisible edge. Programs can tell, but not all of them do.
func (m *manager) leastOf(t *tile) point {
	if known := m.habits[habitOf(t.exe, t.window)]; t.least == (point{}) && known.least != (point{}) {
		t.least = known.least
	}
	if t.least == (point{}) {
		var answer [5]point
		call(pSendMessageTimeout, t.window, 0x24, 0, ptr(&answer), 2, 50, 0)
		t.least = point{max(answer[3].x-scaled(14), scaled(m.config.leastWide)), max(answer[3].y-scaled(7), scaled(m.config.leastHigh))}
		m.learn(t)
	}
	return t.least
}

// settle checks whether the windows are where they were put. Some can't get
// so small. Then we learn that and make another plan. It gives the number of
// milliseconds after which to look again, or 0.
func (m *manager) settle() int {
	if m.paused || m.dragging {
		return 0
	}
	again, learned, games := false, false, false
	m.layers()
	for _, t := range m.tiles {
		if m.giveBack(t) {
			again = true
			continue
		}
		if m.coming(t) {
			t.slow, again = true, true
			continue
		} else if t.slow {
			t.slow, learned = false, true // it is here, or it won't come
		}
		if t.whole {
			again = m.stretch(t) || again
			games = true
			continue
		}
		if m.on(t) {
			// Windows doesn't tell when one in the background stops filling
			// the screen.
			full := t.full()
			games = games || full
			learned = learned || t.wasFull && !full || t.waiting && !isTrue(pIsIconic, t.window)
			t.wasFull = full
		} else if m.slide == nil && isTrue(pIsWindowVisible, t.window) {
			learned = true
		}
		if t.wish == swShowNoFocus && time.Since(t.wished) > time.Second && !isTrue(pIsIconic, t.window) && !isTrue(pIsZoomed, t.window) {
			t.wish = 0 // that worked out, and if it is minimized now, then the user did it
		}
		if !m.on(t) || t.slot.empty() || t.floating || call(pIsHung, t.window) != 0 || t.full() {
			continue
		}
		if t.big {
			continue
		}
		if isTrue(pIsIconic, t.window) || isTrue(pIsZoomed, t.window) {
			t.coming++
			if t.coming < 30 {
				again = true // still on its way
				if isTrue(pIsZoomed, t.window) || t.wish == swShowNoFocus {
					m.ask(t, swShowNoFocus) // which waits a second in between
				}
			}
			continue
		}
		if t.coming > 0 {
			t.coming, t.misses = 0, 0
		}
		if t.gliding() {
			again = true
			continue
		}
		seen := seenRect(t.window)
		wide, high := seen.width()-t.slot.width(), seen.height()-t.slot.height()
		if seen == t.slot {
			t.misses = 0
			continue
		}
		// The first times it may just be slow.
		if !answers(t.window) {
			// It is still busy with what we asked before. More would only
			// make it later.
			if t.busy++; t.busy < 200 {
				again = true
			}
			continue
		}
		t.busy = 0
		t.misses++
		still := seen == t.lastSeen
		t.lastSeen = seen
		if t.misses < 12 {
			again = true
			m.put(t, t.slot)
		}
		// It can't get so small if it did what we asked, as far as it could,
		// and has nothing left to do.
		if t.misses >= 3 && t.misses < 12 && still && seen.left == t.slot.left && seen.top == t.slot.top {
			if wide > 2 && seen.width() > t.least.x {
				t.least.x, learned = seen.width(), true
			}
			if high > 2 && seen.height() > t.least.y {
				t.least.y, learned = seen.height(), true
			}
			if learned {
				m.learn(t)
			}
			again = true
		}
	}
	if learned {
		m.update()
	} else {
		m.trims()
	}
	if m.pending > 0 {
		m.pending--
		again = true
	}
	if again || learned {
		return 150
	}
	if games {
		return 1000
	}
	return 0
}

// answers reports whether a program is done with what it was asked before.
func answers(window uintptr) bool {
	return call(pSendMessageTimeout, window, 0, 0, 0, 2, 15, 0) != 0
}

// switchTo shows another workspace. The text is 1 to 9, or +1 or -1.
func (m *manager) switchTo(text string) {
	to := m.number(text)
	way := int32(1)
	if to < m.workspace && text[0] != '+' || text[0] == '-' {
		way = -1
	}
	m.switchNow(to, way)
}

// switchNow does that. way says from which side the new windows come, 1 is the
// right and 0 is whatever fits.
func (m *manager) switchNow(to int, way int32) {
	if to == m.workspace && m.special != 0 {
		m.closeSpecial(true)
	}
	if to == m.workspace || m.paused {
		return
	}
	if way == 0 {
		if way = 1; to < m.workspace {
			way = -1
		}
	}
	m.endSlide()
	m.refresh() // a game may have just started
	before := m.shown()
	m.workspace, m.special, m.switched = to, 0, time.Now()
	m.dim()
	var come []*tile
	for _, t := range m.tiles {
		if t.workspace == to && !t.pinned && !t.waiting && !isTrue(pIsIconic, t.window) {
			come = append(come, t)
		}
	}
	m.slideTo(before, come, sliding{way: way})
	// First show the new ones, so that the desktop doesn't flash.
	var next *tile
	for _, t := range m.tiles {
		if t.workspace != to {
			continue
		}
		if !t.waiting {
			m.away(t, false)
		}
		how := uintptr(8) // as it was
		if t.waiting {
			how = swMinimize
		}
		m.ask(t, how)
		if !t.waiting && !isTrue(pIsIconic, t.window) && (next == nil || t.used > next.used) {
			next = t
		}
	}
	if next != nil {
		activate(next.window)
	} else {
		activate(call(pFindWindow, wide("Progman"), 0))
	}
	for _, t := range m.tiles {
		if !m.on(t) {
			m.away(t, true)
			if m.slide == nil { // or they would be gone before they moved
				m.ask(t, swHide)
			}
		}
	}
	m.update()
}

func (m *manager) number(text string) int {
	if name, special := strings.CutPrefix(text, "special"); special {
		if name = strings.TrimPrefix(name, ":"); name == "" {
			name = "special"
		}
		return m.specialOf(name)
	}
	n, _ := strconv.Atoi(text)
	if text[0] == '+' || text[0] == '-' {
		return (m.workspace+n+8)%9 + 1
	}
	return n
}

// reshaped is called when the window in front was maximized with the mouse, or
// is normal again.
func (m *manager) reshaped(window uintptr, from, to int) {
	t := m.find(window)
	if t == nil || time.Since(t.asked) < 400*time.Millisecond {
		return
	}
	if from == shapeNormal && to == shapeLarge && !t.slot.empty() {
		t.big = true
	} else if to == shapeNormal {
		t.big = false
	}
}

// follow goes to the workspace of a window that came to the front by itself,
// for example after a click on a notification.
func (m *manager) follow(window uintptr) {
	t := m.find(window)
	if t != nil && !m.on(t) && inFront() == window && time.Since(m.switched) > 500*time.Millisecond {
		m.goTo(t.workspace)
	}
}

func (m *manager) borders(front uintptr) {
	for _, t := range m.tiles {
		colour := uint32(0xFFFFFFFF)
		if m.config.border {
			colour = m.config.passive
			if t.window == front {
				colour = m.config.active
			}
		}
		if t.whole {
			colour = 0xFFFFFFFE // none
		}
		if t.known && t.colour == colour {
			continue
		}
		if how := m.config.moveOf("border"); t.known && how.ms > 0 && t.colour <= 0xffffff && colour <= 0xffffff {
			t.tint = tint{from: t.colour, began: time.Now()}
			t.colour = colour
			m.moving()
			continue
		}
		t.colour, t.known, t.tint = colour, true, tint{}
		setAttribute(t.window, 34, colour)
		corners := uint32(1)
		if m.config.rounding && !t.whole {
			corners = 2
		}
		setAttribute(t.window, 33, corners)
	}
}

// dropped is called when the user let go of a window they moved or resized.
func (m *manager) dropped(window uintptr) {
	t := m.find(window)
	if t == nil || t.floating || t.slot.empty() || m.paused {
		return
	}
	now := seenRect(window)
	s := m.screen(t.monitor, t.workspace)
	key := screenKey{t.monitor, t.workspace}
	leaf := m.trees[key].find(t)
	dwindle := m.config.layout == "dwindle" && leaf != nil
	if dwindle && (now.width() != t.slot.width() || now.height() != t.slot.height()) {
		// Only the edges that were dragged move.
		gap := scaled(m.config.gapsIn)
		for _, e := range []struct {
			side string
			by   int32
		}{{"l", now.left - t.slot.left}, {"r", now.right - t.slot.right}, {"u", now.top - t.slot.top}, {"d", now.bottom - t.slot.bottom}} {
			if e.by != 0 {
				leaf.edge(e.side, e.by, gap)
			}
		}
		return
	}
	if now.width() != t.slot.width() || now.height() != t.slot.height() {
		if work := aboutMonitor(t.monitor).work; window == s.focus && len(m.placed(t.monitor, t.workspace)) > 1 {
			size, all := now.width(), work.width()
			if work.height() > work.width() {
				size, all = now.height(), work.height()
			}
			m.setShare(float64(size) / float64(all-2*scaled(m.config.gapsOut)))
		}
		return
	}
	m.droppedAt(t, cursor())
}

// droppedAt gives a window the place where the user let go of it.
func (m *manager) droppedAt(t *tile, at point) {
	window, s, key := t.window, m.screen(t.monitor, t.workspace), screenKey{t.monitor, t.workspace}
	leaf := m.trees[key].find(t)
	dwindle := m.config.layout == "dwindle" && leaf != nil
	if to := call(pMonitorFromPoint, pack(at), 2); to != t.monitor {
		t.slot = rect{} // it goes to another screen
		return
	}
	for _, other := range m.placed(t.monitor, t.workspace) {
		if other != t && other.slot.has(at.x, at.y) {
			if to := m.trees[key].find(other); dwindle && to != nil {
				x, y := other.slot.middle()
				m.trees[key] = m.trees[key].drop(leaf, to, float64(at.x-x)*2/float64(other.slot.width()), float64(at.y-y)*2/float64(other.slot.height()), scaled(m.config.gapsIn))
				return
			}
			if window == s.focus {
				s.atEnd = m.isAtEnd(t.monitor, other.slot)
			}
			m.swap(t, other)
			return
		}
	}
}

func (m *manager) swap(a, b *tile) {
	i, j := -1, -1
	for at, t := range m.tiles {
		if t == a {
			i = at
		}
		if t == b {
			j = at
		}
	}
	if i >= 0 && j >= 0 {
		m.tiles[i], m.tiles[j] = b, a
	}
}

func (m *manager) setShare(share float64) { m.share = min(0.9, max(0.3, share)) }

// do carries out the action of a shortcut, as far as it is about windows.
func (m *manager) do(action, more string) {
	switch action {
	case "workspace":
		m.switchTo(more)
		return
	case "togglespecialworkspace":
		if more == "" {
			more = "special"
		}
		m.toggleSpecial(more)
		return
	}
	front := m.find(inFront())
	if front == nil || !m.on(front) {
		return
	}
	switch action {
	case "movetoworkspace", "movetoworkspacesilent":
		to := m.number(more)
		if to == front.workspace || front.pinned {
			return
		}
		if front.whole {
			m.uncover(front)
		}
		from := front.workspace
		front.workspace, front.slot = to, rect{}
		if m.on(front) { // between this workspace and the special one over it
			m.uses++
			front.used = m.uses
			if from == m.special {
				m.closeSpecial(false)
				activate(front.window)
			}
			m.update()
			return
		}
		if action == "movetoworkspace" {
			m.uses++
			front.used = m.uses // so that it stays in use
			if front.waiting {
				front.waiting = false
				m.ask(front, swShowNoFocus)
			}
			m.goTo(to)
			return
		}
		m.away(front, true)
		m.ask(front, swHide)
		m.update()
		return
	case "killactive":
		call(pPostMessage, front.window, wmClose, 0, 0)
		return
	case "togglefloating":
		if front.whole {
			m.uncover(front)
		}
		if front.pinned {
			m.pin(front, false)
			return
		}
		front.floating = !front.floating
		if front.floating {
			front.slot = rect{}
			place := front.before
			place.Flags |= 4 // don't wait for a program that hangs
			call(pSetWindowPlacement, front.window, ptr(&place))
		}
		m.update()
		return
	case "pin", "pip":
		m.pin(front, action == "pip")
		return
	case "centerwindow":
		m.centre(front)
		return
	case "fullscreen":
		if more != "1" {
			m.cover(front)
			return
		}
		if front.whole {
			m.uncover(front)
		}
		if front.full() {
			return // more is not possible
		}
		// It can take a moment, so remember what was asked for.
		if time.Since(front.asked) > 400*time.Millisecond {
			front.big = isTrue(pIsZoomed, front.window)
		}
		front.big, front.asked = !front.big, time.Now()
		how := uintptr(3)
		if !front.big {
			how = swRestore
		}
		m.ask(front, how)
		if !front.big {
			m.update()
		}
		return
	}
	root := m.trees[screenKey{front.monitor, front.workspace}]
	leaf := root.find(front)
	dwindle := m.config.layout == "dwindle" && leaf != nil
	gap := scaled(m.config.gapsIn)
	switch action {
	case "togglesplit":
		if dwindle && leaf.up != nil {
			leaf.up.stacked, leaf.up.chosen = !leaf.up.stacked, true
			m.update()
		}
		return
	case "resizeactive":
		x, y, _ := strings.Cut(more, " ")
		right, _ := strconv.Atoi(x)
		down, _ := strconv.Atoi(y)
		if dwindle {
			leaf.grow(scaled(int32(right)), scaled(int32(down)), gap)
		} else {
			m.setShare(m.share + float64(right)/float64(aboutMonitor(front.monitor).work.width()))
		}
		m.update()
		return
	case "resize":
		n, _ := strconv.Atoi(more)
		if dwindle {
			by := root.box.width() * int32(n) / 100
			if !leaf.edge("r", by, gap) && !leaf.edge("l", -by, gap) {
				leaf.grow(0, root.box.height()*int32(n)/100, gap)
			}
			m.update()
			return
		}
		m.setShare(m.share + float64(n)/100)
		m.update()
		return
	}

	list := m.placed(front.monitor, front.workspace)
	places := make([]rect, len(list))
	from := -1
	for i, t := range list {
		places[i] = t.slot
		if t == front {
			from = i
		}
	}
	if from < 0 {
		return
	}
	to := neighbour(places, from, more)
	switch action {
	case "movefocus":
		if to >= 0 {
			activate(list[to].window)
		}
	case "movewindow":
		if dwindle {
			if to >= 0 {
				other := root.find(list[to])
				leaf.tile, other.tile = other.tile, leaf.tile
				m.update()
			}
			return
		}
		s := m.screen(front.monitor, front.workspace)
		work := aboutMonitor(front.monitor).work
		along := more == "l" || more == "r"
		forward := more == "r" || more == "d"
		if work.height() > work.width() {
			along = !along
		}
		if along {
			s.atEnd = forward // the big window changes sides
		} else {
			// Its place in the column, for when it is small again.
			next := from - 1
			if forward {
				next = from + 1
			}
			if next >= 0 && next < len(list) {
				m.swap(front, list[next])
			}
		}
		m.update()
	}
}

// report writes down what we think of each window, for when a test fails.
func (m *manager) report() {
	text := fmt.Sprintf("workspace %d, special %d, sliding %v, pending %d, dragging %v, refused %v, volume %.2f , light %.2f \n", m.workspace, m.special, m.slide != nil, m.pending, m.dragging, m.refused, pretendSound.level, brightness().part)
	for _, t := range m.tiles {
		text += fmt.Sprintf("%s: workspace %d slot %v at %v floating %v fixed %v waiting %v big %v whole %v pinned %v full %v used %d misses %d coming %d least %v front %v\n",
			t.title, t.workspace, t.slot, seenRect(t.window), t.floating, t.fixed, t.waiting, t.big, t.whole, t.pinned, t.full(), t.used, t.misses, t.coming, t.least, t.window == inFront())
	}
	os.WriteFile(stateFile()+".txt", []byte(text), 0o644)
}
