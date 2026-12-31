package main

import (
	"os"
	"unsafe"
)

// preview puts the whole screen together in one picture. Only for tests: on
// their invisible desktop there is nothing to see otherwise.
func preview() {
	full := aboutMonitor(primaryMonitor()).full
	c := newCanvas(full.width(), full.height())
	defer c.free()
	c.fill(c.area, 0x806040)
	begin()
	var source uintptr
	if startPlus() {
		call(pPlusFile, wide(wallpaper()), ptr(&source))
	}
	if f := develop(source, full.width()); f != nil {
		c.smooth(f.frames[0], c.area, 0, false)
	}
	conf := app.config
	for _, t := range app.manager.tiles {
		if t.workspace == app.manager.workspace && !t.slot.empty() {
			colour := conf.passive
			if t.window == inFront() {
				colour = conf.active
			}
			c.curve(t.slot, 9, colour)
			c.curve(t.slot.shrink(1), 8, 0x302820)
			c.text(t.slot, t.title, fontFor(fontKey{name: "Segoe UI", size: 14, weight: 400}), 0xc0c0c0, textCentre)
		}
	}
	over := func(from *canvas, at rect) {
		call(pGdiFlush)
		for y := int32(0); y < from.area.bottom; y++ {
			for x, one := range from.row(y) {
				tx, ty := at.left+int32(x), at.top+y
				if tx < 0 || ty < 0 || tx >= c.area.right || ty >= c.area.bottom {
					continue
				}
				under := &c.row(ty)[tx]
				rest := 255 - one>>24
				rest += rest >> 7
				*under = ((*under&0xff00ff)*rest>>8)&0xff00ff + ((*under&0xff00)*rest>>8)&0xff00 + one&0xffffff
			}
		}
	}
	space := inner(conf)
	if conf.frame > 0 {
		colour := conf.frameColour()
		for _, r := range []rect{{0, 0, full.right, space.top}, {0, space.bottom, full.right, full.bottom}, {0, 0, space.left, full.bottom}, {space.right, 0, full.right, full.bottom}} {
			c.fill(r, colour)
		}
		corners(conf, func(one *canvas, at point) {
			over(one, rect{at.x, at.y, at.x + one.area.right, at.y + one.area.bottom})
			one.free()
		})
	}
	if app.bar != nil {
		at := outerRect(app.bar.window)
		one := newCanvas(at.width(), at.height())
		app.bar.paintOn(one)
		call(pGdiFlush)
		for i := range one.bits {
			one.bits[i] |= 0xff000000
		}
		over(one, at)
		one.free()
	}
	for _, p := range theShell.open {
		if p.conf.dim > 0 {
			for i := range c.bits {
				c.bits[i] = blend(c.bits[i], 0, uint32(p.conf.dim)*256/100)
			}
		}
	}
	for _, p := range theShell.open {
		if p.out != nil {
			over(p.out, rect{p.at.x, p.at.y, 0, 0})
		}
	}
	raw := unsafe.Slice((*byte)(unsafe.Pointer(&c.bits[0])), len(c.bits)*4)
	name := os.Getenv("VOIDTILE_STATE") + ".raw"
	os.WriteFile(name+"~", raw, 0o644)
	os.Rename(name+"~", name)
}
