package main

import (
	"path/filepath"
	"strings"
	"sync/atomic"
	"syscall"
	"unsafe"
)

// The parts of Windows that this program uses.

var (
	user32   = syscall.NewLazyDLL("user32.dll")
	gdi32    = syscall.NewLazyDLL("gdi32.dll")
	kernel32 = syscall.NewLazyDLL("kernel32.dll")
	dwmapi   = syscall.NewLazyDLL("dwmapi.dll")
	shell32  = syscall.NewLazyDLL("shell32.dll")

	pUpdateLayered        = user32.NewProc("UpdateLayeredWindow")
	pSetLayered           = user32.NewProc("SetLayeredWindowAttributes")
	pTrackMouse           = user32.NewProc("TrackMouseEvent")
	pLockStation          = user32.NewProc("LockWorkStation")
	pAppendMenu           = user32.NewProc("AppendMenuW")
	pCallNextHook         = user32.NewProc("CallNextHookEx")
	pBeginPaint           = user32.NewProc("BeginPaint")
	pCreatePopupMenu      = user32.NewProc("CreatePopupMenu")
	pCreateWindowEx       = user32.NewProc("CreateWindowExW")
	pDefWindowProc        = user32.NewProc("DefWindowProcW")
	pDestroyMenu          = user32.NewProc("DestroyMenu")
	pDestroyWindow        = user32.NewProc("DestroyWindow")
	pDispatchMessage      = user32.NewProc("DispatchMessageW")
	pDrawIconEx           = user32.NewProc("DrawIconEx")
	pUpdateLayeredPart    = user32.NewProc("UpdateLayeredWindowIndirect")
	pDrawText             = user32.NewProc("DrawTextW")
	pEndPaint             = user32.NewProc("EndPaint")
	pEnumWindows          = user32.NewProc("EnumWindows")
	pFindWindow           = user32.NewProc("FindWindowW")
	pFindWindowEx         = user32.NewProc("FindWindowExW")
	pGetAsyncKeyState     = user32.NewProc("GetAsyncKeyState")
	pGetAncestor          = user32.NewProc("GetAncestor")
	pGetClassLongPtr      = user32.NewProc("GetClassLongPtrW")
	pGetClassName         = user32.NewProc("GetClassNameW")
	pGetClientRect        = user32.NewProc("GetClientRect")
	pGetCursorPos         = user32.NewProc("GetCursorPos")
	pGetDpiForSystem      = user32.NewProc("GetDpiForSystem")
	pGetForegroundWindow  = user32.NewProc("GetForegroundWindow")
	pGetMessage           = user32.NewProc("GetMessageW")
	pGetMonitorInfo       = user32.NewProc("GetMonitorInfoW")
	pGetWindow            = user32.NewProc("GetWindow")
	pGetWindowLongPtr     = user32.NewProc("GetWindowLongPtrW")
	pGetWindowPlacement   = user32.NewProc("GetWindowPlacement")
	pGetWindowRect        = user32.NewProc("GetWindowRect")
	pGetWindowText        = user32.NewProc("GetWindowTextW")
	pGetWindowThread      = user32.NewProc("GetWindowThreadProcessId")
	pInvalidateRect       = user32.NewProc("InvalidateRect")
	pIsHung               = user32.NewProc("IsHungAppWindow")
	pIsIconic             = user32.NewProc("IsIconic")
	pIsWindow             = user32.NewProc("IsWindow")
	pIsWindowVisible      = user32.NewProc("IsWindowVisible")
	pIsZoomed             = user32.NewProc("IsZoomed")
	pKillTimer            = user32.NewProc("KillTimer")
	pLoadCursor           = user32.NewProc("LoadCursorW")
	pLoadIcon             = user32.NewProc("LoadIconW")
	pMessageBox           = user32.NewProc("MessageBoxW")
	pMonitorFromPoint     = user32.NewProc("MonitorFromPoint")
	pMonitorFromWindow    = user32.NewProc("MonitorFromWindow")
	pPostMessage          = user32.NewProc("PostMessageW")
	pPostQuitMessage      = user32.NewProc("PostQuitMessage")
	pRegisterClassEx      = user32.NewProc("RegisterClassExW")
	pRegisterHotKey       = user32.NewProc("RegisterHotKey")
	pRegisterWindowMsg    = user32.NewProc("RegisterWindowMessageW")
	pReleaseCapture       = user32.NewProc("ReleaseCapture")
	pSendInput            = user32.NewProc("SendInput")
	pSendMessageTimeout   = user32.NewProc("SendMessageTimeoutW")
	pSetCapture           = user32.NewProc("SetCapture")
	pSetForegroundWindow  = user32.NewProc("SetForegroundWindow")
	pSetProcessDpi        = user32.NewProc("SetProcessDpiAwarenessContext")
	pSetTimer             = user32.NewProc("SetTimer")
	pSetWindowPlacement   = user32.NewProc("SetWindowPlacement")
	pSetWindowPos         = user32.NewProc("SetWindowPos")
	pSetWindowsHook       = user32.NewProc("SetWindowsHookExW")
	pSetWinEventHook      = user32.NewProc("SetWinEventHook")
	pShowWindowAsync      = user32.NewProc("ShowWindowAsync")
	pShowWindow           = user32.NewProc("ShowWindow")
	pTrackPopupMenu       = user32.NewProc("TrackPopupMenu")
	pTranslateMessage     = user32.NewProc("TranslateMessage")
	pUnregisterHotKey     = user32.NewProc("UnregisterHotKey")
	pUnhookWindowsHook    = user32.NewProc("UnhookWindowsHookEx")
	pUnhookWinEvent       = user32.NewProc("UnhookWinEvent")
	pWindowFromPoint      = user32.NewProc("WindowFromPoint")
	pSystemParametersInfo = user32.NewProc("SystemParametersInfoW")

	pAddFont            = gdi32.NewProc("AddFontResourceExW")
	pRemoveFont         = gdi32.NewProc("RemoveFontResourceExW")
	pBitBlt             = gdi32.NewProc("BitBlt")
	pCreateDIBSection   = gdi32.NewProc("CreateDIBSection")
	pGdiFlush           = gdi32.NewProc("GdiFlush")
	pGetDIBits          = gdi32.NewProc("GetDIBits")
	pGetObject          = gdi32.NewProc("GetObjectW")
	pGetTextMetrics     = gdi32.NewProc("GetTextMetricsW")
	pTextOut            = gdi32.NewProc("TextOutW")
	pCreateDC           = gdi32.NewProc("CreateCompatibleDC")
	pCreateFont         = gdi32.NewProc("CreateFontW")
	pDeleteDC           = gdi32.NewProc("DeleteDC")
	pDeleteObject       = gdi32.NewProc("DeleteObject")
	pSelectObject       = gdi32.NewProc("SelectObject")
	pSetBkMode          = gdi32.NewProc("SetBkMode")
	pSetTextColor       = gdi32.NewProc("SetTextColor")
	pGetTextExtentPoint = gdi32.NewProc("GetTextExtentPoint32W")

	pGetSystemTimes      = kernel32.NewProc("GetSystemTimes")
	pGetDiskSpace        = kernel32.NewProc("GetDiskFreeSpaceExW")
	pGetTickCount        = kernel32.NewProc("GetTickCount64")
	pCloseHandle         = kernel32.NewProc("CloseHandle")
	pCreateMutex         = kernel32.NewProc("CreateMutexW")
	pFindFirstChange     = kernel32.NewProc("FindFirstChangeNotificationW")
	pFindNextChange      = kernel32.NewProc("FindNextChangeNotification")
	pFindCloseChange     = kernel32.NewProc("FindCloseChangeNotification")
	pWaitForMany         = kernel32.NewProc("WaitForMultipleObjects")
	pCreateEvent         = kernel32.NewProc("CreateEventW")
	pSetEvent            = kernel32.NewProc("SetEvent")
	pGetModuleHandle     = kernel32.NewProc("GetModuleHandleW")
	pGetSystemPower      = kernel32.NewProc("GetSystemPowerStatus")
	pGlobalMemory        = kernel32.NewProc("GlobalMemoryStatusEx")
	pOpenProcess         = kernel32.NewProc("OpenProcess")
	pProcessName         = kernel32.NewProc("QueryFullProcessImageNameW")
	pSetProcessWorkingSz = kernel32.NewProc("SetProcessWorkingSetSize")
	pWaitForSingleObject = kernel32.NewProc("WaitForSingleObject")

	pDwmGetAttribute = dwmapi.NewProc("DwmGetWindowAttribute")
	pDwmSetAttribute = dwmapi.NewProc("DwmSetWindowAttribute")

	pAppBarMessage = shell32.NewProc("SHAppBarMessage")
	pNotifyIcon    = shell32.NewProc("Shell_NotifyIconW")
	pShellExecute  = shell32.NewProc("ShellExecuteW")
)

func call(p *syscall.LazyProc, with ...uintptr) uintptr {
	result, _, _ := p.Call(with...)
	return result
}

// ptr gives the address of something to Windows. Go may move or clean up what
// it thinks is no longer used, and it can't see that Windows still uses it. So
// the last few are kept here, which also puts them where they can't move.
func ptr[T any](v *T) uintptr {
	kept[keptAt.Add(1)%uint32(len(kept))].Store((*byte)(unsafe.Pointer(v)))
	return uintptr(unsafe.Pointer(v))
}

var (
	kept   [512]atomic.Pointer[byte]
	keptAt atomic.Uint32
)

func wide(text string) uintptr {
	list, err := syscall.UTF16PtrFromString(strings.ReplaceAll(text, "\x00", ""))
	if err != nil {
		return 0
	}
	return ptr(list)
}

func num(n int32) uintptr { return uintptr(int64(n)) }

const accessDenied = syscall.Errno(5)

type point struct{ x, y int32 }

type message struct {
	window  uintptr
	id      uint32
	w, l    uintptr
	time    uint32
	at      point
	private uint32
}

type class struct {
	size, style        uint32
	proc               uintptr
	extraC, extraW     int32
	module             uintptr
	icon, cursor, back uintptr
	menu, name         uintptr
	small              uintptr
}

type placement struct {
	Size, Flags, Show uint32
	Min, Max          [2]int32
	Normal            [4]int32
}

type monitorInfo struct {
	size       uint32
	full, work rect
	flags      uint32
}

type paintInfo struct {
	dc     uintptr
	erase  int32
	area   rect
	rest   [2]int32
	filler [32]byte
}

const (
	wmDestroy     = 0x0002
	wmPaint       = 0x000F
	wmClose       = 0x0010
	wmEraseBkgnd  = 0x0014
	wmEndSession  = 0x0016
	wmSetting     = 0x001A
	wmDisplay     = 0x007E
	wmGetIcon     = 0x007F
	wmActivate    = 0x0006
	wmKeyDown     = 0x0100
	wmChar        = 0x0102
	wmWheel       = 0x020A
	wmMouseLeave  = 0x02A3
	wmTimer       = 0x0113
	wmMouseMove   = 0x0200
	wmLeftDown    = 0x0201
	wmLeftUp      = 0x0202
	wmRightUp     = 0x0205
	wmMiddleUp    = 0x0208
	wmCapture     = 0x0215
	wmHotkey      = 0x0312
	wmPower       = 0x0218
	wmApp         = 0x8000
	wsPopup       = 0x80000000
	wsVisible     = 0x10000000
	wsCaption     = 0x00C00000
	wsSysMenu     = 0x00080000
	wsThick       = 0x00040000
	wsChild       = 0x40000000
	exTool        = 0x80
	exTop         = 0x8
	exThrough     = 0x20
	exLayered     = 0x80000
	exNoActivate  = 0x08000000
	exAppWindow   = 0x40000
	swHide        = 0
	swShowNoFocus = 4
	swMinimize    = 7 // without giving the focus to another window
	swRestore     = 9
	posNoSize     = 0x1
	posNoMove     = 0x2
	posNoOrder    = 0x4
	posNoActivate = 0x10
	posAsync      = 0x4000
)

func textOf(window uintptr) string {
	var raw [256]uint16
	n := call(pGetWindowText, window, ptr(&raw[0]), uintptr(len(raw)))
	return syscall.UTF16ToString(raw[:n])
}

func classOf(window uintptr) string {
	var raw [128]uint16
	n := call(pGetClassName, window, ptr(&raw[0]), uintptr(len(raw)))
	return syscall.UTF16ToString(raw[:n])
}

func processOf(window uintptr) uint32 {
	var id uint32
	call(pGetWindowThread, window, ptr(&id))
	return id
}

// programOf gives the file name of a process, such as notepad.exe.
func programOf(process uint32) string {
	handle := call(pOpenProcess, 0x1000, 0, uintptr(process))
	if handle == 0 {
		return ""
	}
	defer call(pCloseHandle, handle)
	var raw [512]uint16
	size := uint32(len(raw))
	if call(pProcessName, handle, 0, ptr(&raw[0]), ptr(&size)) == 0 {
		return ""
	}
	return filepath.Base(syscall.UTF16ToString(raw[:size]))
}

// storeFrame is the program that all windows of apps from the Store belong to.
const storeFrame = "ApplicationFrameHost.exe"

// programIn gives the program of a window, also for such an app.
func programIn(window uintptr, process uint32) string {
	name := programOf(process)
	if strings.EqualFold(name, storeFrame) {
		if inside := call(pFindWindowEx, window, 0, wide("Windows.UI.Core.CoreWindow"), 0); inside != 0 {
			if real := programOf(processOf(inside)); real != "" {
				return real
			}
		}
	}
	return name
}

func outerRect(window uintptr) rect {
	var r rect
	call(pGetWindowRect, window, ptr(&r))
	return r
}

// seenRect leaves out the invisible edge that Windows puts around windows.
func seenRect(window uintptr) rect {
	var r rect
	if call(pDwmGetAttribute, window, 9, ptr(&r), unsafe.Sizeof(r)) != 0 || r.empty() {
		return outerRect(window)
	}
	return r
}

// cloakOf tells who hides a window: nobody (0), its program (1) or the desktop (2).
func cloakOf(window uintptr) (who uint32) {
	call(pDwmGetAttribute, window, 14, ptr(&who), 4)
	return who
}

func hiddenBySystem(window uintptr) bool {
	if cloakOf(window) == 0 {
		return false
	}
	_, ours := veiled.Load(window) // only until it is in its place
	return !ours
}

func setAttribute(window uintptr, which, value uint32) {
	call(pDwmSetAttribute, window, uintptr(which), ptr(&value), 4)
}

func monitorOf(window uintptr) uintptr { return call(pMonitorFromWindow, window, 2) }

func primaryMonitor() uintptr { return call(pMonitorFromPoint, 0, 1) }

func aboutMonitor(monitor uintptr) monitorInfo {
	info := monitorInfo{}
	info.size = uint32(unsafe.Sizeof(info))
	call(pGetMonitorInfo, monitor, ptr(&info))
	return info
}

func cursor() point {
	if pretend.on && pretend.moved {
		return pretend.mouse
	}
	var p point
	call(pGetCursorPos, ptr(&p))
	return p
}

func isTrue(p *syscall.LazyProc, window uintptr) bool { return call(p, window)&0xffffffff != 0 }

type input struct {
	kind   uint32
	_      uint32
	key    uint16
	scan   uint16
	flags  uint32
	time   uint32
	_      uint32
	extra  uintptr
	filler [8]byte
}

// pressAll sends some keys at once, and tells whether Windows took them all.
func pressAll(list ...input) bool {
	return call(pSendInput, uintptr(len(list)), ptr(&list[0]), unsafe.Sizeof(list[0])) == uintptr(len(list))
}

func press(key uint16) {
	list := [2]input{{kind: 1, key: key}, {kind: 1, key: key, flags: 2}}
	call(pSendInput, 2, ptr(&list[0]), unsafe.Sizeof(list[0]))
}

// pretend is for tests on an invisible desktop, where Windows never gives the
// focus to a window. The test then says which one is in front.
var pretend struct {
	on    bool
	front uintptr
	moved bool
	mouse point
	bare  bool // no music and no sensors
}

func inFront() uintptr {
	if pretend.on {
		return pretend.front
	}
	return call(pGetForegroundWindow)
}

// activate brings a window to the front. Windows only allows that to the
// program that got the last input, so it sends an empty one first.
func activate(window uintptr) {
	if isTrue(pIsIconic, window) {
		call(pShowWindowAsync, window, swRestore)
	}
	if pretend.on {
		pretend.front = window
		app.event(eventFront, window)
		return
	}
	if call(pSetForegroundWindow, window) == 0 || call(pGetForegroundWindow) != window {
		var nothing input // a mouse movement by zero
		nothing.kind = 0
		call(pSendInput, 1, ptr(&nothing), unsafe.Sizeof(nothing))
		call(pSetForegroundWindow, window)
	}
}

type windowProc func(window uintptr, id uint32, w, l uintptr) uintptr

var classes = map[string]bool{}

// newWindow makes a window. The proc of a name is only used the first time.
func newWindow(name, title string, proc windowProc, style, exStyle uint32, at rect) uintptr {
	module := call(pGetModuleHandle, 0)
	if !classes[name] {
		classes[name] = true
		c := class{proc: syscall.NewCallback(func(window, id, w, l uintptr) uintptr {
			return proc(window, uint32(id), w, l)
		}), module: module, cursor: call(pLoadCursor, 0, 32512), name: wide(name)}
		c.size = uint32(unsafe.Sizeof(c))
		call(pRegisterClassEx, ptr(&c))
	}
	return call(pCreateWindowEx, uintptr(exStyle), wide(name), wide(title), uintptr(style),
		num(at.left), num(at.top), num(at.width()), num(at.height()), 0, 0, module, 0)
}

func otherwise(window uintptr, id uint32, w, l uintptr) uintptr {
	return call(pDefWindowProc, window, uintptr(id), w, l)
}
