package main

import (
	"syscall"
)

// canvas draws to memory first and then to a window at once, so that nothing
// flickers.
type canvas struct {
	dc, screen, bitmap, old uintptr
	window                  uintptr
	info                    paintInfo
	area                    rect
	bits                    []uint32 // the picture itself
}

func startPaint(window uintptr) *canvas {
	c := &canvas{window: window}
	c.screen = call(pBeginPaint, window, ptr(&c.info))
	call(pGetClientRect, window, ptr(&c.area))
	c.dc = call(pCreateDC, c.screen)
	c.memory()
	return c
}

func (c *canvas) finish() {
	call(pBitBlt, c.screen, 0, 0, num(c.area.right), num(c.area.bottom), c.dc, 0, 0, 0x00CC0020)
	c.free()
	call(pEndPaint, c.window, ptr(&c.info))
}

func (c *canvas) round(r rect, corner int32, colour uint32) { c.curve(r, float64(corner)/2, colour) }

const (
	textLeft   = 0x8824 // one line, in the middle of the height, cut off with ...
	textCentre = 0x8825
	textRight  = 0x8826
	textWrap   = 0x0810
)

func (c *canvas) text(r rect, text string, font uintptr, colour uint32, how uint32) {
	if greyText && c.bits != nil && inkwell.bits == nil && !r.empty() {
		c.ink(r, colour, func(on *canvas, at rect) { on.text(at, text, font, 0xffffff, how) })
		return
	}
	old := call(pSelectObject, c.dc, font)
	call(pSetTextColor, c.dc, uintptr(colour))
	list, _ := syscall.UTF16FromString(text)
	call(pDrawText, c.dc, ptr(&list[0]), uintptr(len(list)-1), ptr(&r), uintptr(how))
	call(pSelectObject, c.dc, old)
}

// inkwell is where gray text is drawn first, in white on black.
var inkwell canvas

// ink draws text by hand. Windows makes dark text on something light thinner
// than the other way around, and this way both are the same.
func (c *canvas) ink(r rect, colour uint32, draw func(*canvas, rect)) {
	on := newCanvas(r.width(), r.height())
	defer on.free()
	if on.bits == nil {
		return
	}
	inkwell = *on // so that this doesn't call itself
	draw(on, on.area)
	inkwell = canvas{}
	call(pGdiFlush)
	dark := colour>>8&0xff < 110
	colour = swapped(colour)
	in := c.clip(r)
	for y := in.top; y < in.bottom; y++ {
		row, from := c.row(y), on.row(y-r.top)
		for x := in.left; x < in.right; x++ {
			if n := from[x-r.left] & 0xff; n > 0 {
				if dark { // a little of that difference looks right
					n = (n*n/255 + 2*n) / 3
				}
				row[x] = blend(row[x], colour, n+n>>7)
			}
		}
	}
}

func (c *canvas) width(text string, font uintptr) int32 {
	old := call(pSelectObject, c.dc, font)
	list, _ := syscall.UTF16FromString(text)
	var size point
	call(pGetTextExtentPoint, c.dc, ptr(&list[0]), uintptr(len(list)-1), ptr(&size))
	call(pSelectObject, c.dc, old)
	return size.x
}

func (c *canvas) icon(icon uintptr, x, y, size int32) {
	call(pDrawIconEx, c.dc, num(x), num(y), icon, num(size), num(size), 0, 0, 3)
}

func newFont(name string, points, weight int32) uintptr {
	height := -points * dots() / 72
	return call(pCreateFont, num(height), 0, 0, 0, num(weight), 0, 0, 0, 1, 0, 0, 5, 0, wide(name))
}

// scaled turns a size from the settings into pixels of this screen.
func scaled(n int32) int32 { return n * dots() / 96 }

// iconOf asks a window for its small icon. It doesn't wait for windows that
// hang.
func iconOf(window uintptr) uintptr {
	for _, which := range []uintptr{2, 0, 1} {
		var icon uintptr
		if call(pSendMessageTimeout, window, wmGetIcon, which, 0, 2, 50, ptr(&icon)) == 0 {
			break // it is busy, and would be for the others too
		}
		if icon != 0 {
			return icon
		}
	}
	for _, which := range []int32{-34, -14} {
		if icon := call(pGetClassLongPtr, window, num(which)); icon != 0 {
			return icon
		}
	}
	return 0
}
