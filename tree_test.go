package main

import (
	"math/rand"
	"testing"
	"time"
)

func newTiles(n int) []*tile {
	list := make([]*tile, n)
	for i := range list {
		list[i] = &tile{window: uintptr(i + 1), least: point{100, 60}}
	}
	return list
}

// Every new window splits the last one, first beside and then below.
func TestDwindle(t *testing.T) {
	area, tiles := rect{0, 0, 1010, 610}, newTiles(3)
	var root *node
	for i, one := range tiles {
		var at *node
		if i > 0 {
			at = root.find(tiles[i-1])
		}
		root = root.split(at, one, false)
		root.turn(area, 10)
		root.place(area, 10)
	}
	want := []rect{{0, 0, 500, 610}, {510, 0, 1010, 300}, {510, 310, 1010, 610}}
	for i, one := range tiles {
		if got := root.find(one).box; got != want[i] {
			t.Errorf("window %d is at %v, wanted %v", i, got, want[i])
		}
	}

	// Only the edge that is moved moves.
	root.find(tiles[1]).edge("d", 100, 10)
	root.place(area, 10)
	want = []rect{{0, 0, 500, 610}, {510, 0, 1010, 400}, {510, 410, 1010, 610}}
	for i, one := range tiles {
		if got := root.find(one).box; got != want[i] {
			t.Errorf("after moving an edge, window %d is at %v, wanted %v", i, got, want[i])
		}
	}
	if root.find(tiles[1]).edge("r", 50, 10) {
		t.Error("the edge of the screen can't move")
	}

	root = root.remove(root.find(tiles[1]))
	root.place(area, 10)
	if got := root.find(tiles[2]).box; got != (rect{510, 0, 1010, 610}) {
		t.Error("the one beside it should get the room, not", got)
	}
}

func TestDrop(t *testing.T) {
	area, tiles := rect{0, 0, 1010, 610}, newTiles(3)
	build := func() *node {
		root := (*node)(nil).split(nil, tiles[0], false)
		root = root.split(root.find(tiles[0]), tiles[1], false)
		root = root.split(root.find(tiles[1]), tiles[2], false)
		root.turn(area, 10)
		return root
	}
	for _, c := range []struct {
		x, y float64
		want rect // of the first window, dropped on the third
	}{{0, 0, rect{510, 310, 1010, 610}}, {-0.9, 0, rect{510, 0, 755, 610}}, {0.9, 0.1, rect{765, 0, 1010, 610}}, {0, -0.9, rect{510, 0, 1010, 300}}, {0.2, 0.9, rect{510, 310, 1010, 610}}} {
		root := build()
		root = root.drop(root.find(tiles[0]), root.find(tiles[2]), c.x, c.y, 10)
		root.turn(area, 10)
		root.place(area, 10)
		if got := root.find(tiles[0]).box; got != c.want {
			t.Errorf("dropped at %v %v it is at %v, wanted %v", c.x, c.y, got, c.want)
		}
	}
}

// Whatever happens, nothing overlaps, no room is lost, and no window gets
// smaller than it can be.
func TestDwindleAlways(t *testing.T) {
	fits := 0
	for i := 0; i < 3000; i++ {
		area := rect{0, 0, 900 + rand.Int31n(2500), 700 + rand.Int31n(1500)}
		gap, tiles := rand.Int31n(20), newTiles(1+rand.Intn(8))
		var root *node
		for _, one := range tiles {
			one.least = point{100 + rand.Int31n(500), 60 + rand.Int31n(300)}
			var at *node
			if leaves := root.leaves(); len(leaves) > 0 {
				at = leaves[rand.Intn(len(leaves))]
			}
			root = root.split(at, one, rand.Intn(2) == 0)
		}
		for step := 0; step < 6; step++ {
			leaves := root.leaves()
			if len(leaves) == 0 {
				break
			}
			leaf := leaves[rand.Intn(len(leaves))]
			switch {
			case step == 0 || rand.Intn(3) == 0:
				if step > 0 {
					root = root.remove(leaf)
				}
				if root == nil {
					continue
				}
				if !root.turn(area, gap) {
					step = 99
					continue
				}
			default:
				leaf.edge([]string{"l", "r", "u", "d"}[rand.Intn(4)], rand.Int31n(800)-400, gap)
			}
			root.place(area, gap)
			fits++
			room := int64(0)
			leaves = root.leaves()
			for _, one := range leaves {
				r := one.box
				room += int64(r.width()+gap) * int64(r.height()+gap)
				if len(leaves) > 1 && (r.width() < one.tile.least.x || r.height() < one.tile.least.y) {
					t.Fatalf("%v is smaller than %v", r, one.tile.least)
				}
				for _, two := range leaves {
					o := two.box
					if one != two && r.left < o.right+gap && o.left < r.right+gap && r.top < o.bottom+gap && o.top < r.bottom+gap {
						t.Fatalf("%v and %v are too close", r, o)
					}
				}
			}
			if room != int64(area.width()+gap)*int64(area.height()+gap) {
				t.Fatal("some of the screen isn't used")
			}
		}
	}
	if fits < 3000 {
		t.Error("only", fits, "had room")
	}
}

// Discord needs much room. In whatever order these are opened, nothing may end
// up as a thin strip.
func TestNoStrips(t *testing.T) {
	area := rect{10, 10, 1590, 852}
	needs := []point{{802, 501}, {480, 200}, {300, 236}, {480, 200}, {450, 200}}
	orders := 0
	var try func(open []int)
	try = func(open []int) {
		if len(open) > 0 {
			orders++
			var root *node
			var last *tile
			for i, which := range open {
				one := &tile{window: uintptr(i + 1), least: needs[which]}
				targets := root.leaves()
				if last != nil { // it is in use
					nearestFirst(root.find(last), targets)
				}
				var ok bool
				if root, ok = root.add(one, targets, area, 8, goodEnough, 0); !ok {
					if len(open) < 5 {
						t.Error("no room for", open)
					}
					return // one of them has to wait
				}
				last = one
			}
			low := int32(270) // about a third
			if len(open) == 5 {
				low = 200
			}
			for _, leaf := range root.leaves() {
				if leaf.box.height() < low || leaf.box.width() < 300 {
					t.Errorf("opened as %v, one is only %dx%d", open, leaf.box.width(), leaf.box.height())
				}
			}
		}
		for i := range needs {
			used := false
			for _, o := range open {
				used = used || o == i
			}
			if !used {
				try(append(append([]int(nil), open...), i))
			}
		}
	}
	try(nil)
	if orders != 325 {
		t.Error(orders)
	}
}

func TestBetween(t *testing.T) {
	from, to := rect{0, 0, 100, 100}, rect{100, 50, 400, 250}
	if between(from, to, 0) != from || between(from, to, 1) != to {
		t.Error("it has to start and end right")
	}
	if half := between(from, to, movement{ms: 100}.at(50*time.Millisecond)); half.left <= 50 || half.left >= 100 {
		t.Error("the first half is the faster one", half)
	}
}

// Dragging an edge moves only that edge, also with more windows in a row.
func TestEdgeAlone(t *testing.T) {
	area := rect{0, 0, 600, 1220}
	for way := 0; way < 2; way++ { // (0 1) 2 and 0 (1 2)
		tiles := newTiles(3)
		for _, one := range tiles {
			one.least = point{100, 200}
		}
		var root *node
		root = root.split(nil, tiles[0], false)
		root = root.split(root.find(tiles[0]), tiles[1+way], false)
		root = root.split(root.find(tiles[way*2]), tiles[2-way], way == 1)
		if way == 0 {
			root = (*node)(nil).split(nil, tiles[0], false)
			root = root.split(root.find(tiles[0]), tiles[2], false)
			root = root.split(root.find(tiles[0]), tiles[1], false)
		}
		for _, s := range root.splits() {
			s.stacked, s.chosen = true, true
		}
		root.place(area, 10)
		box := func(i int) rect { return root.find(tiles[i]).box }
		if box(0) != (rect{0, 0, 600, 400}) || box(1) != (rect{0, 410, 600, 810}) || box(2) != (rect{0, 820, 600, 1220}) {
			t.Fatal("not even", way, box(0), box(1), box(2))
		}
		root.find(tiles[1]).edge("d", 60, 10)
		root.place(area, 10)
		if box(0).bottom != 400 || box(1) != (rect{0, 410, 600, 870}) || box(2).top != 880 {
			t.Error("the end", way, box(0), box(1), box(2))
		}
		root.find(tiles[1]).edge("u", -50, 10)
		root.place(area, 10)
		if box(0).bottom != 350 || box(1) != (rect{0, 360, 600, 870}) || box(2).top != 880 {
			t.Error("the start", way, box(0), box(1), box(2))
		}
		// Further than the neighbour can: then the next one has to give room too.
		root.find(tiles[0]).edge("d", 900, 10)
		root.place(area, 10)
		if box(0).bottom > 800 || box(1).height() < 200 || box(2).height() < 200 {
			t.Error("too far", way, box(0), box(1), box(2))
		}
	}
}

// A new window opens beside the one in use, whatever they need and whichever
// it is. The others stay where they are if that is possible.
func TestNearTheOneInUse(t *testing.T) {
	area, gap := rect{10, 10, 1590, 842}, int32(8)
	needs := []point{{802, 501}, {663, 200}, {480, 200}, {300, 236}, {450, 200}, {300, 200}}
	dice := rand.New(rand.NewSource(7))
	opened, near, moved := map[int]int{}, map[int]int{}, map[int]int{}
	for round := 0; round < 600; round++ {
		m := newManager(parse(""))
		m.config.leastWide, m.config.leastHigh = 300, 200
		key := screenKey{}
		var all []*tile
		order := dice.Perm(len(needs))[:2+dice.Intn(4)]
		var before map[*tile]rect
		for i, which := range order {
			var from *tile
			if i > 0 {
				from = all[dice.Intn(len(all))]
				from.used = m.uses + 1
				m.uses++
			}
			m.uses++
			one := &tile{window: uintptr(i + 1), least: needs[which], used: m.uses}
			all = append(all, one)
			slots := m.plan(all, area, one.window, key)
			if from == nil || len(slots) < len(all) {
				before = slots
				if from != nil {
					break // one has to wait
				}
				continue
			}
			opened[i+1]++
			wide, high := apart(slots[from], slots[one])
			if max(wide, high) <= gap+2 && min(wide, high) < 0 {
				near[i+1]++
			}
			room := before[from]
			a, b := from.least, one.least
			possible := max(a.y, b.y) <= room.height() && 2*max(a.x, b.x)+gap <= room.width() || max(a.x, b.x) <= room.width() && 2*max(a.y, b.y, 280)+gap <= room.height()
			for other, was := range before {
				if possible && other != from && slots[other] != was {
					moved[i+1]++
					break
				}
			}
			before = slots
		}
	}
	for n := 2; n <= 5; n++ {
		t.Logf("%d windows: %d opened, %.1f%% beside the one in use, another moved for nothing in %.1f%%", n, opened[n], 100*float64(near[n])/float64(opened[n]), 100*float64(moved[n])/float64(opened[n]))
		if near[n]*100 < opened[n]*90 {
			t.Error("too often far away")
		}
		if moved[n]*100 > opened[n]*5 {
			t.Error("the others move too often")
		}
	}
}
