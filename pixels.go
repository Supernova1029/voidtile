package main

import (
	"math"
	"unsafe"
)

// Smooth shapes, drawn right into the memory of a picture. GDI has no smooth
// edges, and the parts of Windows that do would cost megabytes.

type bitmapInfo struct {
	size                 uint32
	wide, high           int32
	planes, bits         uint16
	compression, bytes   uint32
	perMeterX, perMeterY int32
	used, important      uint32
}

// newCanvas makes a picture in memory.
func newCanvas(wide, high int32) *canvas {
	c := &canvas{area: rect{0, 0, max(wide, 1), max(high, 1)}}
	c.dc = call(pCreateDC, 0)
	c.memory()
	return c
}

func (c *canvas) memory() {
	info := bitmapInfo{size: 40, wide: c.area.right, high: -c.area.bottom, planes: 1, bits: 32}
	var raw unsafe.Pointer
	c.bitmap = call(pCreateDIBSection, c.dc, ptr(&info), 0, ptr(&raw), 0, 0)
	if raw != nil {
		c.bits = unsafe.Slice((*uint32)(raw), int(c.area.right)*int(c.area.bottom))
	}
	c.old = call(pSelectObject, c.dc, c.bitmap)
	call(pSetBkMode, c.dc, 1)
}

func (c *canvas) free() {
	c.bits = nil
	call(pSelectObject, c.dc, c.old)
	call(pDeleteObject, c.bitmap)
	call(pDeleteDC, c.dc)
}

// swapped changes between the order of colours in GDI and in memory.
func swapped(colour uint32) uint32 { return colour>>16&0xff | colour&0xff00 | colour&0xff<<16 }

// blend puts one colour over another, part of 256.
func blend(under, over, part uint32) uint32 {
	if part >= 256 {
		return over
	}
	rest := 256 - part
	return ((under&0xff00ff)*rest+(over&0xff00ff)*part)>>8&0xff00ff | ((under&0xff00)*rest+(over&0xff00)*part)>>8&0xff00
}

// covered turns the distance to an edge into how much of a pixel is inside.
func covered(distance float64) uint32 {
	switch {
	case distance <= -0.5:
		return 256
	case distance >= 0.5:
		return 0
	}
	return uint32((0.5 - distance) * 256)
}

func (c *canvas) clip(r rect) rect {
	return rect{max(r.left, 0), max(r.top, 0), min(r.right, c.area.right), min(r.bottom, c.area.bottom)}
}

func (c *canvas) row(y int32) []uint32 {
	return c.bits[int(y)*int(c.area.right) : int(y+1)*int(c.area.right)]
}

func (c *canvas) fill(r rect, colour uint32) {
	if r = c.clip(r); r.empty() || c.bits == nil {
		return
	}
	call(pGdiFlush)
	colour = swapped(colour)
	for y := r.top; y < r.bottom; y++ {
		row := c.row(y)[r.left:r.right]
		for i := range row {
			row[i] = colour
		}
	}
}

// curve fills a rectangle with round corners.
func (c *canvas) curve(r rect, radius float64, colour uint32) {
	radius = min(radius, float64(r.width())/2, float64(r.height())/2)
	if radius < 1 {
		c.fill(r, colour)
		return
	}
	if c.bits == nil {
		return
	}
	call(pGdiFlush)
	colour = swapped(colour)
	in := c.clip(r)
	for y := in.top; y < in.bottom; y++ {
		row := c.row(y)
		dy := max(float64(r.top)+radius-float64(y)-0.5, float64(y)+0.5-float64(r.bottom)+radius)
		for x := in.left; x < in.right; x++ {
			dx := max(float64(r.left)+radius-float64(x)-0.5, float64(x)+0.5-float64(r.right)+radius)
			if dx <= 0 || dy <= 0 {
				row[x] = colour
			} else if part := covered(math.Hypot(dx, dy) - radius); part > 0 {
				row[x] = blend(row[x], colour, part)
			}
		}
	}
}

// ring draws a part of a circle with round ends. Angles go with the clock,
// from the top, in turns.
func (c *canvas) ring(x, y, radius, thick, from, turns float64, colour uint32) {
	if c.bits == nil || turns <= 0 {
		return
	}
	call(pGdiFlush)
	colour = swapped(colour)
	end := func(turn float64) (float64, float64) {
		return x + radius*math.Sin(turn*2*math.Pi), y - radius*math.Cos(turn*2*math.Pi)
	}
	x1, y1 := end(from)
	x2, y2 := end(from + turns)
	far := int32(radius + thick/2 + 2)
	in := c.clip(rect{int32(x) - far, int32(y) - far, int32(x) + far + 1, int32(y) + far + 1})
	for py := in.top; py < in.bottom; py++ {
		row := c.row(py)
		for px := in.left; px < in.right; px++ {
			dx, dy := float64(px)+0.5-x, float64(py)+0.5-y
			away := math.Abs(math.Hypot(dx, dy)-radius) - thick/2
			if away > 0.5 {
				continue
			}
			turn := math.Atan2(dx, -dy)/(2*math.Pi) - from
			if turn -= math.Floor(turn); turn > turns {
				away = min(math.Hypot(dx+x-x1, dy+y-y1), math.Hypot(dx+x-x2, dy+y-y2)) - thick/2
			}
			if part := covered(away); part > 0 {
				row[px] = blend(row[px], colour, part)
			}
		}
	}
}

// image is a small picture with see-through parts, ready to draw.
type image struct {
	wide, high int32
	bits       []uint32
}

// readImage takes a bitmap of Windows over, and deletes it.
func readImage(bitmap uintptr) *image {
	defer call(pDeleteObject, bitmap)
	var about struct {
		kind, wide, high, bytes int32
		planes, bits            uint16
		at                      uintptr
	}
	if call(pGetObject, bitmap, unsafe.Sizeof(about), ptr(&about)) == 0 || about.wide <= 0 || about.high <= 0 || about.wide > 4096 || about.high > 4096 {
		return nil
	}
	i := &image{about.wide, about.high, make([]uint32, int(about.wide)*int(about.high))}
	info := bitmapInfo{size: 40, wide: i.wide, high: -i.high, planes: 1, bits: 32}
	dc := call(pCreateDC, 0)
	call(pGetDIBits, dc, bitmap, 0, uintptr(i.high), uintptr(unsafe.Pointer(&i.bits[0])), ptr(&info), 0)
	call(pDeleteDC, dc)
	seen := false
	for _, one := range i.bits {
		seen = seen || one>>24 != 0
	}
	if !seen { // it has nothing see-through
		for at := range i.bits {
			i.bits[at] |= 0xff000000
		}
	}
	return i
}

// picture draws an image so that it fills a place, with round corners.
func (c *canvas) picture(i *image, r rect, radius float64) {
	if i == nil || c.bits == nil || r.empty() {
		return
	}
	call(pGdiFlush)
	scale := min(float64(i.wide)/float64(r.width()), float64(i.high)/float64(r.height()))
	left, top := (float64(i.wide)-scale*float64(r.width()))/2, (float64(i.high)-scale*float64(r.height()))/2
	in := c.clip(r)
	for y := in.top; y < in.bottom; y++ {
		row := c.row(y)
		sy := min(int(top+(float64(y-r.top)+0.5)*scale), int(i.high)-1)
		dy := max(float64(r.top)+radius-float64(y)-0.5, float64(y)+0.5-float64(r.bottom)+radius)
		for x := in.left; x < in.right; x++ {
			sx := min(int(left+(float64(x-r.left)+0.5)*scale), int(i.wide)-1)
			one := i.bits[sy*int(i.wide)+sx]
			part := uint32(256)
			if dx := max(float64(r.left)+radius-float64(x)-0.5, float64(x)+0.5-float64(r.right)+radius); radius > 0 && dx > 0 && dy > 0 {
				part = covered(math.Hypot(dx, dy) - radius)
			}
			alpha := one >> 24
			if alpha += alpha >> 7; alpha == 0 || part == 0 {
				continue
			}
			// The colours are already multiplied by how solid they are.
			rest := 256 - alpha*part>>8
			under := row[x]
			row[x] = (((under&0xff00ff)*rest+(one&0xff00ff)*part)>>8)&0xff00ff | (((under&0xff00)*rest+(one&0xff00)*part)>>8)&0xff00
		}
	}
}
