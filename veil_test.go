package main

import (
	"sync"
	"testing"
	"time"
)

// A busy desktop doesn't do what we ask for a while. No window may stay hidden
// then, and one may not hold up the others.
func TestNoneStaysHidden(t *testing.T) {
	const slow, quick = 1, 2
	var lock sync.Mutex
	hidden, asked := map[uintptr]bool{}, 0
	c := cloaks{
		set: func(_ *object, window uintptr, on bool) bool {
			lock.Lock()
			defer lock.Unlock()
			if window == slow && !on {
				if asked++; asked < 70 { // more than a second
					return false
				}
			}
			hidden[window] = on
			return true
		},
		who: func(window uintptr) uint32 {
			lock.Lock()
			defer lock.Unlock()
			if hidden[window] {
				return 2
			}
			return 0
		},
		there: func(uintptr) bool { return true },
	}
	for _, window := range []uintptr{slow, quick} {
		veiled.Store(window, true)
		<-c.ask(window, true)
	}
	first, second := c.ask(slow, false), c.ask(quick, false)
	select {
	case <-second:
	case <-time.After(500 * time.Millisecond):
		t.Error("the slow one holds up the other")
	}
	if _, still := veiled.Load(uintptr(slow)); !still {
		t.Error("the slow one counts as shown too early")
	}
	select {
	case <-first:
	case <-time.After(10 * time.Second):
		t.Fatal("the slow one stays hidden")
	}
	if _, still := veiled.Load(uintptr(slow)); still || c.who(slow) != 0 {
		t.Error("the slow one is still hidden")
	}

	// Hidden again while an old wish to show it still waits.
	asked = 0
	hidden[slow] = true
	c.ask(slow, false)
	time.Sleep(50 * time.Millisecond)
	<-c.ask(slow, true)
	time.Sleep(2 * time.Second)
	if c.who(slow) != 2 {
		t.Error("an old wish showed it")
	}
}
