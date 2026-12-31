package main

import (
	"math"
	"sync"
	"syscall"
	"time"
	"unsafe"
)

// Pictures from files and album covers, also ones that move. GDI+ reads them;
// it is part of Windows, and only loaded for this.

var (
	gdiplus      = syscall.NewLazyDLL("gdiplus.dll")
	pPlusStart   = gdiplus.NewProc("GdiplusStartup")
	pPlusFile    = gdiplus.NewProc("GdipCreateBitmapFromFile")
	pPlusStream  = gdiplus.NewProc("GdipCreateBitmapFromStream")
	pPlusMemory  = gdiplus.NewProc("GdipCreateBitmapFromScan0")
	pPlusPen     = gdiplus.NewProc("GdipGetImageGraphicsContext")
	pPlusSmooth  = gdiplus.NewProc("GdipSetInterpolationMode")
	pPlusOffset  = gdiplus.NewProc("GdipSetPixelOffsetMode")
	pPlusDraw    = gdiplus.NewProc("GdipDrawImageRectI")
	pPlusPenDone = gdiplus.NewProc("GdipDeleteGraphics")
	pPlusDone    = gdiplus.NewProc("GdipDisposeImage")
	pPlusWide    = gdiplus.NewProc("GdipGetImageWidth")
	pPlusHigh    = gdiplus.NewProc("GdipGetImageHeight")
	pPlusCount   = gdiplus.NewProc("GdipImageGetFrameCount")
	pPlusTurn    = gdiplus.NewProc("GdipImageSelectActiveFrame")
	pPlusSize    = gdiplus.NewProc("GdipGetPropertyItemSize")
	pPlusAbout   = gdiplus.NewProc("GdipGetPropertyItem")
	plusOnce     sync.Once
	inTime       = guid{0x6AEDBD6D, 0x3FB5, 0x418A, [8]byte{0x83, 0xA6, 0x7F, 0x45, 0x22, 0x9D, 0xC8, 0x72}}
)

func startPlus() bool {
	if pPlusStart.Find() != nil {
		return false
	}
	plusOnce.Do(func() {
		var token uintptr
		start := struct {
			version uint32
			debug   uintptr
			a, b    int32
		}{version: 1}
		call(pPlusStart, ptr(&token), ptr(&start), 0)
	})
	return true
}

// film is a picture, or several that follow each other.
type film struct {
	frames []*image
	ends   []time.Duration // when each is over
}

// now gives the picture to show at this moment.
func (f *film) now(at time.Duration) *image {
	if f == nil || len(f.frames) == 0 {
		return nil
	}
	if all := f.ends[len(f.ends)-1]; len(f.frames) > 1 && all > 0 {
		at %= all
		for i, end := range f.ends {
			if at < end {
				return f.frames[i]
			}
		}
	}
	return f.frames[0]
}

// develop turns a picture of GDI+ into ours, not larger than asked, and frees
// the first.
func develop(source uintptr, most int32) *film {
	if source == 0 {
		return nil
	}
	defer call(pPlusDone, source)
	var wide, high, count uint32
	call(pPlusWide, source, ptr(&wide))
	call(pPlusHigh, source, ptr(&high))
	if wide == 0 || high == 0 {
		return nil
	}
	call(pPlusCount, source, ptr(&inTime), ptr(&count))
	count = min(max(count, 1), 60)
	scale := min(1, float64(most)/float64(min(wide, high)))
	w, h := max(1, int32(float64(wide)*scale+0.5)), max(1, int32(float64(high)*scale+0.5))
	if int(w)*int(h) > 4<<20 {
		return nil
	}
	var waits []uint32
	if count > 1 {
		var size uint32
		if call(pPlusSize, source, 0x5100, ptr(&size)); size > 0 && size < 1<<16 {
			room := make([]uint64, size/8+1)
			if call(pPlusAbout, source, 0x5100, uintptr(size), uintptr(unsafe.Pointer(&room[0]))) == 0 {
				one := (*struct {
					id, bytes uint32
					kind      uint16
					at        unsafe.Pointer
				})(unsafe.Pointer(&room[0]))
				waits = append(waits, unsafe.Slice((*uint32)(one.at), one.bytes/4)...)
			}
		}
	}
	f := &film{}
	end := time.Duration(0)
	for i := uint32(0); i < count; i++ {
		if count > 1 {
			call(pPlusTurn, source, ptr(&inTime), uintptr(i))
		}
		one := &image{w, h, make([]uint32, int(w)*int(h))}
		var target, pen uintptr
		call(pPlusMemory, uintptr(w), uintptr(h), uintptr(w*4), 0xE200B, uintptr(unsafe.Pointer(&one.bits[0])), ptr(&target))
		if target == 0 {
			return nil
		}
		call(pPlusPen, target, ptr(&pen))
		call(pPlusSmooth, pen, 7)
		call(pPlusOffset, pen, 4)
		call(pPlusDraw, pen, source, 0, 0, uintptr(w), uintptr(h))
		call(pPlusPenDone, pen)
		call(pPlusDone, target)
		wait := 100 * time.Millisecond
		if int(i) < len(waits) && waits[i] > 1 {
			wait = time.Duration(waits[i]) * 10 * time.Millisecond
		}
		end += wait
		f.frames, f.ends = append(f.frames, one), append(f.ends, end)
	}
	return f
}

// album keeps the pictures of open panels.
var album struct {
	sync.Mutex
	list map[string]*film
}

// filmOf gives a picture from a file, or nothing yet while it is being read.
func filmOf(name string, most int32) *film {
	name = filled(name)
	album.Lock()
	defer album.Unlock()
	if one, known := album.list[name]; known {
		return one
	}
	if album.list == nil {
		album.list = map[string]*film{}
	}
	album.list[name] = nil
	go func() {
		if !startPlus() {
			return
		}
		var source uintptr
		call(pPlusFile, wide(name), ptr(&source))
		one := develop(source, most)
		album.Lock()
		if album.list != nil {
			album.list[name] = one
		}
		album.Unlock()
		if one != nil {
			call(pPostMessage, app.window, msgFresh, 0, 0)
		}
	}()
	return nil
}

func dropPictures() {
	album.Lock()
	album.list = nil
	album.Unlock()
}

// smooth draws an image in a circle or a round box, and mixes the pixels next
// to each other when it has another size.
func (c *canvas) smooth(i *image, r rect, radius float64, whole bool) {
	if i == nil || c.bits == nil || r.empty() {
		return
	}
	call(pGdiFlush)
	across, down := float64(i.wide)/float64(r.width()), float64(i.high)/float64(r.height())
	scale := min(across, down)
	if whole { // all of it can be seen, and there may be room beside it
		scale = max(across, down)
	}
	left, top := (float64(i.wide)-scale*float64(r.width()))/2, (float64(i.high)-scale*float64(r.height()))/2
	in := c.clip(r)
	at := func(x, y int) uint32 {
		if whole && (x < 0 || y < 0 || x >= int(i.wide) || y >= int(i.high)) {
			return 0
		}
		x, y = min(max(x, 0), int(i.wide)-1), min(max(y, 0), int(i.high)-1)
		return i.bits[y*int(i.wide)+x]
	}
	mix := func(a, b, part uint32) uint32 {
		rest := 256 - part
		return ((a&0xff00ff)*rest+(b&0xff00ff)*part)>>8&0xff00ff | ((a>>8&0xff00ff)*rest+(b>>8&0xff00ff)*part)&0xff00ff00
	}
	for y := in.top; y < in.bottom; y++ {
		row := c.row(y)
		fy := top + (float64(y-r.top)+0.5)*scale - 0.5
		sy := math.Floor(fy)
		py := uint32((fy - sy) * 256)
		dy := max(float64(r.top)+radius-float64(y)-0.5, float64(y)+0.5-float64(r.bottom)+radius)
		for x := in.left; x < in.right; x++ {
			part := uint32(256)
			if dx := max(float64(r.left)+radius-float64(x)-0.5, float64(x)+0.5-float64(r.right)+radius); radius > 0 && dx > 0 && dy > 0 {
				if part = covered(math.Hypot(dx, dy) - radius); part == 0 {
					continue
				}
			}
			fx := left + (float64(x-r.left)+0.5)*scale - 0.5
			sx := math.Floor(fx)
			px := uint32((fx - sx) * 256)
			nx, ny := int(sx), int(sy)
			one := mix(mix(at(nx, ny), at(nx+1, ny), px), mix(at(nx, ny+1), at(nx+1, ny+1), px), py)
			alpha := one >> 24
			if alpha += alpha >> 7; alpha == 0 {
				continue
			}
			rest := 256 - alpha*part>>8
			under := row[x]
			row[x] = (((under&0xff00ff)*rest+(one&0xff00ff)*part)>>8)&0xff00ff | (((under&0xff00)*rest+(one&0xff00)*part)>>8)&0xff00
		}
	}
}
