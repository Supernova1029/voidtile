package main

import (
	"math"
	"math/cmplx"
	"sync"
	"time"
	"unsafe"
)

// The bars that move with the music. This listens to what the PC plays, not to
// the microphone, and only while somebody looks at it.

const (
	soundSize = 2048
	soundBars = 60
)

var ears struct {
	sync.Mutex
	bars   [soundBars]float64
	wanted time.Time
	busy   bool
}

var (
	isAudio   = guid{0x1CB9AD4C, 0xDBFA, 0x4C32, [8]byte{0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2}}
	isCapture = guid{0xC8ADBD64, 0xE71E, 0x48A0, [8]byte{0xA4, 0xDE, 0x18, 0x5C, 0x39, 0x5C, 0xD3, 0x17}}
)

// heard gives how strong the tones are now, from low to high.
func heard() [soundBars]float64 {
	ears.Lock()
	defer ears.Unlock()
	if pretend.on {
		var all [soundBars]float64
		for i := range all {
			all[i] = 0.2 + 0.5*math.Pow(math.Sin(float64(i)*0.7)*math.Sin(float64(i)*0.13), 2)
		}
		return all
	}
	ears.wanted = time.Now()
	if !ears.busy {
		ears.busy = true
		withObjects(hear)
	}
	return ears.bars
}

func hear() {
	defer func() {
		ears.Lock()
		ears.busy, ears.bars = false, [soundBars]float64{}
		ears.Unlock()
	}()
	var list, device, audio, capture object
	if call(pCoCreate, ptr(&idEnumerator), 0, 23, ptr(&isEnumerator), ptr(&list)); list == nil {
		return
	}
	defer release(list)
	if ask(list, 4, 0, 1, ptr(&device)); device == nil {
		return
	}
	defer release(device)
	if ask(device, 3, ptr(&isAudio), 23, 0, ptr(&audio)); audio == nil {
		return
	}
	defer release(audio)
	var format *struct {
		tag, channels uint16
		rate, bytes   uint32
		align, bits   uint16
	}
	if ask(audio, 8, ptr(&format)); format == nil {
		return
	}
	defer call(pCoFree, uintptr(unsafe.Pointer(format)))
	channels, rate := int(format.channels), float64(format.rate)
	if format.bits != 32 || channels < 1 { // Windows mixes in 32 bits
		return
	}
	if ask(audio, 3, 0, 0x20000, 2000000, 0, uintptr(unsafe.Pointer(format)), 0) != 0 {
		return
	}
	if ask(audio, 14, ptr(&isCapture), ptr(&capture)); capture == nil {
		return
	}
	defer release(capture)
	ask(audio, 10)
	defer ask(audio, 11)

	var ring [soundSize]float64
	at, last := 0, time.Now()
	for {
		ears.Lock()
		idle := time.Since(ears.wanted) > time.Second
		ears.Unlock()
		if idle {
			return
		}
		got := false
		for {
			var data unsafe.Pointer
			var frames, flags uint32
			if answer := ask(capture, 3, ptr(&data), ptr(&frames), ptr(&flags), 0, 0); answer < 0 {
				return // these speakers are gone, and the next call finds the others
			} else if answer != 0 || frames == 0 {
				break
			}
			if data != nil {
				all := unsafe.Slice((*float32)(data), int(frames)*channels)
				for i := 0; i < len(all); i += channels {
					sum := 0.0
					if flags&2 == 0 {
						for _, one := range all[i : i+channels] {
							sum += float64(one)
						}
					}
					ring[at] = sum / float64(channels)
					at = (at + 1) % soundSize
				}
				got = true
			}
			ask(capture, 4, uintptr(frames))
		}
		if got {
			last = time.Now()
		} else if time.Since(last) > 5*time.Second {
			return // the same, if the user chose other speakers
		} else { // nothing plays
			for i := range ring {
				ring[i] *= 0.5
			}
		}
		now := tones(&ring, at, rate)
		ears.Lock()
		for i, one := range now {
			if one > ears.bars[i] {
				ears.bars[i] += (one - ears.bars[i]) * 0.6
			} else {
				ears.bars[i] += (one - ears.bars[i]) * 0.18
			}
		}
		ears.Unlock()
		time.Sleep(30 * time.Millisecond)
	}
}

// tones splits a sound into how much there is of each height.
func tones(ring *[soundSize]float64, at int, rate float64) (bars [soundBars]float64) {
	list := make([]complex128, soundSize)
	for i := range list {
		window := 0.5 - 0.5*math.Cos(2*math.Pi*float64(i)/soundSize)
		list[i] = complex(ring[(at+i)%soundSize]*window, 0)
	}
	for i, j := 1, 0; i < soundSize; i++ {
		bit := soundSize >> 1
		for ; j&bit != 0; bit >>= 1 {
			j ^= bit
		}
		if j ^= bit; i < j {
			list[i], list[j] = list[j], list[i]
		}
	}
	for size := 2; size <= soundSize; size <<= 1 {
		turn := cmplx.Rect(1, -2*math.Pi/float64(size))
		for from := 0; from < soundSize; from += size {
			w := complex(1, 0)
			for i := from; i < from+size/2; i++ {
				a, b := list[i], list[i+size/2]*w
				list[i], list[i+size/2] = a+b, a-b
				w *= turn
			}
		}
	}
	const low, high = 50.0, 10000.0
	for i := range bars {
		from := low * math.Pow(high/low, float64(i)/soundBars) / rate * soundSize
		to := low * math.Pow(high/low, float64(i+1)/soundBars) / rate * soundSize
		most := 0.0
		for n := int(from); n <= max(int(from), int(to)-1) && n < soundSize/2; n++ {
			most = max(most, cmplx.Abs(list[n]))
		}
		// In steps of what people hear, from quiet to loud. High tones are
		// always weaker.
		loud := 20*math.Log10(most/(soundSize/4)+1e-9) + float64(i)*0.35
		bars[i] = min(max((loud+62)/55, 0), 1)
	}
	return bars
}
