package main

import (
	"fmt"
	"math"
	"sync"
	"syscall"
	"time"
	"unsafe"
)

// What the driver of the graphics card and Windows know about the PC. None of
// it needs an administrator. The libraries are only loaded when an item asks.

var (
	amd           = syscall.NewLazyDLL("atiadlxx.dll")
	pAmdStart     = amd.NewProc("ADL2_Main_Control_Create")
	pAmdSensors   = amd.NewProc("ADL2_New_QueryPMLogData_Get")
	nvidia        = syscall.NewLazyDLL("nvml.dll")
	pNvStart      = nvidia.NewProc("nvmlInit_v2")
	pNvDevice     = nvidia.NewProc("nvmlDeviceGetHandleByIndex_v2")
	pNvHeat       = nvidia.NewProc("nvmlDeviceGetTemperature")
	pdh           = syscall.NewLazyDLL("pdh.dll")
	pPdhOpen      = pdh.NewProc("PdhOpenQueryW")
	pPdhAdd       = pdh.NewProc("PdhAddEnglishCounterW")
	pPdhLook      = pdh.NewProc("PdhCollectQueryData")
	pPdhAll       = pdh.NewProc("PdhGetFormattedCounterArrayW")
	dxva          = syscall.NewLazyDLL("dxva2.dll")
	pScreens      = dxva.NewProc("GetPhysicalMonitorsFromHMONITOR")
	pScreensDone  = dxva.NewProc("DestroyPhysicalMonitors")
	pLightGet     = dxva.NewProc("GetMonitorBrightness")
	pLightSet     = dxva.NewProc("SetMonitorBrightness")
	bluetooth     = syscall.NewLazyDLL("bluetoothapis.dll")
	pBlueFirst    = bluetooth.NewProc("BluetoothFindFirstDevice")
	pBlueNext     = bluetooth.NewProc("BluetoothFindNextDevice")
	pBlueDone     = bluetooth.NewProc("BluetoothFindDeviceClose")
	pBlueRadio    = bluetooth.NewProc("BluetoothFindFirstRadio")
	pBlueRadioEnd = bluetooth.NewProc("BluetoothFindRadioClose")
)

var sensors struct {
	sync.Mutex
	amd     uintptr
	nvidia  uintptr
	started bool
	kept    [][]byte
}

// The numbers of the sensors in the list of AMD.
const (
	amdGraphicsHeat = 28
	amdEdgeHeat     = 8
	amdHeat         = 32
	amdSpeed        = 34
)

func startSensors() {
	if sensors.started {
		return
	}
	sensors.started = true
	if pAmdSensors.Find() == nil && pAmdStart.Find() == nil {
		give := syscall.NewCallback(func(size uintptr) uintptr {
			block := make([]byte, max(int(int32(size)), 1)+8)
			sensors.kept = append(sensors.kept, block)
			return uintptr(unsafe.Pointer(&block[0]))
		})
		if int32(call(pAmdStart, give, 1, ptr(&sensors.amd))) != 0 {
			sensors.amd = 0
		}
	}
	if pNvStart.Find() == nil && int32(call(pNvStart)) == 0 {
		call(pNvDevice, 0, ptr(&sensors.nvidia))
	}
}

func amdSensor(which ...int) (int32, bool) {
	sensors.Lock()
	defer sensors.Unlock()
	startSensors()
	if sensors.amd == 0 {
		return 0, false
	}
	var all struct {
		size int32
		list [256]struct{ ok, value int32 }
	}
	all.size = int32(unsafe.Sizeof(all))
	if int32(call(pAmdSensors, sensors.amd, 0, ptr(&all))) != 0 {
		return 0, false
	}
	for _, one := range which {
		if all.list[one].ok != 0 && all.list[one].value > 0 {
			return all.list[one].value, true
		}
	}
	return 0, false
}

func heat(degrees int32) fact {
	return fact{fmt.Sprintf("%d°C", degrees), min(max(float64(degrees)/100, 0), 1)}
}

func processorHeat() fact {
	if pretend.on {
		if pretend.bare {
			return fact{}
		}
		return heat(41)
	}
	if n, ok := amdSensor(amdHeat); ok {
		return heat(n)
	}
	// Some boards tell it to Windows, in degrees above absolute zero.
	if n := counter(`\Thermal Zone Information(*)\Temperature`, math.Max); n > 280 {
		return heat(int32(n - 273))
	}
	return fact{}
}

func graphicsHeat() fact {
	if pretend.on {
		if pretend.bare {
			return fact{}
		}
		return heat(54)
	}
	if n, ok := amdSensor(amdGraphicsHeat, amdEdgeHeat); ok {
		return heat(n)
	}
	sensors.Lock()
	defer sensors.Unlock()
	if sensors.nvidia != 0 {
		var n uint32
		if int32(call(pNvHeat, sensors.nvidia, 0, ptr(&n))) == 0 {
			return heat(int32(n))
		}
	}
	return fact{}
}

func graphicsUse() fact {
	if pretend.on {
		return percent(0.03)
	}
	return percent(min(counter(`\GPU Engine(*engtype_3D)\Utilization Percentage`, func(a, b float64) float64 { return a + b })/100, 1))
}

var counters struct {
	sync.Mutex
	list map[string]*[2]uintptr
}

// counter asks Windows for one of its measurements, and puts the parts
// together.
func counter(name string, join func(a, b float64) float64) float64 {
	counters.Lock()
	defer counters.Unlock()
	if counters.list == nil {
		counters.list = map[string]*[2]uintptr{}
	}
	at := counters.list[name]
	if at == nil {
		at = &[2]uintptr{}
		counters.list[name] = at
		go func() { // this takes a moment
			var query, one uintptr
			if call(pPdhOpen, 0, 0, ptr(&query))&0xffffffff == 0 {
				call(pPdhAdd, query, wide(name), 0, ptr(&one))
				call(pPdhLook, query)
			}
			counters.Lock()
			at[0], at[1] = query, one
			counters.Unlock()
		}()
	}
	if at[1] == 0 || call(pPdhLook, at[0])&0xffffffff != 0 {
		return 0
	}
	var size, count uint32
	call(pPdhAll, at[1], 0x200, ptr(&size), ptr(&count), 0)
	if size == 0 || size > 4<<20 {
		return 0
	}
	type value struct {
		name   uintptr
		status uint32
		_      uint32
		number float64
	}
	room := make([]value, int(size)/int(unsafe.Sizeof(value{}))+1)
	if call(pPdhAll, at[1], 0x200, ptr(&size), ptr(&count), uintptr(unsafe.Pointer(&room[0])))&0xffffffff != 0 {
		return 0
	}
	all := 0.0
	for _, one := range room[:min(int(count), len(room))] {
		if one.status <= 1 {
			all = join(all, one.number)
		}
	}
	return all
}

// The brightness of the screen. Asking takes long, so that happens beside the
// rest.
var light struct {
	sync.Mutex
	level  float64
	known  bool
	asked  time.Time
	wanted float64
	busy   bool
	look   bool // it is being read right now
	later  bool // what is wanted still has to be done
}

func brightness() fact {
	light.Lock()
	defer light.Unlock()
	if pretend.on {
		if !light.known {
			light.level, light.known = 0.6, true
		}
		return percent(light.level)
	}
	if !light.busy && time.Since(light.asked) > 10*time.Second {
		light.busy, light.look, light.asked = true, true, time.Now()
		screen := primaryMonitor()
		go func() {
			level, ok := 0.0, false
			withScreen(screen, func(one uintptr) {
				var low, now, high uint32
				if call(pLightGet, one, ptr(&low), ptr(&now), ptr(&high)) != 0 && high > low {
					level, ok = float64(now-low)/float64(high-low), true
				}
			})
			if !ok {
				level, ok = laptopLight(-1)
			}
			light.Lock()
			changed := ok != light.known || math.Abs(level-light.level) > 0.005
			later := light.later // the user moved it in the meantime
			if light.known = ok; !later {
				light.level = level
			}
			light.busy, light.look = later, false
			light.Unlock()
			if later {
				keepBrightness(screen)
			}
			if changed {
				call(pPostMessage, app.window, msgFresh, 0, 0)
			}
		}()
	}
	if !light.known {
		return fact{}
	}
	return percent(light.level)
}

func setBrightness(level float64) {
	light.Lock()
	defer light.Unlock()
	light.level, light.wanted, light.asked = level, level, time.Now()
	if light.later = !pretend.on; pretend.on || light.busy {
		return
	}
	light.busy = true
	go keepBrightness(primaryMonitor())
}

// brightnessFresh tells whether what brightness says was seen just now.
func brightnessFresh() bool {
	light.Lock()
	defer light.Unlock()
	return pretend.on || !light.look && time.Since(light.asked) < 10*time.Second
}

// keepBrightness gives the screen what the user wants, until that stays the
// same.
func keepBrightness(screen uintptr) {
	for {
		light.Lock()
		level := light.wanted
		if !light.later {
			light.busy = false
			light.Unlock()
			return
		}
		light.later = false
		light.Unlock()
		done := false
		withScreen(screen, func(one uintptr) {
			var low, now, high uint32
			if call(pLightGet, one, ptr(&low), ptr(&now), ptr(&high)) != 0 && high > low {
				done = call(pLightSet, one, uintptr(low+uint32(level*float64(high-low)+0.5))) != 0
			}
		})
		if !done {
			laptopLight(level)
		}
	}
}

func withScreen(monitor uintptr, work func(uintptr)) {
	var one struct {
		handle uintptr
		about  [128]uint16
	}
	if pScreens.Find() == nil && call(pScreens, monitor, 1, ptr(&one)) != 0 {
		work(one.handle)
		call(pScreensDone, 1, ptr(&one))
	}
}

// laptopLight reads or, from 0 up, changes the light of a built-in screen.
func laptopLight(level float64) (float64, bool) {
	name, _ := syscall.UTF16PtrFromString(`\\.\LCD`)
	file, err := syscall.CreateFile(name, 0xC0000000, 3, nil, 3, 0, 0)
	if err != nil {
		return 0, false
	}
	defer syscall.CloseHandle(file)
	var got uint32
	if level >= 0 {
		n := byte(level*100 + 0.5)
		all := [3]byte{3, n, n}
		return level, syscall.DeviceIoControl(file, 0x23049C, &all[0], 3, nil, 0, &got, nil) == nil
	}
	var all [3]byte
	if syscall.DeviceIoControl(file, 0x230498, nil, 0, &all[0], 3, &got, nil) != nil || got < 3 {
		return 0, false
	}
	n := all[2]
	if powerNow().plugged == 1 {
		n = all[1]
	}
	return float64(n) / 100, true
}

// bluetoothNow gives the names of what is connected, or On.
func bluetoothNow() string {
	if pretend.on {
		if pretend.bare {
			return ""
		}
		return "Headphones"
	}
	if pBlueFirst.Find() != nil {
		return ""
	}
	size, radio := uint32(4), uintptr(0)
	look := call(pBlueRadio, ptr(&size), ptr(&radio))
	if look == 0 {
		return ""
	}
	call(pBlueRadioEnd, look)
	call(pCloseHandle, radio)
	search := struct {
		size                                      uint32
		paired, remembered, unknown, linked, look int32
		times                                     uint8
		radio                                     uintptr
	}{linked: 1}
	search.size = uint32(unsafe.Sizeof(search))
	type device struct {
		size                       uint32
		address                    uint64
		class                      uint32
		linked, remembered, paired int32
		seen, used                 [8]uint16
		name                       [248]uint16
	}
	one := device{}
	one.size = uint32(unsafe.Sizeof(one))
	text := ""
	at := call(pBlueFirst, ptr(&search), ptr(&one))
	if at == 0 {
		return "On"
	}
	for i := 0; i < 8; i++ {
		if one.linked != 0 {
			if text != "" {
				text += ", "
			}
			text += syscall.UTF16ToString(one.name[:])
		}
		if call(pBlueNext, at, ptr(&one))&0xffffffff == 0 {
			break
		}
	}
	call(pBlueDone, at)
	if text == "" {
		return "On"
	}
	return text
}
