package main

import (
	"fmt"
	"math"
	"strconv"
	"syscall"
	"time"
	"unsafe"
)

// The settings of Windows itself that a panel can change, for items of the
// type option. They are named windows.something.

var (
	advapi32 = syscall.NewLazyDLL("advapi32.dll")
	powrprof = syscall.NewLazyDLL("powrprof.dll")

	pRegGet         = advapi32.NewProc("RegGetValueW")
	pRegSet         = advapi32.NewProc("RegSetKeyValueW")
	pPowerScheme    = powrprof.NewProc("PowerGetActiveScheme")
	pPowerUse       = powrprof.NewProc("PowerSetActiveScheme")
	pPowerReadAC    = powrprof.NewProc("PowerReadACValueIndex")
	pPowerWriteAC   = powrprof.NewProc("PowerWriteACValueIndex")
	pPowerWriteDC   = powrprof.NewProc("PowerWriteDCValueIndex")
	pPowerMode      = powrprof.NewProc("PowerGetEffectiveOverlayScheme")
	pPowerModeSet   = powrprof.NewProc("PowerSetActiveOverlayScheme")
	pLocalFree      = kernel32.NewProc("LocalFree")
	themeKey        = `Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`
	onOffValues     = []string{"true", "false"}
	minuteValues    = []string{"5", "10", "15", "30", "60", "0"}
	minuteWords     = []string{"5 min", "10", "15", "30", "1 hour", "Never"}
	powerModes      = []string{"saver", "balanced", "fast"}
	powerModeGuids  = map[string]guid{"saver": {0x961cc777, 0x2547, 0x4f9d, [8]byte{0x81, 0x74, 0x7d, 0x86, 0x18, 0x1b, 0x8a, 0x7a}}, "balanced": {}, "fast": {0xded574b5, 0x45a0, 0x4f42, [8]byte{0x87, 0x37, 0x46, 0x34, 0x5c, 0x09, 0xc2, 0x38}}}
	powerVideo      = guid{0x7516b95f, 0xf776, 0x4464, [8]byte{0x8c, 0x53, 0x06, 0x16, 0x7f, 0x40, 0xcc, 0x99}}
	powerVideoOff   = guid{0x3c0bc021, 0xc8a8, 0x4e07, [8]byte{0xa9, 0x73, 0x6b, 0x14, 0xcb, 0xcb, 0x2b, 0x7e}}
	powerSleep      = guid{0x238c9fa8, 0x0aad, 0x41ed, [8]byte{0x83, 0xf4, 0x97, 0xbe, 0x24, 0x2c, 0x8f, 0x20}}
	powerSleepAfter = guid{0x29f6c1db, 0x86da, 0x48c5, [8]byte{0x9f, 0xdb, 0xf2, 0xb6, 0x7b, 0x1f, 0x44, 0xda}}
)

// readNumber gives a number of this user from the registry.
func readNumber(key, name string, otherwise uint32) uint32 {
	value, size := uint32(0), uint32(4)
	if call(pRegGet, 0x80000001, wide(key), wide(name), 0x10, 0, ptr(&value), ptr(&size)) != 0 {
		return otherwise
	}
	return value
}

func writeNumber(key, name string, value uint32) {
	call(pRegSet, 0x80000001, wide(key), wide(name), 4, ptr(&value), 4)
}

// parameter reads one of the older settings of Windows, such as for the mouse.
func parameter(which uintptr) (n uint32) {
	call(pSystemParametersInfo, which, 0, ptr(&n), 0)
	return n
}

// themed changes how Windows and its programs look, and tells them.
func themed(names []string, value uint32) {
	for _, name := range names {
		writeNumber(themeKey, name, value)
	}
	call(pSendNotify, 0xffff, 0x1A, 0, wide("ImmersiveColorSet"))
}

// after gives how many minutes it takes until the screen goes off, or the
// computer sleeps.
func after(part, what guid) string {
	var scheme *guid
	if call(pPowerScheme, 0, ptr(&scheme)) != 0 || scheme == nil {
		return ""
	}
	defer call(pLocalFree, uintptr(unsafe.Pointer(scheme)))
	var seconds uint32
	if call(pPowerReadAC, 0, uintptr(unsafe.Pointer(scheme)), ptr(&part), ptr(&what), ptr(&seconds)) != 0 {
		return ""
	}
	return fmt.Sprint(seconds / 60)
}

func setAfter(part, what guid, minutes string) {
	var scheme *guid
	n, err := strconv.Atoi(minutes)
	if err != nil || call(pPowerScheme, 0, ptr(&scheme)) != 0 || scheme == nil {
		return
	}
	defer call(pLocalFree, uintptr(unsafe.Pointer(scheme)))
	for _, write := range []*syscall.LazyProc{pPowerWriteAC, pPowerWriteDC} { // plugged in, and not
		call(write, 0, uintptr(unsafe.Pointer(scheme)), ptr(&part), ptr(&what), uintptr(n*60))
	}
	call(pPowerUse, 0, uintptr(unsafe.Pointer(scheme)))
}

func turns(name, fact string) option {
	return option{section: "windows", name: name, values: onOffValues,
		now: func(*config) string { return fmt.Sprint(factOf(fact).text != "") },
		set: func(string) { app.toggle(name) }}
}

func percentOf(name string) option {
	return option{section: "windows", name: name, high: 100, unit: "%", live: true,
		now: func(*config) string { return fmt.Sprintf("%.0f", factOf(name).part*100) },
		set: func(value string) { n, _ := strconv.Atoi(value); setFact(name, float64(n)/100) }}
}

var systemOptions []option

// It is filled in here, because these call things that look at the options.
func init() {
	old := func(name string, low, high int, read, write uintptr) option { // the value is given directly
		return option{section: "windows", name: name, low: low, high: high,
			now: func(*config) string { return fmt.Sprint(parameter(read)) },
			set: func(value string) {
				n, _ := strconv.Atoi(value)
				go call(pSystemParametersInfo, write, uintptr(n), 0, 3)
			}} // beside the rest, because it tells every program
	}
	speed := old("mouse_speed", 1, 20, 0x70, 0x71)
	speed.set = func(value string) {
		n, _ := strconv.Atoi(value)
		go call(pSystemParametersInfo, 0x71, 0, uintptr(n), 3)
	}
	delay := old("key_delay", 0, 3, 0x16, 0x17)
	delay.values, delay.choices = []string{"0", "1", "2", "3"}, []string{"Short", "Medium", "Long", "Longest"}
	systemOptions = []option{
		turns("wifi", "wifi_on"), turns("bluetooth", "bluetooth_on"), turns("microphone", "microphone_on"),
		turns("do_not_disturb", "do_not_disturb"), turns("game_mode", "game_mode"),
		percentOf("volume"), percentOf("brightness"),
		{section: "windows", name: "apps", choices: []string{"Light", "Dark"}, values: []string{"1", "0"},
			now: func(*config) string { return fmt.Sprint(readNumber(themeKey, "AppsUseLightTheme", 1)) },
			set: func(value string) {
				n, _ := strconv.Atoi(value)
				themed([]string{"AppsUseLightTheme", "SystemUsesLightTheme"}, uint32(n))
			}},
		{section: "windows", name: "transparency", values: onOffValues,
			now: func(*config) string { return fmt.Sprint(readNumber(themeKey, "EnableTransparency", 1) != 0) },
			set: func(value string) {
				themed([]string{"EnableTransparency"}, map[string]uint32{"true": 1}[value])
			}},
		{section: "windows", name: "power_mode", choices: []string{"Save power", "Balanced", "Fast"}, values: powerModes,
			now: func(*config) string {
				var now guid
				call(pPowerMode, ptr(&now))
				for name, one := range powerModeGuids {
					if one == now {
						return name
					}
				}
				return ""
			},
			set: func(value string) {
				one := powerModeGuids[value]
				if pPowerModeSet.Find() == nil { // it takes the guid itself, which means a pointer to it
					call(pPowerModeSet, ptr(&one))
				}
			}},
		{section: "windows", name: "screen_off", choices: minuteWords, values: minuteValues,
			now: func(*config) string { return after(powerVideo, powerVideoOff) },
			set: func(value string) { setAfter(powerVideo, powerVideoOff, value) }},
		{section: "windows", name: "sleep", choices: minuteWords, values: minuteValues,
			now: func(*config) string { return after(powerSleep, powerSleepAfter) },
			set: func(value string) { setAfter(powerSleep, powerSleepAfter, value) }},
		speed,
		{section: "windows", name: "mouse_precision", values: onOffValues,
			now: func(*config) string {
				var all [3]int32
				call(pSystemParametersInfo, 3, 0, ptr(&all), 0)
				return fmt.Sprint(all[2] != 0)
			},
			set: func(value string) {
				all := [3]int32{}
				if value == "true" {
					all = [3]int32{6, 10, 1}
				}
				go call(pSystemParametersInfo, 4, 0, ptr(&all), 3)
			}},
		old("scroll_lines", 1, 20, 0x68, 0x69),
		delay,
		old("key_speed", 0, 31, 0x0A, 0x0B),
	}
	// How our own things look is remembered beside the settings, see colors.
	systemOptions = append(systemOptions, option{section: "colors", name: "now", choices: []string{"Light", "Dark", "As the wallpaper"}, values: []string{"light", "dark", "auto"},
		now: func(*config) string {
			if remembered.Mode == "" {
				return "auto"
			}
			return remembered.Mode
		},
		set: func(value string) { app.colors(value) }})
	for i := range systemOptions {
		one := &systemOptions[i]
		look, change := one.now, one.set
		name := one.section + "." + one.name
		one.now = func(c *config) string { return lookAgain(name, func() string { return look(c) }) }
		one.set = func(value string) {
			delete(looked, name)
			if pretend.on && one.section == "windows" && !one.live && !harmless[one.name] {
				did(name + " " + value)
				pretendValues[name] = value
				return
			}
			change(value)
			old := looked[name]
			old.at, old.value = time.Now(), value
			looked[name] = old
		}
	}
}

// harmless are those that are only pretended in a test anyway.
var harmless = map[string]bool{"wifi": true, "bluetooth": true, "microphone": true, "do_not_disturb": true, "game_mode": true}

var pretendValues = map[string]string{}

// looked keeps what Windows said for a second: a panel is drawn with each
// movement of the mouse.
var looked = map[string]struct {
	at    time.Time
	value string
}{}

func lookAgain(name string, look func() string) string {
	if value, known := pretendValues[name]; known && pretend.on {
		return value
	}
	old, known := looked[name]
	if !known || time.Since(old.at) > time.Second {
		old.at, old.value = time.Now(), look()
		looked[name] = old
	}
	return old.value
}

func nearest(part float64, o option) string {
	return fmt.Sprint(o.low + int(math.Floor(min(1, max(0, part))*float64(o.high-o.low)+0.5)))
}
