package main

import (
	"fmt"
	"sort"
	"strings"
	"sync"
	"syscall"
	"time"
	"unsafe"
)

// Wi-Fi and Bluetooth: what there is, and connecting to it. Passwords are left
// to Windows. This program never sees them.

var (
	wlan         = syscall.NewLazyDLL("wlanapi.dll")
	pWlanOpen    = wlan.NewProc("WlanOpenHandle")
	pWlanClose   = wlan.NewProc("WlanCloseHandle")
	pWlanCards   = wlan.NewProc("WlanEnumInterfaces")
	pWlanScan    = wlan.NewProc("WlanScan")
	pWlanList    = wlan.NewProc("WlanGetAvailableNetworkList")
	pWlanConnect = wlan.NewProc("WlanConnect")
	pWlanLeave   = wlan.NewProc("WlanDisconnect")
	pWlanFree    = wlan.NewProc("WlanFreeMemory")

	isRadios   = guid{0x5FB6A12E, 0x67CB, 0x46AE, [8]byte{0xAA, 0xE9, 0x65, 0x91, 0x9F, 0x86, 0xEF, 0xF4}}
	isTopology = guid{0x2A07407E, 0x6497, 0x4A18, [8]byte{0x97, 0x87, 0x32, 0xF7, 0x9B, 0xD0, 0xD9, 0x8F}}
	isKernel   = guid{0x28F54685, 0x06FD, 0x11D2, [8]byte{0xB2, 0x7A, 0x00, 0xA0, 0xC9, 0x22, 0x31, 0x96}}
	setBlue    = guid{0x7FA06C40, 0xB8F6, 0x4C7E, [8]byte{0x85, 0x56, 0xE8, 0xC3, 0x3A, 0x12, 0xE5, 0x4D}}
)

// factoryOf gives the part of a newer class that has its general functions.
func factoryOf(name string, which *guid) object {
	raw := syscall.StringToUTF16(name)
	var text uintptr
	call(pNewString, ptr(&raw[0]), uintptr(len(raw)-1), ptr(&text))
	defer call(pDelString, text)
	var factory object
	call(pRoFactory, text, ptr(which), ptr(&factory))
	return factory
}

// finished waits like await, for work whose answer is a number.
func finished(work object) (answer uint32) {
	if work == nil {
		return 0
	}
	defer release(work)
	var info object
	if ask(work, 0, ptr(&isAsyncInfo), ptr(&info)); info == nil {
		return 0
	}
	defer release(info)
	for i := 0; i < 500; i++ {
		var state int32
		if ask(info, 7, ptr(&state)); state != 0 {
			if state == 1 {
				ask(work, 8, ptr(&answer))
			}
			return answer
		}
		time.Sleep(10 * time.Millisecond)
	}
	return 0
}

// textFrom reads a text that one of these objects has.
func textFrom(o object, which int) string {
	var s uintptr
	if ask(o, which, ptr(&s)); s == 0 {
		return ""
	}
	defer call(pDelString, s)
	var raw *uint16
	result, _, _ := pRawString.Call(s, 0)
	*(*uintptr)(unsafe.Pointer(&raw)) = result
	return textAt(raw)
}

// everyOne goes through a list of such objects.
func everyOne(list object, work func(object)) {
	if list == nil {
		return
	}
	defer release(list)
	var count uint32
	ask(list, 7, ptr(&count))
	for i := uint32(0); i < min(count, 500); i++ {
		var one object
		if ask(list, 6, uintptr(i), ptr(&one)); one != nil {
			work(one)
			release(one)
		}
	}
}

// radios tells which of them are on. Missing ones are neither on nor off.
type radios struct{ wifi, wifiOn, blue, blueOn bool }

var (
	theRadios     watch[radios]
	pretendRadios = radios{true, true, true, true}
)

const (
	radioWifi = 1
	radioBlue = 3
)

func radiosNow() radios {
	if pretend.on {
		return pretendRadios
	}
	return theRadios.get(4*time.Second, readRadios, equal)
}

func eachRadio(work func(radio object, kind int32)) {
	factory := factoryOf("Windows.Devices.Radios.Radio", &isRadios)
	if factory == nil {
		return
	}
	defer release(factory)
	var list object
	ask(factory, 6, ptr(&list))
	everyOne(await(list), func(one object) {
		var kind int32
		ask(one, 11, ptr(&kind))
		work(one, kind)
	})
}

func readRadios() (all radios) {
	eachRadio(func(radio object, kind int32) {
		var state int32
		ask(radio, 9, ptr(&state))
		switch kind {
		case radioWifi:
			all.wifi, all.wifiOn = true, all.wifiOn || state == 1
		case radioBlue:
			all.blue, all.blueOn = true, all.blueOn || state == 1
		}
	})
	return all
}

// switching lets a second click wait for the first.
var switching sync.Mutex

// switchRadio turns Wi-Fi or Bluetooth on or off.
func switchRadio(kind int32) {
	if pretend.on {
		if kind == radioBlue {
			pretendRadios.blueOn = !pretendRadios.blueOn
		} else {
			pretendRadios.wifiOn = !pretendRadios.wifiOn
		}
		return
	}
	withObjects(func() {
		switching.Lock()
		defer switching.Unlock()
		now := readRadios() // what is known may be old
		on := !now.wifiOn
		if kind == radioBlue {
			on = !now.blueOn
		}
		if factory := factoryOf("Windows.Devices.Radios.Radio", &isRadios); factory != nil {
			var may object
			ask(factory, 9, ptr(&may))
			finished(may)
			release(factory)
		}
		eachRadio(func(radio object, which int32) {
			if which == kind {
				state := uintptr(2)
				if on {
					state = 1
				}
				var work object
				ask(radio, 6, state, ptr(&work))
				finished(work)
			}
		})
		theRadios.again()
		theNetworks.again()
		theDevices.again()
	})
}

// network is a Wi-Fi network in reach.
type network struct {
	name, profile       string
	strength            int32 // part of 100
	locked, on, waiting bool
}

type networkList struct {
	list   []network
	denied bool // Windows wants the user to allow it first
}

var (
	theNetworks     watch[networkList]
	pretendNetworks = []network{{name: "Home", profile: "Home", strength: 92, locked: true, on: true}, {name: "Phone of a friend", profile: "Phone", strength: 71, locked: true}, {name: "Neighbour", strength: 48, locked: true}, {name: "Library", strength: 22}}
	joining         struct {
		sync.Mutex
		name  string
		since time.Time
	}
)

func networksNow() networkList {
	if pretend.on {
		if pretend.bare || !pretendRadios.wifiOn {
			return networkList{}
		}
		return networkList{list: pretendNetworks}
	}
	return theNetworks.get(4*time.Second, readNetworks, func(a, b networkList) bool {
		return a.denied == b.denied && equalLists(a.list, b.list)
	})
}

type wlanCard struct {
	id    guid
	about [256]uint16
	state uint32
}

type wlanNetwork struct {
	profile     [256]uint16
	nameSize    uint32
	name        [32]byte
	kind, count uint32
	can, why    uint32
	kinds       [10]uint32
	strength    uint32
	locked      uint32
	auth, code  uint32
	flags, rest uint32
}

// withCards does something with each Wi-Fi card.
func withCards(work func(handle uintptr, card *guid)) {
	if pWlanOpen.Find() != nil {
		return
	}
	var version uint32
	var handle uintptr
	if call(pWlanOpen, 2, 0, ptr(&version), ptr(&handle)) != 0 {
		return
	}
	defer call(pWlanClose, handle, 0)
	var list *struct {
		count, at uint32
		cards     [16]wlanCard
	}
	if call(pWlanCards, handle, 0, ptr(&list)) != 0 || list == nil {
		return
	}
	defer call(pWlanFree, uintptr(unsafe.Pointer(list)))
	for i := uint32(0); i < min(list.count, 16); i++ {
		card := list.cards[i].id
		work(handle, &card)
	}
}

var scanned time.Time // only for the one that reads the networks

func readNetworks() (all networkList) {
	scan := time.Since(scanned) > 20*time.Second
	if scan {
		scanned = time.Now()
	}
	best := map[string]network{}
	withCards(func(handle uintptr, card *guid) {
		if scan {
			call(pWlanScan, handle, ptr(card), 0, 0, 0)
		}
		var list *struct {
			count, at uint32
			networks  [1]wlanNetwork
		}
		if answer := call(pWlanList, handle, ptr(card), 0, 0, ptr(&list)); answer != 0 || list == nil {
			all.denied = all.denied || answer&0xffffffff == 5
			return
		}
		defer call(pWlanFree, uintptr(unsafe.Pointer(list)))
		for _, one := range unsafe.Slice(&list.networks[0], min(list.count, 200)) {
			name := string(one.name[:min(one.nameSize, 32)])
			if name == "" {
				continue // it doesn't want to be seen
			}
			next := network{name: name, profile: syscall.UTF16ToString(one.profile[:]), strength: int32(one.strength), locked: one.locked != 0, on: one.flags&1 != 0}
			old := best[name]
			if next.profile == "" {
				next.profile = old.profile
			}
			next.on = next.on || old.on
			next.strength = max(next.strength, old.strength) / 5 * 5 // or it would change all the time
			best[name] = next
		}
	})
	joining.Lock()
	for _, one := range best {
		if one.name == joining.name {
			if one.on || time.Since(joining.since) > 20*time.Second {
				joining.name = ""
			}
			one.waiting = joining.name != ""
		}
		all.list = append(all.list, one)
	}
	joining.Unlock()
	sort.Slice(all.list, func(i, j int) bool {
		a, b := all.list[i], all.list[j]
		switch {
		case a.on != b.on:
			return a.on
		case a.bars() != b.bars(): // not every little change, or they move under the mouse
			return a.bars() > b.bars()
		}
		return a.name < b.name
	})
	return all
}

// join connects to a network that Windows knows. For a new one, Windows asks
// for the password itself.
func (n network) join() {
	if pretend.on {
		did("join " + n.name)
		return
	}
	if n.profile == "" {
		openPage("ms-availablenetworks:")
		return
	}
	joining.Lock()
	joining.name, joining.since = n.name, time.Now()
	joining.Unlock()
	go func() {
		withCards(func(handle uintptr, card *guid) {
			how := struct {
				mode    uint32
				profile uintptr
				name    uintptr
				list    uintptr
				kind    uint32
				flags   uint32
			}{profile: wide(n.profile), kind: 1}
			call(pWlanConnect, handle, ptr(card), ptr(&how), 0)
		})
		theNetworks.again()
	}()
}

func (n network) leave() {
	if pretend.on {
		did("leave " + n.name)
		return
	}
	go func() {
		withCards(func(handle uintptr, card *guid) { call(pWlanLeave, handle, ptr(card), 0) })
		theNetworks.again()
	}()
}

// openPage opens a page of the settings of Windows.
func openPage(name string) {
	if pretend.on {
		did("open " + name)
		return
	}
	call(pShellExecute, 0, 0, wide(name), 0, 0, 1)
}

func (n network) bars() int32 { return min(n.strength/25, 3) }

func (n network) sign() string {
	return []string{"wifi1", "wifi2", "wifi3", "wifi"}[n.bars()]
}

// device is something with Bluetooth that this PC knows.
type device struct {
	name, sign  string
	address     uint64
	on, waiting bool
}

var (
	theDevices     watch[[]device]
	pretendDevices = []device{{name: "Headphones", sign: "headphones", on: true}, {name: "Mouse", sign: "mouse"}, {name: "Phone", sign: "phone"}}
	pairing        struct {
		sync.Mutex
		address uint64
		on      bool // what it should become
		since   time.Time
	}
)

func devicesNow() []device {
	if pretend.on {
		if pretend.bare || !pretendRadios.blueOn {
			return nil
		}
		return pretendDevices
	}
	return theDevices.get(4*time.Second, readDevices, equalLists)
}

type blueDevice struct {
	size                       uint32
	address                    uint64
	class                      uint32
	linked, remembered, paired int32
	seen, used                 [8]uint16
	name                       [248]uint16
}

// eachDevice goes through what is paired. It doesn't search for others.
func eachDevice(work func(*blueDevice)) {
	if pBlueFirst.Find() != nil {
		return
	}
	size, radio := uint32(4), uintptr(0)
	look := call(pBlueRadio, ptr(&size), ptr(&radio))
	if look == 0 {
		return
	}
	call(pBlueRadioEnd, look)
	call(pCloseHandle, radio)
	search := struct {
		size                                      uint32
		paired, remembered, unknown, linked, look int32
		times                                     uint8
		radio                                     uintptr
	}{paired: 1, remembered: 1, linked: 1}
	search.size = uint32(unsafe.Sizeof(search))
	one := blueDevice{}
	one.size = uint32(unsafe.Sizeof(one))
	at := call(pBlueFirst, ptr(&search), ptr(&one))
	if at == 0 {
		return
	}
	defer call(pBlueDone, at)
	for i := 0; i < 50; i++ {
		work(&one)
		if call(pBlueNext, at, ptr(&one))&0xffffffff == 0 {
			break
		}
	}
}

// signOfClass says what a device is, from the number that it gives itself.
func signOfClass(class uint32) string {
	switch class >> 8 & 0x1f {
	case 1:
		return "desktop"
	case 2:
		return "phone"
	case 4:
		if class>>2&0x3f == 5 {
			return "speaker"
		}
		return "headphones"
	case 5:
		switch {
		case class&0x80 != 0:
			return "mouse"
		case class&0x40 != 0:
			return "keyboard"
		}
		return "game"
	}
	return "bluetooth"
}

func readDevices() (all []device) {
	pairing.Lock()
	defer pairing.Unlock()
	eachDevice(func(one *blueDevice) {
		next := device{name: strings.TrimSpace(syscall.UTF16ToString(one.name[:])), sign: signOfClass(one.class), address: one.address, on: one.linked != 0}
		if next.name == "" {
			return
		}
		if next.address == pairing.address {
			if next.on == pairing.on || time.Since(pairing.since) > 15*time.Second {
				pairing.address = 0
			}
			next.waiting = pairing.address != 0
		}
		all = append(all, next)
	})
	sort.SliceStable(all, func(i, j int) bool {
		if all[i].on != all[j].on {
			return all[i].on
		}
		return strings.ToLower(all[i].name) < strings.ToLower(all[j].name)
	})
	return all
}

// connect connects a device that plays sound, or lets go of it. Others, such
// as a mouse, do that by themselves, so for those the settings open.
func (d device) connect(on bool) {
	if pretend.on {
		did(fmt.Sprintf("connect %s %v", d.name, on))
		return
	}
	if d.sign != "headphones" && d.sign != "speaker" {
		openPage("ms-settings:bluetooth")
		return
	}
	pairing.Lock()
	pairing.address, pairing.on, pairing.since = d.address, on, time.Now()
	pairing.Unlock()
	withObjects(func() {
		if !d.reach(on) {
			pairing.Lock()
			pairing.address = 0
			pairing.Unlock()
			openPage("ms-settings:bluetooth")
		}
		theDevices.again()
	})
}

// reach asks the driver behind the sound of a device.
func (d device) reach(on bool) (found bool) {
	var list, all object
	if call(pCoCreate, ptr(&idEnumerator), 0, 23, ptr(&isEnumerator), ptr(&list)); list == nil {
		return false
	}
	defer release(list)
	if ask(list, 3, 2, 0xf, ptr(&all)); all == nil { // speakers and microphones, also those that aren't there
		return false
	}
	defer release(all)
	var count uint32
	ask(all, 3, ptr(&count))
	mark := fmt.Sprintf("%012x", d.address)
	for i := uint32(0); i < min(count, 200); i++ {
		var end object
		if ask(all, 4, uintptr(i), ptr(&end)); end == nil {
			continue
		}
		name := endName(end)
		var topology, plug, driver, kernel object
		ask(end, 3, ptr(&isTopology), 23, 0, ptr(&topology))
		release(end)
		if topology != nil {
			ask(topology, 4, 0, ptr(&plug))
			release(topology)
		}
		if plug == nil {
			continue
		}
		var raw *uint16
		ask(plug, 10, ptr(&raw))
		release(plug)
		path := textAt(raw)
		id := strings.ToLower(path)
		call(pCoFree, uintptr(unsafe.Pointer(raw)))
		if !strings.Contains(id, "bth") || !strings.Contains(id, mark) && !strings.Contains(name, d.name) {
			continue
		}
		if ask(list, 5, wide(path), ptr(&driver)); driver == nil {
			continue
		}
		ask(driver, 3, ptr(&isKernel), 23, 0, ptr(&kernel))
		release(driver)
		if kernel == nil {
			continue
		}
		what := struct {
			set       guid
			id, flags uint32
		}{setBlue, 1, 1}
		if on {
			what.id = 0
		}
		var got uint32
		if ask(kernel, 3, ptr(&what), unsafe.Sizeof(what), 0, 0, ptr(&got)) >= 0 {
			found = true
		}
		release(kernel)
	}
	return found
}

var keyEndName = propertyKey{guid{0xA45C254E, 0xDF1C, 0x4EFD, [8]byte{0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0}}, 14}

// endName gives the name of speakers or a microphone.
func endName(end object) string {
	var store object
	if ask(end, 4, 0, ptr(&store)); store == nil {
		return ""
	}
	defer release(store)
	var value struct {
		kind uint16
		_    [6]byte
		text *uint16
		_    uintptr
	}
	if ask(store, 5, ptr(&keyEndName), ptr(&value)); value.kind != 31 {
		return ""
	}
	defer call(pCoFree, uintptr(unsafe.Pointer(value.text)))
	return textAt(value.text)
}

// soundEnds gives the names of the speakers and the microphone in use.
func soundEnds() (ends [2]string) {
	var list object
	if call(pCoCreate, ptr(&idEnumerator), 0, 23, ptr(&isEnumerator), ptr(&list)); list == nil {
		return ends
	}
	defer release(list)
	for flow := range ends {
		var end object
		if ask(list, 4, uintptr(flow), 1, ptr(&end)); end != nil {
			ends[flow] = endName(end)
			release(end)
		}
	}
	return ends
}
