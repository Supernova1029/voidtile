package main

import (
	"math"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
	"syscall"
	"time"
	"unsafe"
)

// The newer parts of Windows are objects with a table of functions. These are
// loaded when an item needs them, and not before.

var (
	ole32      = syscall.NewLazyDLL("ole32.dll")
	combase    = syscall.NewLazyDLL("combase.dll")
	oleaut32   = syscall.NewLazyDLL("oleaut32.dll")
	pCoInit    = ole32.NewProc("CoInitializeEx")
	pCoCreate  = ole32.NewProc("CoCreateInstance")
	pCoFree    = ole32.NewProc("CoTaskMemFree")
	pBstrFree  = oleaut32.NewProc("SysFreeString")
	pItemOf    = shell32.NewProc("SHCreateItemFromParsingName")
	pKnownItem = shell32.NewProc("SHGetKnownFolderItem")
	pRoFactory = combase.NewProc("RoGetActivationFactory")
	pNewString = combase.NewProc("WindowsCreateString")
	pDelString = combase.NewProc("WindowsDeleteString")
	pRawString = combase.NewProc("WindowsGetStringRawBuffer")
)

type guid struct {
	a    uint32
	b, c uint16
	d    [8]byte
}

var (
	idEnumerator  = guid{0xBCDE0395, 0xE52F, 0x467C, [8]byte{0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E}}
	isEnumerator  = guid{0xA95664D2, 0x9614, 0x4F35, [8]byte{0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6}}
	isVolume      = guid{0x5CDF2C82, 0x841E, 0x4546, [8]byte{0x97, 0x22, 0x0C, 0xF7, 0x40, 0x78, 0x22, 0x9A}}
	isStream      = guid{0x0000000C, 0, 0, [8]byte{0xC0, 0, 0, 0, 0, 0, 0, 0x46}}
	isShellItem2  = guid{0x7E9FB0D3, 0x919F, 0x4307, [8]byte{0xAB, 0x2E, 0x9B, 0x18, 0x60, 0x31, 0x0C, 0x93}}
	isShellItem   = guid{0x43826D1E, 0xE718, 0x42EE, [8]byte{0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE}}
	isShellImage  = guid{0xBCC18B79, 0xBA16, 0x442F, [8]byte{0x80, 0xC4, 0x8A, 0x59, 0xC3, 0x0C, 0x46, 0x3B}}
	isShellList   = guid{0x70629033, 0xE363, 0x4A28, [8]byte{0xA5, 0x67, 0x0D, 0xB7, 0x80, 0x06, 0xE6, 0xD7}}
	idShellList   = guid{0x94F60519, 0x2850, 0x4924, [8]byte{0xAA, 0x5A, 0xD1, 0x5E, 0x84, 0x86, 0x80, 0x39}}
	idAppsFolder  = guid{0x1E87508D, 0x89C2, 0x42F0, [8]byte{0x8A, 0x7E, 0x64, 0x5A, 0x0F, 0x50, 0xCA, 0x58}}
	idNetworks    = guid{0xDCB00C01, 0x570F, 0x4A9B, [8]byte{0x8D, 0x69, 0x19, 0x9F, 0xDB, 0xA5, 0x72, 0x3B}}
	isNetworks    = guid{0xDCB00000, 0x570F, 0x4A9B, [8]byte{0x8D, 0x69, 0x19, 0x9F, 0xDB, 0xA5, 0x72, 0x3B}}
	isAsyncInfo   = guid{0x00000036, 0, 0, [8]byte{0xC0, 0, 0, 0, 0, 0, 0, 0x46}}
	isMediaStatic = guid{0x2050C4EE, 0x11A0, 0x57DE, [8]byte{0xAE, 0xD7, 0xC9, 0x7C, 0x70, 0x33, 0x82, 0x45}}
)

type table struct{ list *[32]uintptr }

// object is something of Windows with functions, which go by number.
type object = *table

func ask(o object, which int, with ...uintptr) int32 {
	if o == nil {
		return -1
	}
	all := append([]uintptr{uintptr(unsafe.Pointer(o))}, with...)
	result, _, _ := syscall.SyscallN(o.list[which], all...)
	return int32(result)
}

func release(all ...object) {
	for _, o := range all {
		if o != nil {
			ask(o, 2)
		}
	}
}

// withObjects runs work that takes long beside the rest of the program.
func withObjects(work func()) {
	go func() {
		runtime.LockOSThread() // and the thread ends with it
		call(pCoInit, 0, 0)
		work()
	}()
}

var ready bool

// begin prepares the thread of the windows.
func begin() {
	if !ready {
		ready = true
		call(pCoInit, 0, 2)
	}
}

// sound is the volume of the speakers. Tests have one of their own.
type sound struct {
	level float64
	muted bool
}

var pretendSound = sound{level: 0.5}

func volumeObject() object { return volumeOf(0) }

// volumeOf is that of the speakers (0) or the microphone (1).
func volumeOf(flow uintptr) object {
	begin()
	var list, device, volume object
	if call(pCoCreate, ptr(&idEnumerator), 0, 23, ptr(&isEnumerator), ptr(&list)); list == nil {
		return nil
	}
	defer release(list)
	if ask(list, 4, flow, 1, ptr(&device)); device == nil {
		return nil
	}
	defer release(device)
	ask(device, 3, ptr(&isVolume), 23, 0, ptr(&volume))
	return volume
}

func readSound() (sound, bool) {
	if pretend.on {
		return pretendSound, true
	}
	o := volumeObject()
	if o == nil {
		return sound{}, false
	}
	defer release(o)
	var level float32
	var muted int32
	ask(o, 9, ptr(&level))
	ask(o, 15, ptr(&muted))
	return sound{float64(level), muted != 0}, true
}

func writeSound(s sound) {
	s.level = min(max(s.level, 0), 1)
	if pretend.on {
		pretendSound = s
		return
	}
	if o := volumeObject(); o != nil {
		ask(o, 7, uintptr(math.Float32bits(float32(s.level))), 0)
		muted := uintptr(0)
		if s.muted {
			muted = 1
		}
		ask(o, 14, muted, 0)
		release(o)
	}
}

var pretendMuted bool

func microphoneMuted() (muted, ok bool) {
	if pretend.on {
		return pretendMuted, true
	}
	o := volumeOf(1)
	if o == nil {
		return false, false // there is none
	}
	defer release(o)
	var state int32
	ask(o, 15, ptr(&state))
	return state != 0, true
}

func muteMicrophone(muted bool) {
	if pretend.on {
		pretendMuted = muted
		return
	}
	if o := volumeOf(1); o != nil {
		how := uintptr(0)
		if muted {
			how = 1
		}
		ask(o, 14, how, 0)
		release(o)
	}
}

// networkName gives the network that is connected. Asking the Wi-Fi itself
// would need the permission to know where the user is.
func networkName() string {
	if pretend.on {
		return "Home network"
	}
	begin()
	var manager, list, one object
	if call(pCoCreate, ptr(&idNetworks), 0, 23, ptr(&isNetworks), ptr(&manager)); manager == nil {
		return ""
	}
	defer release(manager)
	if ask(manager, 7, 1, ptr(&list)); list == nil {
		return ""
	}
	defer release(list)
	var count uint32
	if ask(list, 8, 1, ptr(&one), ptr(&count)); one == nil {
		return ""
	}
	defer release(one)
	var name *uint16
	ask(one, 7, ptr(&name))
	if name == nil {
		return ""
	}
	defer call(pBstrFree, uintptr(unsafe.Pointer(name)))
	return textAt(name)
}

func textAt(from *uint16) string {
	if from == nil {
		return ""
	}
	size := 0
	for size < 1000 && *(*uint16)(unsafe.Add(unsafe.Pointer(from), size*2)) != 0 {
		size++
	}
	return syscall.UTF16ToString(unsafe.Slice(from, size))
}

// shellImage gets the icon of a program or a small version of a picture, the
// way Explorer shows it.
func shellImage(name string, size int32) *image {
	var item object
	if call(pItemOf, wide(name), 0, ptr(&isShellImage), ptr(&item)); item == nil {
		return nil
	}
	defer release(item)
	var bitmap uintptr
	if ask(item, 3, uintptr(uint32(size))|uintptr(uint32(size))<<32, 0x1, ptr(&bitmap)) != 0 || bitmap == 0 {
		return nil
	}
	return readImage(bitmap)
}

type propertyKey struct {
	set guid
	id  uint32
}

var (
	keyComment = propertyKey{guid{0xF29F85E0, 0x4FF9, 0x1068, [8]byte{0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9}}, 6}
	keyTarget  = propertyKey{guid{0xB9B4B3FC, 0x2B51, 0x4A42, [8]byte{0xB5, 0xD8, 0x32, 0x41, 0x46, 0xAF, 0xCF, 0x25}}, 2}
	keyAbout   = propertyKey{guid{0x0CEF7D53, 0xFA64, 0x11D1, [8]byte{0xA2, 0x03, 0x00, 0x00, 0xF8, 0x1F, 0xED, 0xEE}}, 3}
	keyCompany = propertyKey{guid{0xD5CDD502, 0x2E9C, 0x101B, [8]byte{0x93, 0x97, 0x08, 0x00, 0x2B, 0x2C, 0xF9, 0xAE}}, 15}
)

// aboutProgram gives a line about a program: what it says itself, or who made
// it.
func aboutProgram(path, name string) string {
	read := func(path string, keys ...propertyKey) (all []string) {
		var item object
		if call(pItemOf, wide(path), 0, ptr(&isShellItem2), ptr(&item)); item == nil {
			return make([]string, len(keys))
		}
		defer release(item)
		for i := range keys {
			var raw *uint16
			ask(item, 17, ptr(&keys[i]), ptr(&raw))
			all = append(all, textAt(raw))
			call(pCoFree, uintptr(unsafe.Pointer(raw)))
		}
		return all
	}
	first := read(path, keyComment, keyTarget)
	if first[0] != "" && !strings.EqualFold(first[0], name) {
		return first[0]
	}
	if first[1] != "" {
		for _, one := range read(first[1], keyAbout, keyCompany) {
			if one != "" && !strings.EqualFold(one, name) {
				return one
			}
		}
	}
	return "App"
}

// installed is a program that can be started.
type installed struct{ name, id string }

func (i installed) path() string { return `shell:AppsFolder\` + i.id }

func installedPrograms() []installed {
	var folder, list object
	if call(pKnownItem, ptr(&idAppsFolder), 0, 0, ptr(&isShellItem), ptr(&folder)); folder == nil {
		return nil
	}
	defer release(folder)
	if ask(folder, 3, 0, ptr(&idShellList), ptr(&isShellList), ptr(&list)); list == nil {
		return nil
	}
	defer release(list)
	var all []installed
	for len(all) < 5000 {
		var item object
		var count uint32
		if ask(list, 3, 1, ptr(&item), ptr(&count)) != 0 || item == nil {
			break
		}
		text := func(kind uint32) string {
			var raw *uint16
			ask(item, 5, uintptr(kind), ptr(&raw))
			defer call(pCoFree, uintptr(unsafe.Pointer(raw)))
			return textAt(raw)
		}
		if one := (installed{text(0), text(0x80018001)}); one.name != "" && one.id != "" && !strings.HasPrefix(one.id, "http") {
			all = append(all, one)
		}
		release(item)
	}
	return all
}

// playing is what a music or video program says that it plays.
type playing struct {
	title, artist string
	on            bool
	at, length    time.Duration
	album, player string
	cover         *film
	from          time.Time // when at was right
}

var media struct {
	sync.Mutex
	now    playing
	wanted time.Time
	busy   bool
	seek   float64 // where the user wants to be, and 0 is nowhere
}

// nowPlaying gives what was playing a moment ago, and keeps looking for as
// long as somebody asks.
func nowPlaying() playing {
	media.Lock()
	defer media.Unlock()
	media.wanted = time.Now()
	if !media.busy && !pretend.on {
		media.busy = true
		withObjects(watchMedia)
	}
	if pretend.on && pretend.bare {
		return playing{}
	}
	if pretend.on {
		return playing{title: "A Song for Testing", artist: "Somebody", on: true, at: 83 * time.Second, length: 215 * time.Second, album: "The Album", player: "Player", cover: filmOf(os.Getenv("VOIDTILE_COVER"), 320)}
	}
	now := media.now
	if now.on && !now.from.IsZero() { // Windows doesn't tell every second
		now.at = min(now.at+time.Since(now.from), max(now.length, now.at))
	}
	return now
}

func watchMedia() {
	name := []uint16(syscall.StringToUTF16("Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager"))
	var text uintptr
	call(pNewString, ptr(&name[0]), uintptr(len(name)-1), ptr(&text))
	var factory object
	call(pRoFactory, text, ptr(&isMediaStatic), ptr(&factory))
	call(pDelString, text)
	var manager object
	if factory != nil {
		var work object
		ask(factory, 6, ptr(&work))
		manager = await(work)
		release(factory)
	}
	for {
		var now playing
		var session object
		if ask(manager, 6, ptr(&session)); session != nil {
			media.Lock()
			old, seek := media.now, media.seek
			media.seek = 0
			media.Unlock()
			if seek > 0 && old.length > 0 {
				var work object
				ask(session, 24, uintptr(seek*float64(old.length)/100), ptr(&work))
				release(work)
			}
			now = readSession(session, old)
			release(session)
		}
		media.Lock()
		changed := media.now.title != now.title || media.now.on != now.on || media.now.cover != now.cover
		media.now = now
		if time.Since(media.wanted) > 15*time.Second || manager == nil {
			media.busy = false
			media.Unlock()
			release(manager)
			return
		}
		media.Unlock()
		if changed {
			call(pPostMessage, app.window, msgFresh, 0, 0)
		}
		for i := 0; i < 10; i++ { // a second, or until the user moves it
			time.Sleep(100 * time.Millisecond)
			media.Lock()
			now := media.seek > 0
			media.Unlock()
			if now {
				break
			}
		}
	}
}

// await waits for something that Windows does in the background.
func await(work object) object {
	if work == nil {
		return nil
	}
	defer release(work)
	var info, result object
	if ask(work, 0, ptr(&isAsyncInfo), ptr(&info)); info == nil {
		return nil
	}
	defer release(info)
	for i := 0; i < 200; i++ {
		var state int32
		if ask(info, 7, ptr(&state)); state != 0 {
			if state == 1 {
				ask(work, 8, ptr(&result))
			}
			return result
		}
		time.Sleep(10 * time.Millisecond)
	}
	return nil
}

// readCover gets the picture of a song.
func readCover(from object) *film {
	var stream object
	defer release(from)
	ask(from, 6, ptr(&stream))
	open := await(stream)
	if open == nil || !startPlus() {
		return nil
	}
	defer release(open)
	var plain object
	call(syscall.NewLazyDLL("shcore.dll").NewProc("CreateStreamOverRandomAccessStream"), uintptr(unsafe.Pointer(open)), ptr(&isStream), ptr(&plain))
	if plain == nil {
		return nil
	}
	defer release(plain)
	var source uintptr
	call(pPlusStream, uintptr(unsafe.Pointer(plain)), ptr(&source))
	return develop(source, 320)
}

// playerName makes a name from what a program calls itself, such as
// Spotify.exe or SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify.
func playerName(id string) string {
	programs.Lock()
	defer programs.Unlock()
	for _, one := range programs.list {
		if strings.EqualFold(one.id, id) {
			return one.name
		}
	}
	if _, last, found := strings.Cut(id, "!"); found && !strings.EqualFold(last, "app") {
		id = last
	}
	id, _, _ = strings.Cut(id, "_")
	id = strings.TrimSuffix(strings.TrimSuffix(filepath.Base(id), ".exe"), ".EXE")
	if at := strings.LastIndex(id, "."); at >= 0 {
		id = id[at+1:]
	}
	if id != "" {
		id = strings.ToUpper(id[:1]) + id[1:]
	}
	return id
}

func readSession(session object, old playing) playing {
	var now playing
	var name uintptr
	if ask(session, 6, ptr(&name)); name != 0 {
		var raw *uint16
		result, _, _ := pRawString.Call(name, 0)
		*(*uintptr)(unsafe.Pointer(&raw)) = result
		now.player = playerName(textAt(raw))
		call(pDelString, name)
	}
	var work, info, line object
	ask(session, 7, ptr(&work))
	if about := await(work); about != nil {
		text := func(which int) string {
			var s uintptr
			ask(about, which, ptr(&s))
			defer call(pDelString, s)
			var raw *uint16
			result, _, _ := pRawString.Call(s, 0)
			*(*uintptr)(unsafe.Pointer(&raw)) = result
			return textAt(raw)
		}
		now.title, now.artist, now.album = text(6), text(9), text(10)
		if now.title == old.title && now.album == old.album && old.cover != nil {
			now.cover = old.cover
		} else {
			var from object
			if ask(about, 15, ptr(&from)); from != nil {
				now.cover = readCover(from)
			}
		}
		release(about)
	}
	if ask(session, 9, ptr(&info)); info != nil {
		var state int32
		ask(info, 7, ptr(&state))
		now.on = state == 4
		release(info)
	}
	if ask(session, 8, ptr(&line)); line != nil {
		var end, at, since int64 // in steps of 100 ns
		ask(line, 7, ptr(&end))
		ask(line, 10, ptr(&at))
		now.length, now.at = time.Duration(end)*100, time.Duration(at)*100
		if ask(line, 11, ptr(&since)); since > 116444736000000000 { // counted from the year 1601
			now.from = time.Unix(0, (since-116444736000000000)*100)
		}
		release(line)
	}
	return now
}

func wallpaper() string {
	if pretend.on {
		return filepath.Clean(pretendWallpaper)
	}
	var raw [520]uint16
	call(pSystemParametersInfo, 0x73, uintptr(len(raw)), ptr(&raw[0]), 0)
	return syscall.UTF16ToString(raw[:])
}

var pretendWallpaper string

func setWallpaper(path string) {
	if path, _ = filepath.Abs(path); pretend.on {
		pretendWallpaper = path
		app.handle(app.window, wmSetting, 0x14, 0) // as Windows does
		return
	}
	// Beside the rest, because Windows tells every program about it.
	go call(pSystemParametersInfo, 0x14, 0, wide(path), 3)
}
