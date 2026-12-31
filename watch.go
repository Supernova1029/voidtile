package main

import (
	"sync"
	"time"
)

// watch looks at something of Windows again and again, beside the rest of the
// program, for as long as somebody wants to know it.
type watch[T any] struct {
	sync.Mutex
	now    T
	known  bool
	wanted time.Time
	busy   bool
	hurry  chan bool
}

// get gives what was found last. It never waits.
func (w *watch[T]) get(every time.Duration, look func() T, same func(a, b T) bool) T {
	w.Lock()
	defer w.Unlock()
	w.wanted = time.Now()
	if w.hurry == nil {
		w.hurry = make(chan bool, 1)
	}
	if !w.busy && !pretend.on {
		w.busy = true
		withObjects(func() {
			for {
				now := look()
				w.Lock()
				changed := !w.known || !same(w.now, now)
				w.now, w.known = now, true
				done := time.Since(w.wanted) > 15*time.Second
				w.busy = !done
				w.Unlock()
				if changed {
					call(pPostMessage, app.window, msgFresh, 0, 0)
				}
				if done {
					return
				}
				rest := time.NewTimer(every)
				select {
				case <-rest.C:
				case <-w.hurry:
				}
				rest.Stop()
			}
		})
	}
	return w.now
}

// again looks now, because something was just changed.
func (w *watch[T]) again() {
	w.Lock()
	defer w.Unlock()
	select {
	case w.hurry <- true:
	default:
	}
}

func equal[T comparable](a, b T) bool { return a == b }

func equalLists[T comparable](a, b []T) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if a[i] != b[i] {
			return false
		}
	}
	return true
}
