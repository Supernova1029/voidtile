// Voidtile is a window manager for Windows. The window in use grows, and the
// others make room for it.
package main

import (
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"runtime/debug"
	"strconv"
	"strings"
	"sync/atomic"
	"syscall"
	"time"
	"unsafe"
)

const (
	timerUpdate = 1 // look at the windows again
	timerClock  = 2
	timerMouse  = 3
	timerTitle  = 4
	timerReload = 5
	timerSettle = 6
	timerGlide  = 7
	timerLock   = 8
	timerTray   = 9
	timerSlide  = 10
	timerPaper  = 11
	timerSwitch = 12
	timerVeil   = 13

	msgTray     = wmApp + 1
	msgReload   = wmApp + 2
	msgQuit     = wmApp + 3
	msgFront    = wmApp + 4 // only for tests
	msgReport   = wmApp + 5 // the same
	msgGrab     = wmApp + 6 // the mouse holds a window
	msgHeld     = wmApp + 7 // and moves
	msgLetGo    = wmApp + 8
	msgMouse    = wmApp + 9  // only for tests
	msgPicture  = wmApp + 13 // only for tests
	msgFresh    = wmApp + 11 // something new to show
	msgTidy     = wmApp + 12 // give back memory
	msgSay      = wmApp + 14 // there are messages to show
	msgLock     = wmApp + 15 // Caps Lock or Num Lock was pressed
	msgLight    = wmApp + 16 // it is known how bright the screen is
	msgSlide    = wmApp + 17 // the next step when workspaces change
	msgSwitch   = wmApp + 19 // a key while the user changes windows
	msgNow      = wmApp + 20 // a new window is there
	msgVeil     = wmApp + 21 // and it is hidden until it is in its place
	msgBackdrop = wmApp + 18 // the wallpaper behind the corners is known

	menuSettings = 1
	menuFile     = 2
	menuPause    = 3
	menuQuit     = 4
)

type program struct {
	path    string
	config  *config
	manager *manager
	bar     *bar
	window  uintptr
	hooks   []uintptr
	keys    int
	newbar  uint32 // the message that Windows made a new taskbar
	over    uintptr
	loaded  bool
	fonts   []string
	dragged uintptr
	reread  uintptr  // tells watchFile that the settings were read again
	tries   int      // to read them
	tell    bool     // say that they were read
	plugged uint8    // whether the power was
	light   []string // how bright the screen should be, once it is known

	// The window in front is watched more closely, see watch.
	proc    uintptr
	watcher uintptr
	watched uintptr
	shape   int
}

var app *program

func main() {
	path := configFile()
	args := os.Args[1:]
	if len(args) >= 2 && args[0] == "-config" {
		path, args = args[1], args[2:]
		path, _ = filepath.Abs(path)
	}
	if len(args) > 0 {
		// toggle is for a shortcut that turns it on and off. If it started us
		// itself, Windows would only bring us to the front the next time that
		// its key is pressed. So this starts another one, and goes.
		if args[0] == "toggle" && call(pFindWindow, wide("voidtile.main"), 0) == 0 {
			if self, err := os.Executable(); err == nil {
				exec.Command(self, "-config", path).Start()
			}
			return
		}
		command(args)
		return
	}

	pretend.on = os.Getenv("VOIDTILE_ONLY") != ""
	pretend.bare = os.Getenv("VOIDTILE_BARE") != ""
	pretendSound.muted = pretend.bare
	pretendWallpaper = os.Getenv("VOIDTILE_WALLPAPER")
	runtime.LockOSThread() // windows belong to the thread that made them
	debug.SetGCPercent(25)
	debug.SetMemoryLimit(48 << 20) // near it, all the time goes into cleaning up
	call(pSetProcessDpi, num(-4))
	name := `Local\voidtile`
	if pretend.on {
		name += " test" // so that the real one can start while the tests run
	}
	_, _, problem := pCreateMutex.Call(0, 0, wide(name))
	if problem == syscall.ERROR_ALREADY_EXISTS && os.Getenv("VOIDTILE_ONLY") == "" {
		return
	}
	putBack() // in case the last time ended badly
	report := filepath.Join(filepath.Dir(path), "crash.txt")
	if raw, err := os.ReadFile(report); err == nil && len(raw) > 0 {
		os.Rename(report, filepath.Join(filepath.Dir(path), "crash-before.txt"))
	}
	if file, err := os.Create(report); err == nil {
		debug.SetCrashOutput(file, debug.CrashOptions{}) // what went wrong, if it does
		file.Close()
	}
	app = &program{path: path}
	app.run()
}

// command handles: voidtile quit, toggle, reload, restore and guard.
func command(args []string) {
	running := call(pFindWindow, wide("voidtile.main"), 0)
	switch args[0] {
	case "quit", "toggle":
		call(pPostMessage, running, msgQuit, 0, 0)
	case "reload":
		call(pPostMessage, running, msgReload, 0, 0)
	case "restore":
		putBack()
	case "guard":
		if len(args) == 2 {
			guard(args[1])
		}
	}
}

// guard waits for the program to end. If it didn't clean up, because it
// crashed or was killed, then this does it.
func guard(text string) {
	id, err := strconv.ParseUint(text, 10, 32)
	if err != nil {
		return
	}
	other := call(pOpenProcess, 0x100000, 0, uintptr(id))
	call(pSetProcessDpi, num(-4))
	debug.FreeOSMemory()
	call(pSetProcessWorkingSz, num(-1), num(-1), num(-1)) // it only waits now
	if other != 0 {
		call(pWaitForSingleObject, other, 0xFFFFFFFF)
	}
	if s, ok := readSaved(); ok && s.Process == uint32(id) {
		putBack()
	}
}

func (p *program) run() {
	p.window = newWindow("voidtile.main", "voidtile", func(window uintptr, id uint32, w, l uintptr) uintptr {
		return p.handle(window, id, w, l)
	}, 0, exTool, rect{0, 0, 1, 1})
	p.newbar = uint32(call(pRegisterWindowMsg, wide("TaskbarCreated")))
	p.config = loadConfig(p.path)
	p.manager = newManager(p.config)
	p.manager.changed = func() {
		front := inUse()
		below := fullScreen(front) && monitorOf(front) == primaryMonitor()
		theShell.makeWay(below)
		if p.bar != nil {
			p.bar.makeWay(below)
			p.bar.redraw()
		}
	}
	p.manager.open = p.openApp
	p.manager.settleSoon = func() { call(pSetTimer, p.window, timerSettle, 50, 0) }
	watchNew(p.window)
	p.manager.readGiven()
	p.manager.veiling = func() { call(pSetTimer, p.window, timerVeil, 10, 0) }
	p.manager.moving = func() { call(pSetTimer, p.window, timerGlide, 10, 0) }
	p.manager.save()
	p.plugged = powerNow().plugged
	p.startGuard()
	p.apply()
	p.listen()
	p.reread = call(pCreateEvent, 0, 0, 0, 0)
	go p.watchFile()
	for _, line := range p.config.start {
		p.exec(line)
	}

	var m message
	for {
		got := int32(call(pGetMessage, ptr(&m), 0, 0, 0))
		if got == 0 {
			break
		} else if got < 0 { // something went wrong, but that is no reason to stop
			time.Sleep(10 * time.Millisecond)
			continue
		}
		call(pTranslateMessage, ptr(&m))
		call(pDispatchMessage, ptr(&m))
	}
	if p.watcher != 0 {
		call(pUnhookWinEvent, p.watcher)
	}
	for _, hook := range p.hooks {
		call(pUnhookWinEvent, hook)
	}
	p.manager.endSlide()
	p.manager.unveilAll()
	p.manager.keepGiven()
	theShell.end()
	if p.bar != nil {
		p.bar.close()
	}
	p.tray(2)
	theTray.end()
	putBack()
}

func (p *program) startGuard() {
	self, err := os.Executable()
	if err != nil {
		return
	}
	helper := exec.Command(self, "guard", fmt.Sprint(ourProcess))
	// Not with HideWindow: Windows would then also hide the first window that
	// the helper puts back.
	if helper.Start() == nil {
		helper.Process.Release()
	}
}

// apply puts the settings into use, at the start and whenever they change.
func (p *program) apply() {
	c, m := p.config, p.manager
	clear(trial)
	c.writeColours()
	if !p.loaded || m.config.share != c.share {
		m.share = c.share
	}
	m.config = c
	m.skip, m.habits = map[uintptr]bool{}, nil // the smallest size may be another one now
	kept := m.tiles[:0]
	for _, t := range m.tiles {
		t.known, t.least = false, point{}
		switch c.treat(t.exe, t.title) {
		case "ignore":
			plain(t.window)
			t.trim.drop()
			if one := m.first[t.window]; one.Away {
				call(pShowWindowAsync, t.window, swShowNoFocus)
				m.away(t, false)
			}
			continue
		case "float":
			t.floating = true
		}
		kept = append(kept, t)
	}
	m.tiles = kept
	if !p.loaded {
		// Remember where the windows are before the taskbar changes, because
		// Windows moves some of them then.
		m.refresh()
	}
	p.loaded = true

	if p.bar != nil {
		p.bar.close()
		p.bar = nil
	}
	if m.only == "" {
		if hide := c.bar != "windows"; hide != m.hidden {
			if hide {
				m.taskbar = uint32(appBarMessage(4, &appBar{}))
				m.hidden = true
				r := aboutMonitor(primaryMonitor()).work
				m.room = [4]int32{r.left, r.top, r.right, r.bottom}
				m.save() // before it happens, for the helper
				hideTaskbar()
			} else {
				showTaskbar(m.taskbar)
				m.hidden = false
				m.save()
			}
		}
	}
	if hide := !c.icons; m.only == "" && hide != m.noIcons {
		// If they were hidden before we came, they stay as they were.
		if list := iconList(); !hide || list != 0 && isTrue(pIsWindowVisible, list) {
			m.noIcons = hide
			m.save()
			showIcons(!hide)
		}
	}
	var open []*panel // they stay open
	for _, one := range theShell.open {
		if one.to == 1 {
			open = append(open, one)
		}
		one.depth, one.to = 0, 0
		one.destroy()
	}
	dropFonts()
	p.setFonts()
	zoom, greyText = c.zoom, c.grey
	watched.Store(&c.files)
	if p.reread != 0 {
		call(pSetEvent, p.reread)
	}
	if c.bar == "own" {
		p.bar = newBar(c, m, p.menu, p.openWrong)
	}
	theShell.build(c)
	for _, old := range open {
		if one := theShell.showAt(old.conf.name, old.hovered, old.near, old.focus, old.elsewhere()); one != nil {
			one.tab, one.query, one.chosen, one.before, one.depth = min(old.tab, max(0, len(one.conf.tabs)-1)), old.query, old.chosen, old.before, 1
			one.until = old.until
			one.move(1)
			one.fresh()
		}
	}
	p.trayUse(c.usesKind("tray"))
	p.tray(0)
	p.watchChanges()
	p.prime()
	p.setKeys()
	p.setClock()
	if c.followMouse {
		call(pSetTimer, p.window, timerMouse, 80, 0)
	} else {
		call(pKillTimer, p.window, timerMouse)
	}
	if len(c.problems) > 0 && p.bar == nil {
		tell("There is a mistake in voidtile.conf:\n\n" + strings.Join(c.problems, "\n"))
	}
	if theSettings != nil {
		theSettings.update(c)
	}
	p.soon(1)
}

// setKeys registers the shortcuts. Windows doesn't give us one that another
// program already has.
func (p *program) setKeys() {
	for i := 0; i < p.keys; i++ {
		call(pUnregisterHotKey, p.window, uintptr(i))
	}
	p.keys = len(p.config.binds)
	kept := map[chord]int{} // by Windows
	wheel := map[chord]int{}
	for i, b := range p.config.binds {
		if b.key == wheelUp || b.key == wheelDown {
			wheel[chord{b.mods, b.key}] = i
			continue
		}
		if b.key == 0x5B {
			kept[superAlone] = i
			continue
		}
		again := uint32(0x4000)
		if b.action == "resize" || b.action == "resizeactive" || (b.action == "volume" || b.action == "brightness") && b.more != "mute" {
			again = 0 // may repeat while held down
		}
		if b.part != "" || b.action == "switch" { // Windows has its own for these
			number := i
			if again == 0 {
				number |= repeats
			}
			if b.action == "switch" {
				number |= repeats | switches
				if b.more == "all" {
					number = i | switches | switchesAll
				}
			}
			kept[chord{b.mods, b.key}] = number
			continue
		}
		if call(pRegisterHotKey, p.window, uintptr(i), uintptr(b.mods|again), uintptr(b.key)) == 0 {
			if b.mods&8 != 0 {
				kept[chord{b.mods, b.key}] = i
				if again == 0 {
					kept[chord{b.mods, b.key}] |= repeats
				}
				continue
			}
			p.config.problems = append(p.config.problems, b.where+": another program already uses this shortcut")
		}
	}
	buttons := map[chord]string{}
	for _, b := range p.config.grabs {
		buttons[chord{b.mods, b.key}] = b.action
	}
	grabs.Store(&buttons)
	wheels.Store(&wheel)
	if p.manager.only == "" {
		catch(kept, p.window)
	}
}

// setClock wakes up when the clock on the bar has to change, and not before.
func (p *program) setClock() {
	call(pKillTimer, p.window, timerClock)
	if p.bar == nil {
		return
	}
	wait := time.Minute - time.Duration(time.Now().UnixNano())%time.Minute
	if whole := time.Duration(time.Now().UnixNano()) % time.Second; strings.Contains(p.config.clock, "%S") {
		wait = time.Second - whole
	}
	names := append(append(append([]string{}, p.config.left...), p.config.centre...), p.config.right...)
	if every := time.Duration(p.config.uses(names, 0)) * time.Second; every > 0 && every < wait {
		wait = every
	}
	call(pSetTimer, p.window, timerClock, uintptr(wait/time.Millisecond+20), 0)
}

// setFonts loads the fonts from the settings, only for this program.
func (p *program) setFonts() {
	for _, one := range p.fonts {
		if !contains(p.config.fontList, one) {
			call(pRemoveFont, wide(one), 0x10, 0)
		}
	}
	for _, one := range p.config.fontList {
		if !contains(p.fonts, one) {
			call(pAddFont, wide(one), 0x10, 0)
		}
	}
	p.fonts = p.config.fontList
}

func contains(list []string, what string) bool {
	for _, one := range list {
		if one == what {
			return true
		}
	}
	return false
}

func (p *program) soon(ms int) { call(pSetTimer, p.window, timerUpdate, uintptr(max(ms, 1)), 0) }

const (
	eventFront    = 0x0003
	eventDrag     = 0x000A
	eventDrop     = 0x000B
	eventMinimize = 0x0016
	eventBack     = 0x0017
	eventCreate   = 0x8000
	eventDestroy  = 0x8001
	eventShow     = 0x8002
	eventHide     = 0x8003
	eventMove     = 0x800B
	eventTitle    = 0x800C
	eventCloak    = 0x8017
	eventUncloak  = 0x8018
)

// listen asks Windows to tell us when something happens to a window. In
// between, the program sleeps.
func (p *program) listen() {
	p.proc = syscall.NewCallback(func(hook, event, window, object, child, thread, at uintptr) uintptr {
		if int32(object) == 0 && int32(child) == 0 && window != 0 {
			p.event(uint32(event), window)
		}
		return 0
	})
	for _, r := range [][2]uint32{{eventFront, eventFront}, {eventDrag, eventDrop}, {eventMinimize, eventBack}, {eventCreate, eventHide}, {eventTitle, eventTitle}, {eventCloak, eventUncloak}} {
		p.hooks = append(p.hooks, call(pSetWinEventHook, uintptr(r[0]), uintptr(r[1]), 0, p.proc, 0, 0, 2))
	}
	p.watch(inFront())
}

// watch asks to hear when the window in front moves. Only then do we notice
// that it was maximized or fills the screen. For all windows at once, we would
// wake up with every movement of the mouse.
func (p *program) watch(window uintptr) {
	if p.watched == window || p.proc == 0 {
		return
	}
	if p.watcher != 0 {
		call(pUnhookWinEvent, p.watcher)
		p.watcher = 0
	}
	p.watched, p.shape = window, shapeOf(window)
	if window == 0 || processOf(window) == ourProcess {
		return
	}
	var process uint32
	thread := call(pGetWindowThread, window, ptr(&process))
	p.watcher = call(pSetWinEventHook, eventMove, eventMove, 0, p.proc, uintptr(process), thread, 2)
}

// shapeOf tells apart normal, maximized, full screen and minimized.
func shapeOf(window uintptr) int {
	switch {
	case isTrue(pIsIconic, window):
		return shapeSmall
	case isTrue(pIsZoomed, window):
		return shapeLarge
	case fullScreen(window):
		return shapeFull
	}
	return shapeNormal
}

const (
	shapeNormal = iota
	shapeLarge
	shapeFull
	shapeSmall
)

func (p *program) event(event uint32, window uintptr) {
	m := p.manager
	switch event {
	case eventCreate:
		m.expect(window)
	case eventFront:
		if !isTrue(pIsWindowVisible, window) {
			m.expect(window) // folders say so before they show themselves
		}
		if m.hidden {
			keepTaskbarHidden() // Windows sometimes brings it back
		}
		theTray.raise()
		if m.noIcons {
			showIcons(false)
		}
		if p.bar != nil {
			p.bar.redraw()
		}
		p.watch(window)
		m.follow(window)
		if p.config.layout == "follow" {
			p.soon(p.config.delay)
		} else {
			p.soon(1)
		}
	case eventMove:
		if state := shapeOf(window); window == p.watched && state != p.shape {
			m.reshaped(window, p.shape, state)
			p.shape = state
			p.soon(50)
		}
	case eventDrag:
		m.dragging = m.find(window) != nil
		p.dragged = window
		if t := m.find(window); t != nil {
			t.glide = glide{}
		}
	case eventDrop:
		if m.dragging {
			m.dragging = false
			m.dropped(window)
			p.soon(1)
		}
	case eventTitle:
		if t := m.find(window); t != nil {
			call(pSetTimer, p.window, timerTitle, 300, 0)
		} else if p.isNew(window) {
			p.now() // it had no title until now, so it could have been anything
		}
	case eventDestroy, eventHide, eventCloak, eventMinimize:
		if window == p.dragged {
			m.dragging, m.held = false, nil // it went away while the user held it
		}
		if t := m.find(window); t != nil {
			if event == eventMinimize && t.wish == swShowNoFocus {
				t.wish = 0 // the user minimized it, so don't bring it back
			}
			p.soon(30)
		}
	case eventShow, eventUncloak, eventBack:
		if event != eventBack {
			p.popup(window)
		}
		if m.hidden && event == eventShow {
			// Windows shows its taskbar again now and then.
			if name := classOf(window); (name == "Shell_TrayWnd" || name == "Shell_SecondaryTrayWnd") && window != theTray.window {
				call(pShowWindowAsync, window, swHide)
				return
			}
		}
		if event != eventBack && p.isNew(window) {
			m.hide(window)
			p.now()
		} else if uint32(call(pGetWindowLongPtr, window, num(-16)))&wsChild == 0 {
			p.soon(60)
		}
	}
}

func (p *program) handle(window uintptr, id uint32, w, l uintptr) uintptr {
	switch id {
	case wmHotkey:
		if i := int(w); i < len(p.config.binds) {
			p.do(p.config.binds[i])
		}
		return 0
	case wmTimer:
		p.timer(w)
		return 0
	case wmDisplay, wmSetting:
		if p.bar != nil && id == wmDisplay {
			p.bar.settle()
		}
		if p.manager != nil {
			p.soon(200)
		}
		if (id == wmDisplay || w == 0x14) && p.manager != nil {
			p.manager.redecorate()
			call(pSetTimer, window, timerPaper, 1500, 0) // Windows fades to the new one
		}
		if id == wmSetting && w == 0x14 && p.config != nil && p.config.colours == "wallpaper" {
			call(pSetTimer, window, timerReload, 200, 0) // new wallpaper, new colours
		}
		if id == wmDisplay && p.loaded {
			theShell.build(p.config)
			theShell.fresh()
		}
	case wmEndSession:
		// The user turns the PC off or logs out. Windows remembers how its
		// taskbar was, so that has to be right now.
		if w != 0 {
			putBack()
			os.Exit(0)
		}
		return 0
	case msgTray:
		if uint32(l)&0xffff == wmRightUp || uint32(l)&0xffff == wmLeftUp {
			p.menu()
		}
		return 0
	case msgReload:
		p.tell = true
		call(pSetTimer, window, timerReload, 80, 0)
		return 0
	case msgFront:
		if pretend.on {
			activate(l)
		}
		return 0
	case msgGrab:
		p.manager.grab(unpack(l), w == 1)
		return 0
	case msgHeld:
		mouseMoved.Store(false)
		p.manager.drag(unpack(l))
		return 0
	case msgLetGo:
		p.manager.letGo(unpack(l))
		p.soon(1)
		return 0
	case msgMouse:
		if pretend.on {
			pretend.moved, pretend.mouse = true, unpack(l)
		}
		return 0
	case msgPicture:
		if pretend.on {
			preview()
		}
		return 0
	case msgFresh:
		theShell.fresh()
		return 0
	case msgSlide:
		slideAsked.Store(false)
		p.manager.slideStep()
		return 0
	case msgVeil:
		p.manager.veil(w)
		p.now()
		return 0
	case msgNow:
		p.timer(timerUpdate)
		return 0
	case msgSwitch:
		if theSwitcher != nil {
			theSwitcher.key(uint32(w), l == 1)
		} else {
			switchState.Store(0)
		}
		return 0
	case msgBackdrop:
		p.manager.arrived()
		return 0
	case msgSay:
		sayChanges()
		return 0
	case msgLight:
		steps := p.light
		p.light = nil
		for _, how := range steps {
			if brightnessFresh() {
				p.brightness(how)
			}
		}
		return 0
	case msgLock:
		if pretend.on && l != 0 {
			pretendLocks = [2]bool{l&2 != 0, l&4 != 0}
		}
		which := uintptr(0)
		if w == 0x90 {
			which = 1
		}
		call(pSetTimer, window, timerLock+which*100, 40, 0) // Windows counts it after us
		return 0
	case wmPower:
		if state := powerNow(); w == 0xA && state.plugged != p.plugged {
			if p.plugged = state.plugged; state.percent <= 100 {
				if state.plugged == 1 {
					say("charging", "battery", "Charging", fmt.Sprintf("%d%% full", state.percent))
				} else {
					say("charging", "battery", "On battery", fmt.Sprintf("%d%% left", state.percent))
				}
			}
			theShell.fresh()
		}
	case msgTidy:
		debug.FreeOSMemory()
		return 0
	case msgReport:
		if os.Getenv("VOIDTILE_STATE") != "" {
			p.manager.report()
		}
		return 0
	case msgQuit:
		call(pPostQuitMessage, 0)
		return 0
	case p.newbar:
		if theTray.ours > 0 { // we asked for this ourselves
			theTray.ours--
			return 0
		}
		if id != 0 && p.manager != nil {
			theTray.raise()
			call(pSetTimer, window, timerTray, 1500, 0)
			p.tray(0)
			if p.manager.hidden {
				hideTaskbar()
			}
			// The new one doesn't know about the room that we took.
			if p.bar != nil {
				p.bar.join()
				p.bar.settle()
			}
			theShell.build(p.config)
			p.soon(500)
		}
	}
	return otherwise(window, id, w, l)
}

func (p *program) isNew(window uintptr) bool {
	m := p.manager
	return m.ready && m.find(window) == nil && m.wanted(window)
}

// now looks at everything as soon as the rest of this message is done. A timer
// would take 10 milliseconds or more, and begins anew with each other event.
func (p *program) now() { call(pPostMessage, p.window, msgNow, 0, 0) }

func (p *program) timer(which uintptr) {
	switch which {
	case timerVeil:
		if !p.manager.lift() {
			call(pKillTimer, p.window, timerVeil)
		}
	case timerUpdate:
		call(pKillTimer, p.window, timerUpdate)
		p.manager.update()
		if theSwitcher != nil {
			theSwitcher.again()
		}
		if p.manager.hidden {
			keepTaskbarHidden()
		}
		call(pSetTimer, p.window, timerSettle, 150, 0)
	case timerGlide:
		if !p.manager.glideStep() {
			call(pKillTimer, p.window, timerGlide)
		}
	case timerSettle:
		if wait := p.manager.settle(); wait > 0 {
			call(pSetTimer, p.window, timerSettle, uintptr(wait), 0)
		} else {
			call(pKillTimer, p.window, timerSettle)
		}
	case timerClock:
		if p.bar != nil {
			p.bar.redraw()
		}
		p.setClock()
	case timerTitle:
		call(pKillTimer, p.window, timerTitle)
		for _, t := range p.manager.tiles {
			t.title, t.icon = textOf(t.window), iconOf(t.window)
			if strings.EqualFold(t.exe, storeFrame) { // what is in it may come later
				t.exe = programIn(t.window, t.process)
			}
		}
		if p.bar != nil {
			p.bar.redraw()
		}
	case timerReload:
		call(pKillTimer, p.window, timerReload)
		// Some editors take the file away for a moment while they save it.
		raw, err := readShared(p.path)
		if err != nil {
			if p.tries++; p.tries < 20 {
				call(pSetTimer, p.window, timerReload, 250, 0)
			}
			return
		}
		p.tries = 0
		p.config = configFrom(p.path, raw, nil)
		p.apply()
		if p.tell {
			if p.tell = false; len(p.config.problems) == 0 {
				say("reload", "settings", "Settings read again", "")
			}
		}
	case timerLock, timerLock + 100:
		call(pKillTimer, p.window, which)
		sayLock(int(which-timerLock) / 100)
	case timerTray: // the new taskbar is ready
		call(pKillTimer, p.window, timerTray)
		if theTray.window != 0 {
			theTray.raise()
			theTray.askAll(p.newbar)
		}
	case timerMouse:
		p.mouse()
	case timerPaper:
		call(pKillTimer, p.window, timerPaper)
		p.manager.redecorate()
		p.manager.trims()
	case timerSwitch:
		if theSwitcher != nil {
			theSwitcher.step()
		} else {
			call(pKillTimer, p.window, timerSwitch)
		}
	case timerSlide:
		p.manager.slideStep()
	}
}

// mouse gives the focus to the window under the mouse, once it stays there.
func (p *program) mouse() {
	if p.manager.paused || call(pGetAsyncKeyState, 1)&0x8000 != 0 {
		return
	}
	at := cursor()
	window := call(pWindowFromPoint, uintptr(uint32(at.x))|uintptr(uint32(at.y))<<32)
	window = call(pGetAncestor, window, 2)
	if window == p.over && window != inFront() {
		if t := p.manager.find(window); t != nil && !fullScreen(inFront()) {
			activate(window)
		}
	}
	p.over = window
}

func (p *program) do(b bind) {
	switch b.action {
	case "exec":
		p.exec(b.more)
	case "app":
		p.openApp(b.more)
	case "terminal":
		p.terminal()
	case "settings":
		openSettings(p.path, p.config)
	case "reload":
		call(pPostMessage, p.window, msgReload, 0, 0)
	case "pause":
		p.pause()
	case "panic":
		call(pPostQuitMessage, 0)
	case "panel":
		theShell.toggle(b.more)
	case "volume":
		p.volume(b.more)
	case "media":
		if codes := map[string]uint16{"play": 0xB3, "next": 0xB0, "previous": 0xB1, "stop": 0xB2}; pretend.on {
			did("media " + b.more)
		} else if b.more == "show" || b.more == "close" {
			p.player(b.more == "close")
		} else {
			press(codes[b.more])
		}
	case "power":
		p.power(b.more)
	case "wallpaper":
		nextWallpaper(p.config, b.more)
	case "brightness":
		p.brightness(b.more)
	case "toggle":
		p.toggle(b.more)
	case "colors":
		p.colors(b.more)
	case "notifications":
		dismiss(0)
		theShell.fresh()
	case "startmenu":
		p.startMenu(b.more)
	case "switch":
		p.switchWindows(b.more)
	default:
		if !p.manager.paused {
			p.manager.do(b.action, b.more)
			call(pSetTimer, p.window, timerSettle, 150, 0)
		}
	}
}

// browsers are not closed when the music should end.
var browsers = map[string]bool{"chrome": true, "msedge": true, "firefox": true, "brave": true, "opera": true, "vivaldi": true, "zen": true, "arc": true, "librewolf": true, "chromium": true}

// player goes to the window of what is playing, or closes it.
func (p *program) player(end bool) {
	name := strings.ToLower(nowPlaying().player)
	for _, t := range p.manager.tiles {
		exe := strings.ToLower(strings.TrimSuffix(t.exe, filepath.Ext(t.exe)))
		if name == "" || exe == "" || !strings.Contains(name, exe) && !strings.Contains(exe, name) {
			continue
		}
		if end && browsers[exe] { // the other tabs are worth more than that
			press(0xB2)
			return
		}
		if end {
			call(pPostMessage, t.window, wmClose, 0, 0)
			return
		}
		if !p.manager.on(t) {
			p.manager.goTo(t.workspace)
		}
		activate(t.window)
		return
	}
}

func (p *program) volume(how string) {
	s, ok := readSound()
	if !ok {
		return
	}
	if how == "mute" {
		s.muted = !s.muted
	} else {
		n, _ := strconv.Atoi(how)
		if how[0] != '+' && how[0] != '-' {
			s.level = 0
		}
		s.level, s.muted = s.level+float64(n)/100, false
	}
	writeSound(s)
	theShell.volumeChanged()
}

func (p *program) brightness(how string) {
	fresh := brightnessFresh()
	now := brightness()
	if !fresh { // it may have been changed elsewhere
		if len(p.light) == 0 {
			go func() {
				for i := 0; i < 60 && !brightnessFresh(); i++ {
					time.Sleep(50 * time.Millisecond)
				}
				call(pPostMessage, p.window, msgLight, 0, 0)
			}()
		}
		p.light = append(p.light, how)
		return
	} else if now.text == "" { // this screen can't do it
		return
	}
	n, _ := strconv.Atoi(how)
	level := now.part + float64(n)/100
	if how[0] != '+' && how[0] != '-' {
		level = float64(n) / 100
	}
	setBrightness(min(max(level, 0), 1))
	theShell.volumeChanged()
}

// toggle turns one of the quick buttons on or off.
func (p *program) toggle(what string) {
	switch what {
	case "wifi":
		switchRadio(radioWifi)
	case "bluetooth":
		switchRadio(radioBlue)
	case "microphone":
		if muted, ok := microphoneMuted(); ok {
			muteMicrophone(!muted)
			delete(factCache, "microphone_on")
			icon := "microphone"
			if !muted {
				icon = "microphone_off"
			}
			say("microphone", icon, "The microphone is "+onOff(muted), "")
		}
	case "do_not_disturb":
		switchQuiet()
	case "game_mode":
		gameMode = !gameMode
		say("game_mode", "game", "Game mode is "+onOff(gameMode), map[bool]string{true: "No movement, shadows and gaps"}[gameMode])
		call(pSetTimer, p.window, timerReload, 1, 0)
	}
	theShell.fresh()
}

// colors goes to light or dark colours, and remembers that. auto is what the
// settings say.
func (p *program) colors(how string) {
	if how == "toggle" {
		if how = "light"; p.config.light {
			how = "dark"
		}
	}
	icon, words := "moon", "Dark colours"
	if how == "light" {
		icon, words = "sun", "Light colours"
	}
	if remembered.Mode = how; how == "auto" {
		remembered.Mode, icon, words = "", "colours", "Colours as in the settings"
	}
	remember()
	say("colors", icon, words, "")
	call(pSetTimer, p.window, timerReload, 1, 0)
}

func (p *program) power(how string) {
	if pretend.on {
		did("power " + how)
		return
	}
	run := func(words string) { call(pShellExecute, 0, 0, wide("shutdown.exe"), wide(words), 0, 0) }
	switch how {
	case "lock":
		call(pLockStation)
	case "sleep":
		call(syscall.NewLazyDLL("powrprof.dll").NewProc("SetSuspendState"), 0, 0, 0)
	case "logout":
		run("/l")
	case "restart": // programs may still ask to save something
		run("/r /t 0")
	case "shutdown":
		run("/s /t 0")
	}
}

func (p *program) pause() {
	p.manager.paused = !p.manager.paused
	p.soon(1)
}

// exec starts a program. The name may be in quotes.
func (p *program) exec(line string) {
	name, more, _ := strings.Cut(line, " ")
	if strings.HasPrefix(line, `"`) {
		name, more, _ = strings.Cut(line[1:], `"`)
	}
	if call(pShellExecute, 0, 0, wide(filled(name)), wide(filled(strings.TrimSpace(more))), wide(filled("%USERPROFILE%")), 1) <= 32 {
		tell("This couldn't be started:\n\n" + line)
	}
}

// openApp starts a program by its name in the Start menu, or else as a
// command.
// terminal opens the one from the settings. PowerShell and the old command
// prompt run in Windows Terminal, if that is there.
func (p *program) terminal() {
	line, known := map[string]string{"powershell": "powershell.exe -NoLogo", "cmd": "cmd.exe"}[p.config.terminal]
	if !known {
		line = p.config.terminal
	} else if _, err := os.Lstat(filled(`%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe`)); err == nil {
		line = `wt.exe -w new -d "%USERPROFILE%" ` + line
	}
	if pretend.on {
		did("terminal " + line)
		return
	}
	p.exec(line)
}

func (p *program) openApp(name string) {
	if pretend.on {
		did("open " + name)
		return
	}
	withObjects(func() { // reading the list takes a moment
		best, score := installed{}, 3
		for _, one := range installedPrograms() {
			if fits := match(one.name, name); fits > score {
				best, score = one, fits
			}
		}
		if best.id != "" {
			call(pShellExecute, 0, 0, wide(best.path()), 0, 0, 1)
			return
		}
		p.exec(name)
	})
}

func (p *program) openFile() { edit(p.path) }

// openWrong opens the file with the mistake that the bar shows.
func (p *program) openWrong() {
	if path := p.config.wrongFile(); path != "" {
		edit(path)
		return
	}
	p.openFile()
}

func edit(path string) {
	if pretend.on {
		did("edit " + filepath.Base(path))
		return
	}
	call(pShellExecute, 0, 0, wide("notepad.exe"), wide(`"`+path+`"`), 0, 1)
}

func (p *program) menu() {
	menu := call(pCreatePopupMenu)
	add := func(id uintptr, text string) { call(pAppendMenu, menu, 0, id, wide(text)) }
	add(menuSettings, "Settings")
	add(menuFile, "Open voidtile.conf")
	if p.manager.paused {
		add(menuPause, "Continue tiling")
	} else {
		add(menuPause, "Pause tiling")
	}
	call(pAppendMenu, menu, 0x800, 0, 0)
	add(menuQuit, "Put everything back and quit")
	at := cursor()
	call(pSetForegroundWindow, p.window) // or the menu wouldn't close by itself
	chosen := call(pTrackPopupMenu, menu, 0x100|0x20, num(at.x), num(at.y), 0, p.window, 0)
	call(pDestroyMenu, menu)
	switch chosen & 0xffffffff {
	case menuSettings:
		openSettings(p.path, p.config)
	case menuFile:
		p.openFile()
	case menuPause:
		p.pause()
	case menuQuit:
		call(pPostQuitMessage, 0)
	}
}

type notifyIcon struct {
	size     uint32
	window   uintptr
	id       uint32
	flags    uint32
	callback uint32
	icon     uintptr
	tip      [128]uint16
	rest     [680]byte
}

// tray adds (0) or removes (2) the icon next to the Windows clock.
func (p *program) tray(what uintptr) {
	if p.manager.only != "" {
		return
	}
	n := &notifyIcon{window: p.window, id: 1, flags: 7, callback: msgTray, icon: call(pLoadIcon, 0, 32512)}
	n.size = uint32(unsafe.Sizeof(*n))
	tip, _ := syscall.UTF16FromString("voidtile")
	copy(n.tip[:], tip)
	call(pNotifyIcon, what, ptr(n))
}

// watchFile notices when the settings are saved, in any editor. The files that
// they name can be in other folders.
func (p *program) watchFile() {
	runtime.LockOSThread()
	const none = ^uintptr(0)
	known := map[string]int64{}
	changed := func(list []string) (yes bool) {
		for _, one := range list {
			now := stamp(one)
			old, seen := known[one]
			if seen && now == 0 {
				continue // it is just being replaced
			}
			known[one] = now
			yes = yes || seen && now != old
		}
		return yes
	}
	for {
		list := []string{p.path}
		if more := watched.Load(); more != nil {
			list = append(list, *more...)
		}
		handles, folders := []uintptr{p.reread}, map[string]bool{}
		for _, one := range list {
			folder := strings.ToLower(filepath.Dir(one))
			if folders[folder] || len(handles) >= 60 {
				continue
			}
			folders[folder] = true
			if handle := call(pFindFirstChange, wide(folder), 0, 0x10|0x1); handle != none {
				handles = append(handles, handle)
			}
		}
		for again := true; again; {
			if changed(list) {
				call(pPostMessage, p.window, msgReload, 0, 0)
			}
			which := int(uint32(call(pWaitForMany, uintptr(len(handles)), ptr(&handles[0]), 0, 0xFFFFFFFF)))
			if which <= 0 || which >= len(handles) {
				again = false // other files may belong to it now
			} else if call(pFindNextChange, handles[which]) == 0 {
				again = false // the folder is gone
				time.Sleep(time.Second)
			}
			if which >= len(handles) {
				time.Sleep(time.Second)
			}
		}
		for _, handle := range handles[1:] {
			call(pFindCloseChange, handle)
		}
	}
}

// watched are the other files that belong to the settings.
var watched atomic.Pointer[[]string]

func stamp(path string) int64 {
	info, err := os.Stat(path)
	if err != nil {
		return 0
	}
	return info.ModTime().UnixNano()
}
