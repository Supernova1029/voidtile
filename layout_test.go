package main

import (
	"math/rand"
	"testing"
)

func TestArrange(t *testing.T) {
	area := rect{0, 0, 1000, 600}
	got := arrange(area, 3, 0, false, 0.7, 10, 4)
	want := []rect{{0, 0, 693, 600}, {703, 0, 1000, 295}, {703, 305, 1000, 600}}
	for i := range want {
		if got[i] != want[i] {
			t.Errorf("place %d is %v, wanted %v", i, got[i], want[i])
		}
	}
	// The last one gets the focus and grows where it is: on the right.
	got = arrange(area, 3, 2, true, 0.7, 10, 4)
	if got[2] != (rect{307, 0, 1000, 600}) || got[0].right != 297 || got[0].bottom != 295 {
		t.Error(got)
	}
}

// Whatever the numbers, windows stay inside the area, never overlap, and are
// never smaller than they can be.
func TestFitAlways(t *testing.T) {
	fits := 0
	for i := 0; i < 20000; i++ {
		area := rect{rand.Int31n(500) - 250, rand.Int31n(500) - 250, 0, 0}
		area.right, area.bottom = area.left+800+rand.Int31n(3000), area.top+800+rand.Int31n(3000)
		n, gap := 1+rand.Intn(12), rand.Int31n(20)
		least := make([]point, n)
		for i := range least {
			least[i] = point{100 + rand.Int31n(700), 60 + rand.Int31n(500)}
		}
		focus := rand.Intn(n)
		list, ok := fit(area, least, focus, rand.Intn(2) == 0, 0.4+rand.Float64()*0.45, gap, 1+rand.Intn(6))
		if !ok {
			continue
		}
		fits++
		for a, one := range list {
			if one.width() < least[a].x || one.height() < least[a].y {
				t.Fatalf("%v is smaller than %v", one, least[a])
			}
			if one.left < area.left || one.top < area.top || one.right > area.right || one.bottom > area.bottom {
				t.Fatalf("%v is outside of %v", one, area)
			}
			for b, two := range list {
				if a != b && one.left < two.right+gap && two.left < one.right+gap && one.top < two.bottom+gap && two.top < one.bottom+gap {
					t.Fatalf("%v and %v are too close, gap %d", one, two, gap)
				}
			}
		}
	}
	if fits < 5000 {
		t.Error("only", fits, "had room")
	}
}

// Discord can't be narrower than 816, and still has to go beside a terminal.
func TestFitWide(t *testing.T) {
	area := rect{10, 10, 1590, 852}
	list, ok := fit(area, []point{{480, 103}, {816, 508}, {161, 243}}, 0, false, 0.68, 8, 4)
	if !ok || list[1].width() != 816 || list[0].width() != 1580-8-816 {
		t.Error(list, ok)
	}
	if _, ok := fit(area, []point{{816, 508}, {816, 508}}, 0, false, 0.68, 8, 4); ok {
		t.Error("two of those can't fit")
	}
}

func TestNeighbour(t *testing.T) {
	list := arrange(rect{0, 0, 1000, 600}, 3, 0, false, 0.7, 10, 4)
	for _, c := range []struct {
		from int
		to   string
		want int
	}{{0, "r", 1}, {0, "l", -1}, {1, "l", 0}, {1, "d", 2}, {2, "u", 1}, {2, "d", -1}} {
		if got := neighbour(list, c.from, c.to); got != c.want {
			t.Errorf("from %d %s gave %d, wanted %d", c.from, c.to, got, c.want)
		}
	}
}

func TestWithin(t *testing.T) {
	area := rect{0, 0, 1600, 852}
	for _, one := range [][2]rect{
		{{100, 100, 500, 400}, {100, 100, 500, 400}},
		{{792, 462, 1691, 988}, {701, 326, 1600, 852}},
		{{-50, -20, 350, 280}, {0, 0, 400, 300}},
		{{-100, 50, 1900, 950}, {0, 0, 1600, 852}},
	} {
		if got := one[0].within(area); got != one[1] {
			t.Errorf("%v became %v and not %v", one[0], got, one[1])
		}
	}
}
