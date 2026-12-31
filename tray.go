package main

import (
	"fmt"
	"sort"
	"strings"
	"syscall"
	"time"
	"unsafe"
)

// The icons of programs in the background. Programs send them to the window of
// the taskbar, which they find by its name. This makes a window with the same
// name in front of it. It takes note of the icons and passes everything on, so
// that the taskbar of Windows knows all of it too, and is complete when it
// comes back.

const trayName = "voidtile tray" // tells ours apart from the one of Windows

var (
	shlwapi       = syscall.NewLazyDLL("shlwapi.dll")
	pLockShared   = shlwapi.NewProc("SHLockShared")
	pUnlockShared = shlwapi.NewProc("SHUnlockShared")
	pCopyIcon     = user32.NewProc("CopyIcon")
	pDropIcon     = user32.NewProc("DestroyIcon")
	pAllowMessage = user32.NewProc("ChangeWindowMessageFilterEx")
	pAllowFront   = user32.NewProc("AllowSetForegroundWindow")
	pDoubleTime   = user32.NewProc("GetDoubleClickTime")
	pSendNotify   = user32.NewProc("SendNotifyMessageW")
	pSendTimeout  = user32.NewProc("SendMessageTimeoutW")
)

type trayIcon struct {
	window       uintptr
	id, callback uint32
	own          [16]byte // a name instead of the number, if it has one
	icon         uintptr
	tip, exe     string
	hidden       bool
	version      uint32
	pressed      time.Time
	place        rect // on the screen, when it was last drawn
	named        bool
}

type tray struct {
	window uintptr
	list   []*trayIcon
	from   int // the first icon to show, if there is no room for all
	ours   int // how often the next message about a new taskbar is from us
}

var theTray tray

// trayUse starts or stops it, as the settings want.
func (p *program) trayUse(on bool) {
	t := &theTray
	if on == (t.window != 0) {
		return
	}
	if !on {
		t.end()
		return
	}
	t.window = newWindow("Shell_TrayWnd", trayName, t.handle, wsPopup, exTool|exTop|exNoActivate, rect{0, 0, 0, 0})
	call(pAllowMessage, t.window, wmCopyData, 1, 0)
	t.raise()
	t.askAll(p.newbar)
	// At the start, a lot goes on with the taskbar, and some of the answers may
	// go past us. So ask again when it is quiet.
	call(pSetTimer, p.window, timerTray, 3000, 0)
}

func (t *tray) end() {
	if t.window != 0 {
		call(pDestroyWindow, t.window)
		t.window = 0
	}
	for _, one := range t.list {
		call(pDropIcon, one.icon)
	}
	t.list = nil
}

// askAll lets every program send its icon again, as after a crash of Explorer.
func (t *tray) askAll(newbar uint32) {
	t.ours++
	call(pSendNotify, 0xFFFF, uintptr(newbar), 0, 0)
}

// raise puts ours in front, so that programs find it first.
func (t *tray) raise() {
	if t.window != 0 && call(pFindWindow, wide("Shell_TrayWnd"), 0) != t.window {
		call(pSetWindowPos, t.window, num(-1), 0, 0, 0, 0, posNoSize|posNoMove|posNoActivate)
	}
}

// aside lets work talk to the taskbar of Windows itself.
func (t *tray) aside(work func()) {
	if t.window == 0 {
		work()
		return
	}
	behind := uintptr(1)
	if real := realTaskbar(); real != 0 {
		behind = real // see layer
	}
	call(pSetWindowPos, t.window, behind, 0, 0, 0, 0, posNoSize|posNoMove|posNoActivate)
	work()
	call(pSetWindowPos, t.window, num(-1), 0, 0, 0, 0, posNoSize|posNoMove|posNoActivate)
}

// real finds the taskbar of Windows.
func realTaskbar() uintptr {
	one := uintptr(0)
	for {
		if one = call(pFindWindowEx, 0, one, wide("Shell_TrayWnd"), 0); one == 0 || textOf(one) != trayName {
			return one
		}
	}
}

const wmCopyData = 0x004A

type parcel struct {
	kind uintptr
	size uint32
	data unsafe.Pointer
}

// trayParcel is what Shell_NotifyIcon sends. The numbers of windows and icons
// have 32 bits in it, also from programs with 64.
type trayParcel struct {
	mark, what              uint32
	size, window, id, flags uint32
	callback, icon          uint32
	tip                     [128]uint16
	state, mask             uint32
	info                    [256]uint16
	version                 uint32
	title                   [64]uint16
	look                    uint32
	own                     [16]byte
}

func (t *tray) handle(window uintptr, id uint32, w, l uintptr) uintptr {
	switch {
	case id == wmCopyData && l != 0:
		var from *parcel
		*(*uintptr)(unsafe.Pointer(&from)) = l
		return t.receive(from, w, l)
	case id == 0x0111 || id >= 0x0400 && id < 0xC000: // something for the taskbar itself
		if real := realTaskbar(); real != 0 {
			call(pPostMessage, real, uintptr(id), w, l)
			return 0
		}
	}
	return otherwise(window, id, w, l)
}

func (t *tray) receive(from *parcel, w, l uintptr) uintptr {
	real := realTaskbar()
	pass := func() (answer uintptr) {
		if real != 0 {
			call(pSendTimeout, real, wmCopyData, w, l, 2, 3000, ptr(&answer))
		}
		return answer
	}
	switch {
	case from.kind == 1 && from.data != nil && from.size >= uint32(unsafe.Offsetof(trayParcel{}.state)):
		var one trayParcel // older programs send less
		copy(unsafe.Slice((*byte)(unsafe.Pointer(&one)), unsafe.Sizeof(one)), unsafe.Slice((*byte)(from.data), from.size))
		if one.mark != 0x34753423 {
			break
		}
		answer := pass()
		if one.what == 1 && answer != 0 && one.flags&3 == 3 && t.find(uintptr(one.window), one.id, one.name()) == nil {
			one.what = 0 // it didn't send its icon again, but Windows has it
		}
		if t.note(&one) {
			// Windows says no to an icon that it already has, but we didn't.
			answer = 1
		}
		return answer
	case from.kind == 3 && from.data != nil && from.size >= 40: // where is my icon?
		ask := (*[10]uint32)(from.data)
		icon := t.find(uintptr(ask[4]), ask[5], [16]byte(unsafe.Slice((*byte)(unsafe.Pointer(&ask[6])), 16)))
		if icon == nil || icon.place.empty() {
			return pass()
		}
		if ask[1] == 1 {
			return uintptr(uint32(uint16(icon.place.left)) | uint32(uint16(icon.place.top))<<16)
		}
		return uintptr(uint32(uint16(icon.place.width())) | uint32(uint16(icon.place.height()))<<16)
	case from.kind == 0 && from.data != nil && from.size >= 60:
		return t.appBar(from)
	}
	return pass()
}

// appBar does what a program asks about the places at the edges. The answer
// goes into memory that only we can open, so it can't just be passed on.
func (t *tray) appBar(from *parcel) (answer uintptr) {
	raw := (*[16]uint32)(from.data)
	data := appBar{window: uintptr(raw[1]), callback: raw[2], edge: raw[3], area: rect{int32(raw[4]), int32(raw[5]), int32(raw[6]), int32(raw[7])}, l: uintptr(raw[8]) | uintptr(raw[9])<<32}
	what, shared, process := raw[10], uintptr(raw[12])|uintptr(raw[13])<<32, uintptr(raw[14])
	if realTaskbar() == 0 {
		return 0
	}
	answer = appBarMessage(what, &data) // which goes past ours
	if shared == 0 {
		return answer
	}
	var room unsafe.Pointer
	*(*uintptr)(unsafe.Pointer(&room)) = call(pLockShared, shared, process)
	if room == nil {
		return answer
	}
	back := (*[8]uint32)(room)
	back[3] = data.edge
	for i, n := range []int32{data.area.left, data.area.top, data.area.right, data.area.bottom} {
		back[4+i] = uint32(n)
	}
	call(pUnlockShared, uintptr(room))
	return answer
}

func (t *tray) find(window uintptr, id uint32, own [16]byte) *trayIcon {
	for _, one := range t.list {
		if own != [16]byte{} && one.own == own || one.window == window && one.id == id && !one.named {
			return one
		}
	}
	return nil
}

func (from *trayParcel) name() (own [16]byte) {
	if from.flags&0x20 != 0 {
		own = from.own
	}
	return own
}

// note keeps what a program sent about its icon, and reports whether that
// makes sense.
func (t *tray) note(from *trayParcel) bool {
	window, own := uintptr(from.window), from.name()
	one := t.find(window, from.id, own)
	switch from.what {
	case 0, 1:
		if one == nil {
			if from.what == 1 || window == 0 || processOf(window) == ourProcess {
				return false
			}
			one = &trayIcon{exe: programOf(processOf(window)), own: own, named: own != [16]byte{}}
			t.list = append(t.list, one)
		}
		if window != 0 { // with a name, that may be left out
			one.window, one.id = window, from.id
		}
		if from.flags&1 != 0 {
			one.callback = from.callback
		}
		if from.flags&2 != 0 {
			// The program may throw its own away right after this.
			old := one.icon
			if one.icon = call(pCopyIcon, uintptr(from.icon)); old != 0 {
				call(pDropIcon, old)
			}
		}
		if from.flags&4 != 0 {
			one.tip = syscall.UTF16ToString(from.tip[:])
		}
		if from.flags&8 != 0 && from.mask&1 != 0 {
			one.hidden = from.state&1 != 0
		}
	case 2:
		if one == nil {
			return false
		}
		t.drop(one)
	case 4:
		if one == nil {
			return false
		}
		one.version = from.version
		return true
	default:
		return one != nil
	}
	t.fresh()
	return true
}

// fresh shows a change, also in a panel if one with the icons is open.
func (t *tray) fresh() {
	for _, p := range theShell.open {
		if p.has("tray") {
			theShell.fresh()
			return
		}
	}
	if app.bar != nil {
		app.bar.redraw()
	}
}

func (t *tray) drop(which *trayIcon) {
	for i, one := range t.list {
		if one == which {
			t.list = append(t.list[:i], t.list[i+1:]...)
			call(pDropIcon, one.icon)
			return
		}
	}
}

// shown lists the icons for an item. The ones of programs that crashed go.
func (t *tray) shown(it *item) (list []*trayIcon) {
	for i := len(t.list) - 1; i >= 0; i-- {
		if !isTrue(pIsWindow, t.list[i].window) {
			t.drop(t.list[i])
		}
	}
	for _, one := range t.list {
		name := strings.TrimSuffix(strings.ToLower(one.exe), ".exe")
		if one.hidden || one.icon == 0 || holds(it.hide, name) || holds(it.hide, name+".exe") {
			continue
		}
		list = append(list, one)
	}
	place := func(one *trayIcon) int {
		name := strings.TrimSuffix(strings.ToLower(one.exe), ".exe")
		for i, first := range it.first {
			if strings.TrimSuffix(strings.ToLower(first), ".exe") == name {
				return i
			}
		}
		return len(it.first)
	}
	sort.SliceStable(list, func(a, b int) bool { return place(list[a]) < place(list[b]) })
	return list
}

const (
	leftButton = iota
	rightButton
	middleButton
)

// press tells a program that its icon was clicked, the way the taskbar does.
func (one *trayIcon) press(which int) {
	if !isTrue(pIsWindow, one.window) {
		theTray.drop(one)
		return
	}
	at := cursor()
	tell := func(what uint32) {
		if one.version >= 4 {
			call(pSendNotify, one.window, uintptr(one.callback), uintptr(uint32(uint16(at.x))|uint32(uint16(at.y))<<16), uintptr(what&0xffff|one.id<<16))
		} else {
			call(pSendNotify, one.window, uintptr(one.callback), uintptr(one.id), uintptr(what))
		}
	}
	call(pAllowFront, uintptr(processOf(one.window))) // for its menu
	tell(wmMouseMove)
	switch which {
	case leftButton:
		if time.Since(one.pressed) < time.Duration(call(pDoubleTime))*time.Millisecond {
			one.pressed = time.Time{}
			tell(0x0203)
			tell(wmLeftUp)
			return
		}
		one.pressed = time.Now()
		tell(wmLeftDown)
		tell(wmLeftUp)
		if one.version >= 3 {
			tell(0x0400) // chosen
		}
	case rightButton:
		tell(0x0204)
		tell(wmRightUp)
		if one.version >= 3 {
			tell(0x007B) // its menu
		}
	case middleButton:
		tell(0x0207)
		tell(wmMiddleUp)
	}
}

// step is the room of one icon.
func (p *pen) trayStep(it *item) int32 {
	size := scaled(16)
	if it.iconSize > 0 {
		size = it.iconSize * dots() / 72
	}
	return size + scaled(10)
}

func (p *pen) tray(it *item, r rect) {
	step := p.trayStep(it)
	from, end := r.left+it.room(), r.right
	if p.upright {
		from, end = r.top+it.room(), r.bottom
	}
	size := step - scaled(10)
	place := point{}
	if p.panel == nil && theBar != nil {
		on := outerRect(theBar.window)
		place = point{on.left, on.top}
	} else if p.panel != nil {
		place = point{p.panel.body.left, p.panel.body.top}
	}
	next := func() rect {
		x, y := r.middle()
		at := rect{from, y - step/2, from + step, y - step/2 + step}
		if p.upright {
			at = rect{x - step/2, from, x - step/2 + step, from + step}
		}
		from += step
		return at
	}
	places := int((end - from) / step)
	if it.shown > 0 {
		places = min(places, it.shown)
	}
	list, others := theTray.part(theTray.shown(it), places)
	for _, one := range list {
		at := next()
		x, y := at.middle()
		p.c.icon(one.icon, x-size/2, y-size/2, size)
		one.place = rect{at.left + place.x, at.top + place.y, at.right + place.x, at.bottom + place.y}
		p.spot(it, at, spot{act: one.press})
	}
	if others > 0 {
		at, count := next(), len(list)
		text, _, _, _ := p.colours(it)
		if sign := p.sign(it); sign != "" {
			font, _ := p.signs(it, 1.4)
			p.c.text(at, sign, font, blend(p.under(it), text, 150), textCentre)
		} else {
			p.c.text(at, fmt.Sprintf("+%d", others), p.font(it, 0.8), text, textCentre)
		}
		p.spot(it, at, spot{act: func(int) {
			theTray.from += max(1, count)
			theTray.fresh()
		}})
	}
}

// part gives the icons for so many places. If that isn't all of them, the last
// place is for the number of the others, and a click on it goes on to those.
func (t *tray) part(all []*trayIcon, places int) (list []*trayIcon, others int) {
	if len(all) <= places {
		t.from = 0
		return all, 0
	}
	for _, one := range all {
		one.place = rect{} // it isn't to be seen
	}
	if t.from >= len(all) {
		t.from = 0
	}
	list = all[t.from:min(len(all), t.from+max(places-1, 0))]
	return list, len(all) - len(list)
}
