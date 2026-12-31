package main

import (
	"context"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"time"
	"unsafe"
)

// fact is something that items can show: words, and for some also how full it
// is, from 0 to 1.
type fact struct {
	text string
	part float64
}

var factCache = map[string]struct {
	at time.Time
	fact
}{}

// facts lists what can stand between { and } in the text of an item.
var facts = map[string]func() fact{
	"cpu": func() fact {
		var idle, kernel, user int64
		call(pGetSystemTimes, ptr(&idle), ptr(&kernel), ptr(&user))
		all := kernel + user
		if all > cpuLast[1] {
			cpuPart = 1 - float64(idle-cpuLast[0])/float64(all-cpuLast[1])
		}
		cpuLast = [2]int64{idle, all}
		return percent(cpuPart)
	},
	"ram":      func() fact { _, used, all := memoryNow(); return percent(used / all) },
	"ram_used": func() fact { _, used, all := memoryNow(); return fact{size(used), used / all} },
	"ram_free": func() fact { _, used, all := memoryNow(); return fact{size(all - used), 1 - used/all} },
	"disk":     func() fact { free, all := diskNow(); return percent(1 - free/all) },
	"disk_free": func() fact {
		free, all := diskNow()
		return fact{size(free), free / all}
	},
	"battery": func() fact {
		if p := powerNow(); p.percent <= 100 && p.flags&128 == 0 {
			return percent(float64(p.percent) / 100)
		}
		return fact{}
	},
	"charging": func() fact {
		if p := powerNow(); p.plugged == 1 && p.percent <= 100 && p.flags&128 == 0 {
			return fact{"+", 1}
		}
		return fact{}
	},
	"volume": func() fact {
		s, ok := readSound()
		if !ok {
			return fact{}
		}
		if s.muted {
			return fact{"0", 0}
		}
		return percent(s.level)
	},
	"brightness": brightness,
	"cpu_temp":   processorHeat,
	"cpu_speed": func() fact {
		if n, ok := amdSensor(amdSpeed); ok && !pretend.on {
			return fact{fmt.Sprintf("%.1f GHz", float64(n)/1000), min(float64(n)/5000, 1)}
		}
		return fact{}
	},
	"gpu":       graphicsUse,
	"gpu_temp":  graphicsHeat,
	"disk_used": func() fact { free, all := diskNow(); return fact{size(all - free), 1 - free/all} },
	"network":   func() fact { return fact{networkName(), 0} },
	"bluetooth": func() fact { return fact{bluetoothNow(), 0} },
	"system":    func() fact { return fact{systemName(), 0} },
	"title": func() fact {
		if t := app.manager.find(inUse()); t != nil {
			return fact{t.title, 0}
		}
		return fact{}
	},
	"app": func() fact {
		if t := app.manager.find(inUse()); t != nil {
			return fact{strings.TrimSuffix(t.exe, filepath.Ext(t.exe)), 0}
		}
		return fact{}
	},
	"workspace": func() fact { return fact{fmt.Sprint(app.manager.workspace), 0} },
	"user":      func() fact { return fact{pretended("Sam", os.Getenv("USERNAME")), 0} },
	"computer":  func() fact { return fact{pretended("PC", os.Getenv("COMPUTERNAME")), 0} },
	"uptime": func() fact {
		up := time.Duration(call(pGetTickCount)) * time.Millisecond
		return fact{fmt.Sprintf("%d:%02d", int(up.Hours()), int(up.Minutes())%60), 0}
	},
	"uptime_words": func() fact {
		up := time.Duration(call(pGetTickCount)) * time.Millisecond
		return fact{spoken(up), 0}
	},
	"playing": func() fact {
		if nowPlaying().on {
			return fact{"yes", 1}
		}
		return fact{}
	},
	"muted": func() fact {
		if s, ok := readSound(); ok && s.muted {
			return fact{"yes", 1}
		}
		return fact{}
	},
	"wifi_on":        func() fact { return yes(radiosNow().wifiOn) },
	"bluetooth_on":   func() fact { return yes(radiosNow().blueOn) },
	"microphone_on":  func() fact { muted, ok := microphoneMuted(); return yes(ok && !muted) },
	"game_mode":      func() fact { return yes(gameMode) },
	"do_not_disturb": func() fact { return yes(quietNow()) },
	"light":          func() fact { return yes(app.config.light) },
	"caps_lock":      func() fact { return yes(lockOn(0)) },
	"num_lock":       func() fact { return yes(lockOn(1)) },
	"notifications":  func() fact { return amount(len(noticesNow().list)) },
	"networks":       func() fact { return amount(len(networksNow().list)) },
	"devices":        func() fact { return amount(len(devicesNow())) },
	"song":           func() fact { return fact{nowPlaying().title, 0} },
	"album":          func() fact { return fact{nowPlaying().album, 0} },
	"player":         func() fact { return fact{nowPlaying().player, 0} },
	"song_at": func() fact {
		now := nowPlaying()
		if now.title == "" {
			return fact{}
		}
		return fact{minutes(now.at), 0}
	},
	"song_length": func() fact {
		now := nowPlaying()
		if now.length <= 0 {
			return fact{}
		}
		return fact{minutes(now.length), 0}
	},
	"artist": func() fact { return fact{nowPlaying().artist, 0} },
	"song_time": func() fact {
		now := nowPlaying()
		if now.length <= 0 {
			return fact{}
		}
		return fact{minutes(now.at) + " / " + minutes(now.length), min(1, now.at.Seconds()/now.length.Seconds())}
	},
}

// Those that change by an event, so nobody has to look now and then.
var quiet = map[string]bool{"title": true, "app": true, "workspace": true, "user": true, "computer": true, "system": true, "game_mode": true, "light": true, "caps_lock": true, "num_lock": true}

// live facts are known already, so there is nothing to keep.
var live = map[string]bool{"wifi_on": true, "bluetooth_on": true, "game_mode": true, "do_not_disturb": true, "light": true, "caps_lock": true, "num_lock": true, "notifications": true, "networks": true, "devices": true}

// pretended keeps what is private out of the pictures of a test.
func pretended(other, real string) string {
	if pretend.on {
		return other
	}
	return real
}

func yes(on bool) fact {
	if on {
		return fact{"yes", 1}
	}
	return fact{}
}

func amount(n int) fact {
	if n == 0 {
		return fact{}
	}
	return fact{fmt.Sprint(n), 1}
}

var (
	cpuLast [2]int64
	cpuPart float64
)

// inUse is the window in front, or the one before if a panel is open.
func inUse() uintptr {
	front := inFront()
	for _, p := range theShell.open {
		if p.window == front {
			return p.before
		}
	}
	return front
}

// slow facts cost some time to find out, and don't change that often.
var slow = map[string]time.Duration{"bluetooth": 10 * time.Second, "network": 5 * time.Second, "gpu": time.Second, "gpu_temp": 2 * time.Second, "cpu_temp": 2 * time.Second, "cpu_speed": time.Second, "cpu": 900 * time.Millisecond, "disk": 10 * time.Second, "disk_free": 10 * time.Second, "disk_used": 10 * time.Second}

// spoken writes a time in words, such as 1 hour, 23 minutes.
func spoken(d time.Duration) string {
	text := ""
	add := func(n int, word string) {
		if n == 0 {
			return
		}
		if text != "" {
			text += ", "
		}
		if text += fmt.Sprintf("%d %s", n, word); n != 1 {
			text += "s"
		}
	}
	all := int(d.Minutes())
	add(all/1440, "day")
	add(all/60%24, "hour")
	if all < 1440 {
		add(all%60, "minute")
	}
	if text == "" {
		return "a moment"
	}
	return text
}

// systemName gives Windows 10 or Windows 11.
func systemName() string {
	var about struct {
		size, major, minor, build, platform uint32
		rest                                [260]byte
	}
	about.size = uint32(unsafe.Sizeof(about))
	call(syscall.NewLazyDLL("ntdll.dll").NewProc("RtlGetVersion"), ptr(&about))
	if about.build >= 22000 {
		return "Windows 11"
	}
	return "Windows 10"
}

func percent(part float64) fact { return fact{fmt.Sprintf("%.0f", part*100), part} }

func minutes(d time.Duration) string {
	return fmt.Sprintf("%d:%02d", int(d.Minutes()), int(d.Seconds())%60)
}

func size(bytes float64) string {
	if gigabytes := bytes / (1 << 30); gigabytes < 100 {
		return fmt.Sprintf("%.1f GB", gigabytes)
	} else {
		return fmt.Sprintf("%.0f GB", gigabytes)
	}
}

func memoryNow() (load uint32, used, all float64) {
	var m struct {
		size, load uint32
		all, free  uint64
		rest       [5]uint64
	}
	m.size = uint32(unsafe.Sizeof(m))
	call(pGlobalMemory, ptr(&m))
	return m.load, float64(m.all - m.free), max(1, float64(m.all))
}

func diskNow() (free, all float64) {
	var mine, total, left uint64
	call(pGetDiskSpace, 0, ptr(&mine), ptr(&total), ptr(&left))
	return float64(left), max(1, float64(total))
}

type powerState struct {
	plugged, flags, percent, saver uint8
	left, all                      uint32
}

func powerNow() powerState {
	var p powerState
	call(pGetSystemPower, ptr(&p))
	return p
}

func factOf(name string) fact {
	old, known := factCache[name]
	if known && time.Since(old.at) < max(400*time.Millisecond, slow[name]) && !quiet[name] && !live[name] && (old.text != "" || slow[name] == 0) {
		return old.fact
	}
	now := facts[name]()
	old.at, old.fact = time.Now(), now
	factCache[name] = old
	return now
}

var factPlace = regexp.MustCompile(`\{([a-z_]+)(?::([^}|]*))?(?:\|([^}]*))?\}`)

// checkText reports a name between { and } that doesn't exist.
func checkText(text string) error {
	for _, match := range factPlace.FindAllStringSubmatch(text, -1) {
		if _, known := facts[match[1]]; !known && match[1] != "time" && match[1] != "clock" && match[1] != "output" {
			return fmt.Errorf("doesn't know {%s}", match[1])
		}
	}
	return nil
}

// expand fills in a text. It is empty if the first thing it asks for is, so
// that an item can hide.
func (c *config) expand(it *item, text string) string {
	first, hidden := true, false
	text = factPlace.ReplaceAllStringFunc(text, func(all string) string {
		match := factPlace.FindStringSubmatch(all)
		value := ""
		switch match[1] {
		case "time":
			pattern := match[2]
			if pattern == "" {
				pattern = "%H:%M"
			}
			value = clockText(pattern, time.Now())
		case "clock":
			value = clockText(c.clock, time.Now())
		case "output":
			value = outputOf(it)
			if n, err := strconv.Atoi(match[2]); err == nil { // only one line of it
				lines := strings.Split(value, "\n")
				if value = ""; n >= 1 && n <= len(lines) {
					value = strings.TrimSpace(lines[n-1])
				}
			}
		default:
			value = factOf(match[1]).text
			if yes, no, two := strings.Cut(match[2], ","); two { // one thing or the other
				if value == "" {
					value = strings.TrimSpace(no)
				} else {
					value = strings.TrimSpace(yes)
				}
			}
		}
		if value == "" {
			value = match[3] // what to say instead
		}
		hidden = hidden || first && value == ""
		first = false
		return value
	})
	if hidden {
		return ""
	}
	return strings.ReplaceAll(text, `\n`, "\n")
}

// outputs has what the commands of items printed last.
var outputs struct {
	sync.Mutex
	list map[string]*output
}

type output struct {
	text string
	at   time.Time
	busy bool
}

// outputOf gives what the command of an item printed, and runs it again beside
// the rest when it is time.
func outputOf(it *item) string {
	outputs.Lock()
	defer outputs.Unlock()
	if outputs.list == nil {
		outputs.list = map[string]*output{}
	}
	o := outputs.list[it.run]
	if o == nil {
		o = &output{}
		outputs.list[it.run] = o
	}
	if every := time.Duration(it.every) * time.Second; !o.busy && it.run != "" && (o.at.IsZero() || time.Since(o.at) >= every-200*time.Millisecond) {
		o.busy = true
		go func(line string) {
			limit, stop := context.WithTimeout(context.Background(), 20*time.Second)
			defer stop()
			work := exec.CommandContext(limit, "cmd.exe")
			work.SysProcAttr = &syscall.SysProcAttr{HideWindow: true, CreationFlags: 0x08000000, CmdLine: `cmd.exe /s /c "` + line + `"`}
			work.WaitDelay = time.Second // what it started may still hold the line
			raw, problem := work.Output()
			if len(raw) > 2000 {
				raw = raw[:2000]
			}
			outputs.Lock()
			if text := strings.TrimSpace(strings.ReplaceAll(string(raw), "\r", "")); problem == nil || o.text == "" {
				o.text = text
			}
			o.at, o.busy = time.Now(), false
			if again := every - time.Minute; problem != nil && again > 0 {
				o.at = o.at.Add(-again) // it failed, so don't wait that long
			}
			outputs.Unlock()
			call(pPostMessage, app.window, msgFresh, 0, 0)
		}(it.run)
	}
	return o.text
}
