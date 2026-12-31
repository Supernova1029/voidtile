package main

import "unsafe"

type appBar struct {
	size     uint32
	window   uintptr
	callback uint32
	edge     uint32
	area     rect
	l        uintptr
}

func appBarMessage(id uint32, data *appBar) uintptr {
	data.size = uint32(unsafe.Sizeof(*data))
	answer := uintptr(0)
	theTray.aside(func() { answer = call(pAppBarMessage, uintptr(id), ptr(data)) })
	return answer
}

func taskbars() []uintptr {
	var list []uintptr
	if one := realTaskbar(); one != 0 {
		list = append(list, one)
	}
	other := uintptr(0)
	for {
		other = call(pFindWindowEx, 0, other, wide("Shell_SecondaryTrayWnd"), 0)
		if other == 0 {
			return list
		}
		list = append(list, other)
	}
}

// hideTaskbar hides the Windows taskbar and gives back how it was set. It has
// to hide itself first, or Windows would keep the room for it.
func hideTaskbar() uint32 {
	before := uint32(appBarMessage(4, &appBar{}))
	appBarMessage(10, &appBar{l: 1})
	keepTaskbarHidden()
	return before
}

func keepTaskbarHidden() {
	for _, one := range taskbars() {
		if isTrue(pIsWindowVisible, one) {
			call(pShowWindow, one, swHide)
		}
	}
}

func showTaskbar(before uint32) {
	for _, one := range taskbars() {
		call(pShowWindow, one, swShowNoFocus)
	}
	appBarMessage(10, &appBar{l: uintptr(before)})
}

// iconList finds the shortcuts on the wallpaper.
func iconList() uintptr {
	view := call(pFindWindowEx, call(pFindWindow, wide("Progman"), 0), 0, wide("SHELLDLL_DefView"), 0)
	for worker := uintptr(0); view == 0; {
		// With some wallpapers they are in another window.
		if worker = call(pFindWindowEx, 0, worker, wide("WorkerW"), 0); worker == 0 {
			return 0
		}
		view = call(pFindWindowEx, worker, 0, wide("SHELLDLL_DefView"), 0)
	}
	return call(pFindWindowEx, view, 0, wide("SysListView32"), 0)
}

func showIcons(show bool) {
	how := uintptr(swHide)
	if show {
		how = swShowNoFocus
	}
	if list := iconList(); list != 0 && isTrue(pIsWindowVisible, list) != show {
		call(pShowWindowAsync, list, how)
	}
}
