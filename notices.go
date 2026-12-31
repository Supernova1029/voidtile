package main

import (
	"fmt"
	"sort"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
	"time"
	"unsafe"
)

// Two things: the notifications that Windows keeps, and short messages of our
// own, such as Caps Lock is on. Nothing of a notification is stored or sent.

var (
	isListener  = guid{0xFF6123CF, 0x4386, 0x4AA3, [8]byte{0xB7, 0x3D, 0xB8, 0x04, 0xE5, 0xB6, 0x3B, 0x23}}
	idQuiet     = guid{0xF53321FA, 0x34F8, 0x4B7F, [8]byte{0xB9, 0xA3, 0x36, 0x18, 0x77, 0xCB, 0x94, 0xCF}}
	isQuiet     = guid{0x6BFF4732, 0x81EC, 0x4FFB, [8]byte{0xAE, 0x67, 0xB6, 0xC1, 0xBC, 0x29, 0x63, 0x1F}}
	pLayoutOf   = user32.NewProc("GetKeyboardLayout")
	pLocaleInfo = kernel32.NewProc("GetLocaleInfoW")
	pKeyState   = user32.NewProc("GetKeyState")
)

// notice is one notification.
type notice struct {
	id           uint32
	app, appID   string
	title, text  string
	when         int64
	hour, minute int
}

type noticeList struct {
	list   []notice
	denied bool
}

var (
	theNotices     watch[noticeList]
	pretendNotices = []notice{
		{id: 3, app: "Chat", title: "Somebody", text: "Are you coming tonight? We start at eight, and there is food for everybody who brings something to drink"},
		{id: 2, app: "Mail", title: "Your order is on its way", text: "It arrives tomorrow"},
		{id: 1, app: "Store", title: "Updates are ready"},
	}
)

func noticesNow() noticeList {
	if pretend.on {
		if pretend.bare {
			return noticeList{}
		}
		return noticeList{list: pretendNotices}
	}
	return theNotices.get(3*time.Second, readNotices, func(a, b noticeList) bool { return a.denied == b.denied && equalLists(a.list, b.list) })
}

// withNotices asks Windows for what it keeps.
func withNotices(work func(object)) (allowed bool) {
	factory := factoryOf("Windows.UI.Notifications.Management.UserNotificationListener", &isListener)
	if factory == nil {
		return false
	}
	defer release(factory)
	var keeper object
	if ask(factory, 6, ptr(&keeper)); keeper == nil {
		return false
	}
	defer release(keeper)
	var may uint32
	if ask(keeper, 7, ptr(&may)); may == 0 { // nobody asked yet
		var wait object
		ask(keeper, 6, ptr(&wait))
		may = finished(wait)
	}
	if may != 1 {
		return false
	}
	work(keeper)
	return true
}

// noticed has the ones that were read before. Only the thread that reads them
// uses it.
var noticed map[uint32]notice

func readNotices() (all noticeList) {
	next := map[uint32]notice{}
	all.denied = !withNotices(func(keeper object) {
		var work object
		ask(keeper, 10, 1, ptr(&work))
		everyOne(await(work), func(one object) {
			var id uint32
			ask(one, 8, ptr(&id))
			n, known := noticed[id]
			var when int64
			if ask(one, 9, ptr(&when)); !known || n.when != unixTime(when) { // or another one took its place
				n = readNotice(one)
			}
			next[id] = n
			all.list = append(all.list, n)
		})
	})
	noticed = next
	sort.SliceStable(all.list, func(i, j int) bool { return all.list[i].when > all.list[j].when }) // the newest first
	all.list = all.list[:min(len(all.list), 60)]
	return all
}

// unixTime turns the time of Windows into the usual one.
func unixTime(when int64) int64 {
	if when <= 0 {
		return 0
	}
	return time.Unix(0, (when-116444736000000000)*100).Unix()
}

func readNotice(from object) (n notice) {
	var about, inside, visual, words, list object
	ask(from, 8, ptr(&n.id))
	var when int64
	if ask(from, 9, ptr(&when)); when > 0 {
		at := time.Unix(0, (when-116444736000000000)*100)
		n.when, n.hour, n.minute = at.Unix(), at.Hour(), at.Minute()
	}
	if ask(from, 7, ptr(&about)); about != nil {
		n.appID = textFrom(about, 7)
		var show object
		if ask(about, 8, ptr(&show)); show != nil {
			n.app = textFrom(show, 6)
			release(show)
		}
		release(about)
	}
	if ask(from, 6, ptr(&inside)); inside == nil {
		return n
	}
	ask(inside, 8, ptr(&visual))
	release(inside)
	if visual == nil {
		return n
	}
	name := syscall.StringToUTF16("ToastGeneric")
	var kind uintptr
	call(pNewString, ptr(&name[0]), uintptr(len(name)-1), ptr(&kind))
	ask(visual, 9, kind, ptr(&words))
	call(pDelString, kind)
	release(visual)
	if words == nil {
		return n
	}
	ask(words, 11, ptr(&list))
	release(words)
	everyOne(list, func(one object) {
		text := strings.Join(strings.Fields(textFrom(one, 6)), " ")
		if letters := []rune(text); len(letters) > 200 {
			text = string(letters[:200])
		}
		switch {
		case n.title == "":
			n.title = text
		case n.text == "":
			n.text = text
		}
	})
	return n
}

// dismiss takes a notification away, and 0 is all of them.
func dismiss(id uint32) {
	if pretend.on {
		var rest []notice
		for _, one := range pretendNotices {
			if id != 0 && one.id != id {
				rest = append(rest, one)
			}
		}
		pretendNotices = rest
		return
	}
	withObjects(func() {
		withNotices(func(keeper object) {
			if id == 0 {
				ask(keeper, 12)
			} else {
				ask(keeper, 13, uintptr(id))
			}
		})
		theNotices.again()
	})
}

// open goes to the program that a notification came from.
func (n notice) open() {
	if pretend.on {
		did("notice " + n.app)
	} else if n.appID != "" {
		call(pShellExecute, 0, 0, wide(installed{id: n.appID}.path()), 0, 0, 1)
	}
	dismiss(n.id)
}

// Do not disturb is that of Windows itself.
var (
	theQuiet     watch[bool]
	pretendQuiet bool
)

const (
	quietOff = "Microsoft.QuietHoursProfile.Unrestricted"
	quietOn  = "Microsoft.QuietHoursProfile.PriorityOnly"
)

func quietNow() bool {
	if pretend.on {
		return pretendQuiet
	}
	return theQuiet.get(4*time.Second, readQuiet, equal)
}

func withQuiet(work func(object)) {
	var hours object
	if call(pCoCreate, ptr(&idQuiet), 0, 4, ptr(&isQuiet), ptr(&hours)); hours != nil {
		work(hours)
		release(hours)
	}
}

func quietProfile() (name string) {
	withQuiet(func(hours object) {
		var raw *uint16
		ask(hours, 3, ptr(&raw))
		name = textAt(raw)
		call(pCoFree, uintptr(unsafe.Pointer(raw)))
	})
	return name
}

func readQuiet() bool {
	name := quietProfile()
	return name != "" && name != quietOff
}

// switchQuiet turns it on or off, and says what came of it.
func switchQuiet() {
	tell := func(on bool) said {
		return said{kind: "do_not_disturb", icon: "quiet", title: "Do not disturb is " + onOff(on)}
	}
	if pretend.on {
		pretendQuiet = !pretendQuiet
		one := tell(pretendQuiet)
		say(one.kind, one.icon, one.title, "")
		return
	}
	withObjects(func() {
		switching.Lock()
		defer switching.Unlock()
		name := quietOn
		if readQuiet() { // what is known may be old
			name = quietOff
		}
		withQuiet(func(hours object) { ask(hours, 4, wide(name)) })
		theQuiet.again()
		sayLater(tell(readQuiet()))
	})
}

func onOff(on bool) string {
	if on {
		return "on"
	}
	return "off"
}

// said is a short message that goes away by itself.
type said struct {
	kind, icon, title, more string
	until                   time.Time
	head                    string  // where it comes from
	note                    *notice // it is one of Windows
}

var (
	messages     []said // only for the thread of the windows
	messageKinds = []string{"caps_lock", "num_lock", "speakers", "microphone", "keyboard", "charging", "game_mode", "do_not_disturb", "colors", "reload", "notifications"}
)

// say shows a message, if there is a panel for that and the user wants it.
func say(kind, icon, title, more string) {
	show(said{kind: kind, icon: icon, title: title, more: more})
}

func show(new said) {
	c := app.config
	if c == nil || !contains(c.messages, new.kind) || theShell.below {
		return
	}
	unsay()
	for name, conf := range c.panels {
		if !conf.message {
			continue
		}
		rest := messages[:0]
		for _, one := range messages {
			if one.kind != new.kind || new.note != nil { // the newest of a kind is enough
				rest = append(rest, one)
			}
		}
		one := new
		one.until = time.Now().Add(time.Duration(c.messageTime) * time.Millisecond)
		messages = append([]said{one}, rest...)
		messages = messages[:min(len(messages), 8)]
		if p := theShell.show(name, false, rect{}, false); p != nil {
			p.until = one.until
			call(pSetTimer, p.window, panelLook, 100, 0)
			p.fresh()
		}
		return
	}
}

// unsay removes the ones whose time is over, and reports whether there were.
func unsay() bool {
	rest := messages[:0]
	for _, one := range messages {
		if time.Now().Before(one.until) {
			rest = append(rest, one)
		}
	}
	gone := len(rest) != len(messages)
	messages = rest
	return gone
}

// What changes without telling anybody is looked at every two seconds, but
// only if there is a panel for messages.
var changes struct {
	sync.Mutex
	list []said
	busy atomic.Bool
	on   atomic.Bool
}

func (p *program) watchChanges() {
	wants := false
	for _, conf := range p.config.panels {
		wants = wants || conf.message && conf.part == "" // Windows says none of these things
	}
	look := wants && (contains(p.config.messages, "speakers") || contains(p.config.messages, "microphone") || contains(p.config.messages, "keyboard"))
	changes.on.Store(look && !pretend.on)
	watchLocks.Store(wants && (contains(p.config.messages, "caps_lock") || contains(p.config.messages, "num_lock")))
	if !changes.on.Load() || changes.busy.Swap(true) {
		return
	}
	withObjects(func() {
		defer changes.busy.Store(false)
		ends, words := soundEnds(), layoutNow()
		for changes.on.Load() {
			time.Sleep(2 * time.Second)
			var list []said
			next := soundEnds()
			if next[0] != ends[0] && next[0] != "" {
				list = append(list, said{kind: "speakers", icon: "headphones", title: "Sound now comes from", more: next[0]})
			}
			if next[1] != ends[1] && next[1] != "" {
				list = append(list, said{kind: "microphone", icon: "microphone", title: "Microphone in use", more: next[1]})
			}
			if now := layoutNow(); now != "" && now != words {
				if words != "" {
					list = append(list, said{kind: "keyboard", icon: "keyboard", title: "Keyboard layout", more: now})
				}
				words = now
			}
			if ends = next; len(list) > 0 {
				sayLater(list...)
			}
		}
	})
}

// layoutNow names the keyboard layout of the window in use.
func layoutNow() string {
	thread := call(pGetWindowThread, call(pGetForegroundWindow), 0)
	layout := call(pLayoutOf, thread) & 0xffff
	var raw [80]uint16
	if layout == 0 || call(pLocaleInfo, layout, 0x72, ptr(&raw[0]), uintptr(len(raw))) == 0 {
		return ""
	}
	return syscall.UTF16ToString(raw[:])
}

// sayLater is say for what runs beside the thread of the windows.
func sayLater(list ...said) {
	changes.Lock()
	changes.list = append(changes.list, list...)
	changes.Unlock()
	call(pPostMessage, app.window, msgSay, 0, 0)
}

func sayChanges() {
	changes.Lock()
	list := changes.list
	changes.list = nil
	changes.Unlock()
	for _, one := range list {
		show(one)
	}
}

// Caps Lock and Num Lock.
var (
	watchLocks   atomic.Bool
	pretendLocks [2]bool
)

func lockOn(which int) bool {
	if pretend.on {
		return pretendLocks[which]
	}
	return call(pKeyState, []uintptr{0x14, 0x90}[which])&1 != 0
}

func sayLock(which int) {
	name, kind, icon := "Caps Lock", "caps_lock", "capslock"
	if which == 1 {
		name, kind, icon = "Num Lock", "num_lock", "numlock"
	}
	state := "off"
	if lockOn(which) {
		state = "on"
	}
	theShell.fresh()
	say(kind, icon, fmt.Sprintf("%s is %s", name, state), "")
}
