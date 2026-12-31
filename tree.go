package main

import (
	"math/bits"
	"sort"
)

// The dwindle layout, as in Hyprland: every new window splits the place of
// another one in two. A node is either a window or such a split.
type node struct {
	up, a, b *node
	tile     *tile
	share    float64 // how much of the length a gets, if the user chose that
	moved    bool    // the user did
	stacked  bool    // a is above b, not beside it
	chosen   bool    // the user decided that, so keep it
	box      rect
}

func (n *node) leaves() []*node {
	if n == nil {
		return nil
	}
	if n.tile != nil {
		return []*node{n}
	}
	return append(n.a.leaves(), n.b.leaves()...)
}

func (n *node) splits() []*node {
	if n == nil || n.tile != nil {
		return nil
	}
	return append([]*node{n}, append(n.a.splits(), n.b.splits()...)...)
}

func (n *node) find(t *tile) *node {
	for _, leaf := range n.leaves() {
		if leaf.tile == t {
			return leaf
		}
	}
	return nil
}

// split puts a window beside another one. It gives the new root.
func (n *node) split(at *node, t *tile, first bool) *node {
	if n == nil {
		return &node{tile: t}
	}
	s := &node{up: at.up, share: 0.5}
	s.a, s.b = at, &node{tile: t, up: s}
	if first {
		s.a, s.b = s.b, s.a
	}
	root := n
	switch {
	case at.up == nil:
		root = s
	case at.up.a == at:
		at.up.a = s
	default:
		at.up.b = s
	}
	at.up = s
	return root
}

// remove takes a window out. The one beside it gets the room.
func (n *node) remove(leaf *node) *node {
	s := leaf.up
	if s == nil {
		return nil
	}
	other := s.a
	if other == leaf {
		other = s.b
	}
	other.up = s.up
	switch {
	case s.up == nil:
		return other
	case s.up.a == s:
		s.up.a = other
	default:
		s.up.b = other
	}
	return n
}

// smallest gives the smallest size that a part of the tree can have.
func (n *node) smallest(gap int32) point {
	if n.tile != nil {
		return n.tile.least
	}
	a, b := n.a.smallest(gap), n.b.smallest(gap)
	if n.stacked {
		return point{max(a.x, b.x), a.y + gap + b.y}
	}
	return point{a.x + gap + b.x, max(a.y, b.y)}
}

// place gives every part of the tree its box.
func (n *node) place(box rect, gap int32) {
	if n == nil {
		return
	}
	n.box = box
	if n.tile != nil {
		return
	}
	n.even(gap)
	a, b := n.a.smallest(gap), n.b.smallest(gap)
	if n.stacked {
		first := part(box.height()-gap, n.share, a.y, b.y)
		n.a.place(rect{box.left, box.top, box.right, box.top + first}, gap)
		n.b.place(rect{box.left, box.top + first + gap, box.right, box.bottom}, gap)
		return
	}
	first := part(box.width()-gap, n.share, a.x, b.x)
	n.a.place(rect{box.left, box.top, box.left + first, box.bottom}, gap)
	n.b.place(rect{box.left + first + gap, box.top, box.right, box.bottom}, gap)
}

// row counts what is next to each other in one direction, in one row. A part
// that is divided the other way counts as one: what happens in there doesn't
// change the size of the rest.
func (n *node) row(stacked bool) int {
	switch {
	case n.tile != nil:
		return 1
	case n.stacked == stacked:
		return n.a.row(stacked) + n.b.row(stacked)
	}
	return 1
}

// even divides the room of a split fairly: with three windows above each
// other, each gets a third, and not one a half and the others a quarter.
func (n *node) even(gap int32) {
	if n.moved {
		return
	}
	a, b, length := n.a.row(n.stacked), n.b.row(n.stacked), n.box.width()
	if n.stacked {
		length = n.box.height()
	}
	n.share = float64(a) / float64(a+b)
	if length > gap { // the gaps count too
		n.share = (n.share*float64(length+gap) - float64(gap)) / float64(length-gap)
	}
}

func part(length int32, share float64, least, other int32) int32 {
	return max(min(int32(float64(length)*share+0.5), length-other), least)
}

func (n *node) fits(box rect, gap int32) bool {
	if n == nil || n.tile != nil {
		return true // a single window can't do better than the whole screen
	}
	need := n.smallest(gap)
	return need.x <= box.width() && need.y <= box.height()
}

// turn decides for each split whether the two go beside or above each other:
// along the longer side, unless that leaves too little room for a program. It
// reports false if there is no way to fit them all.
func (n *node) turn(box rect, gap int32) bool {
	n.turnFreely(box, gap)
	n.place(box, gap)
	if n.fits(box, gap) && n.balance(box) >= wellBalanced {
		return true
	}
	splits := n.splits()
	if len(splits) > 8 {
		splits = splits[len(splits)-8:]
	}
	before := make([]bool, len(splits))
	for i, s := range splits {
		before[i] = s.stacked
	}
	use := func(way uint) {
		for i, s := range splits {
			s.stacked = before[i] != (way>>i&1 == 1)
		}
	}
	best, found := 0.0, false
	chosen := uint(0)
	for way := uint(0); way < 1<<len(splits); way++ {
		allowed := true
		for i, s := range splits {
			allowed = allowed && (way>>i&1 == 0 || !s.chosen)
		}
		if use(way); !n.fits(box, gap) {
			continue
		}
		n.place(box, gap)
		// As few changes as possible, and rather not what the user chose.
		score := n.balance(box) - 0.03*float64(bits.OnesCount(way))
		if !allowed {
			score -= 1
		}
		if !found || score > best {
			best, chosen, found = score, way, true
		}
	}
	use(chosen)
	n.place(box, gap)
	return found
}

// wellBalanced is good enough not to look for something better.
const wellBalanced = 0.9

// balance tells how evenly the room is divided, up to 1. It is low if a
// program that needs much leaves only a strip for the one beside it.
func (n *node) balance(all rect) float64 {
	if n == nil {
		return 1
	}
	return n.evenness(all)
}

// evenness is the balance of only this part of the screen.
func (n *node) evenness(all rect) float64 {
	worst := 1.0
	for _, s := range n.splits() {
		if s.moved {
			continue // the user wanted it like that
		}
		a, b := s.a.box.width(), s.b.box.width()
		if s.stacked {
			a, b = s.a.box.height(), s.b.box.height()
		}
		each, other := float64(a)/float64(s.a.row(s.stacked)), float64(b)/float64(s.b.row(s.stacked))
		worst = min(worst, 2*min(each, other)/max(1, each+other))
	}
	for _, leaf := range n.leaves() {
		// Lower than a third of the screen or narrower than a fifth is little.
		worst = min(worst, float64(leaf.box.height())/float64(all.height())*3, float64(leaf.box.width())/float64(all.width())*5)
	}
	return worst
}

// goodEnough is what a new window accepts to be beside the one in use. With
// less, one of them would be only a strip.
const goodEnough = 0.8

// add gives a new window a place, by splitting one of the others. The first
// one where that works out well enough is taken, or else the one that works out
// best. It should end up beside the window that near names, if any. It reports
// false if there is no room.
func (n *node) add(t *tile, targets []*node, area rect, gap int32, enough float64, near uintptr) (*node, bool) {
	if n == nil {
		n = n.split(nil, t, false)
		n.place(area, gap)
		return n, true
	}
	var best *node
	most := 0.0
	pair := [2]uintptr{near, t.window}
	// If the two can share that place, nothing else has to move.
	for _, at := range targets {
		n = n.split(at, t, false)
		s := n.find(t).up
		for _, stacked := range []bool{at.box.height() > at.box.width(), at.box.height() <= at.box.width()} {
			s.stacked = stacked
			n.place(area, gap)
			if n.fits(area, gap) && s.evenness(area) >= enough && n.beside(pair, gap) {
				return n, true
			}
		}
		n = n.remove(n.find(t))
		n.place(area, gap)
	}
	for _, at := range targets {
		n = n.split(at, t, false)
		if n.turn(area, gap) {
			score := n.balance(area)
			if !n.beside(pair, gap) {
				score -= 0.5
			}
			if score >= enough {
				return n, true
			}
			if best == nil || score > most+0.05 {
				best, most = at, score
			}
		}
		n = n.remove(n.find(t))
	}
	if best == nil {
		n.turn(area, gap)
		return n, false
	}
	n = n.split(best, t, false)
	n.turn(area, gap)
	return n, true
}

// keep makes the shares stay as they are now.
func (n *node) keep(gap int32) {
	for _, s := range n.splits() {
		s.even(gap)
		s.moved = true
	}
}

// copy makes another tree with the same windows.
func (n *node) copy(up *node) *node {
	if n == nil {
		return nil
	}
	c := *n
	c.up = up
	c.a, c.b = n.a.copy(&c), n.b.copy(&c)
	return &c
}

// touched tells whether the user arranged something here.
func (n *node) touched() bool {
	for _, s := range n.splits() {
		if s.chosen {
			return true
		}
	}
	return false
}

// anew arranges windows from nothing, in the best of a few ways. It gives nil
// if they don't all fit. The two in pair should be side by side.
func anew(tiles []*tile, area rect, gap int32, pair [2]uintptr) (best *node, score float64) {
	orders := [][]*tile{tiles}
	for _, size := range []func(p point) int64{
		func(p point) int64 { return int64(p.x) * int64(p.y) },
		func(p point) int64 { return int64(p.x) },
		func(p point) int64 { return int64(p.y)<<16 + int64(p.x) },
	} {
		order := append([]*tile(nil), tiles...)
		sort.SliceStable(order, func(a, b int) bool { return size(order[a].least) > size(order[b].least) })
		orders = append(orders, order)
	}
	// And some more in no special order, always the same ones.
	for i, dice := 0, uint32(1); i < 60 && len(tiles) > 2; i++ {
		order := append([]*tile(nil), tiles...)
		for j := len(order) - 1; j > 0; j-- {
			dice = dice*1664525 + 1013904223
			k := int(dice>>16) % (j + 1)
			order[j], order[k] = order[k], order[j]
		}
		orders = append(orders, order)
	}
	for _, order := range orders {
		if score >= wellBalanced {
			break
		}
		var root *node
		for _, t := range order {
			targets := root.leaves()
			sort.SliceStable(targets, func(a, b int) bool { return targets[a].box.size() > targets[b].box.size() })
			next, done := root.add(t, targets, area, gap, wellBalanced*0.95, 0)
			if root = next; !done {
				root = nil
				break
			}
			root.place(area, gap)
		}
		if root == nil {
			continue
		}
		now := root.balance(area)
		if !root.beside(pair, gap) {
			now -= 0.5
		}
		if best == nil || now > score+0.01 {
			best, score = root, now
		}
	}
	return best, score
}

// beside tells whether two windows have a side in common. It is true as well if
// one of them isn't here.
func (n *node) beside(pair [2]uintptr, gap int32) bool {
	var found []rect
	for _, leaf := range n.leaves() {
		if leaf.tile.window == pair[0] || leaf.tile.window == pair[1] {
			found = append(found, leaf.box)
		}
	}
	if len(found) < 2 {
		return true
	}
	wide, high := apart(found[0], found[1])
	return max(wide, high) <= gap+2 && min(wide, high) < 0
}

// apart gives how far two places are from each other, in both directions. It is
// less than nothing where they overlap.
func apart(a, b rect) (wide, high int32) {
	return max(a.left, b.left) - min(a.right, b.right), max(a.top, b.top) - min(a.bottom, b.bottom)
}

// nearestFirst sorts places by how far they are from one of them, which comes first.
func nearestFirst(from *node, places []*node) {
	x, y := from.box.middle()
	far := func(n *node) int64 {
		if n == from {
			return -1
		}
		wide, high := apart(from.box, n.box)
		a, b := n.box.middle()
		dx, dy := int64(a-x), int64(b-y)
		return int64(max(wide, 0)+max(high, 0))<<32 + dx*dx + dy*dy
	}
	sort.SliceStable(places, func(a, b int) bool { return far(places[a]) < far(places[b]) })
}

func (n *node) turnFreely(box rect, gap int32) {
	if n == nil || n.tile != nil {
		return
	}
	if !n.chosen {
		n.stacked = box.height() > box.width()
	}
	if !n.moved {
		n.share = 0.5 // the parts below aren't known yet
	}
	a, b := box, box
	if n.stacked {
		a.bottom = a.top + int32(float64(box.height()-gap)*n.share)
		b.top = a.bottom + gap
	} else {
		a.right = a.left + int32(float64(box.width()-gap)*n.share)
		b.left = a.right + gap
	}
	n.a.turnFreely(a, gap)
	n.b.turnFreely(b, gap)
}

// edge moves one side of a window, l, r, u or d, by some pixels to the right
// or down. The window on the other side of it gets or gives the room. It
// reports false at the edge of the screen.
func (leaf *node) edge(side string, by, gap int32) bool {
	stacked, second := side == "u" || side == "d", side == "l" || side == "u"
	for at := leaf; at.up != nil; at = at.up {
		s := at.up
		if s.stacked != stacked || (s.b == at) != second {
			continue
		}
		length, now := s.box.width()-gap, s.a.box.width()
		a, b := s.a.smallest(gap), s.b.smallest(gap)
		low, high := a.x, length-b.x
		if stacked {
			length, now = s.box.height()-gap, s.a.box.height()
			low, high = a.y, length-b.y
		}
		if length > 0 {
			to := max(low, min(high, now+by))
			s.share = float64(to) / float64(length)
			s.chosen, s.moved = true, true
			s.a.absorb(stacked, true, to-now, gap)
			s.b.absorb(stacked, false, now-to, gap)
		}
		return true
	}
	return false
}

// absorb is for a part of the tree that gets larger at its end or its start.
// Only the windows there take that, and the others stay as they are.
func (n *node) absorb(stacked, atEnd bool, by, gap int32) {
	if n.tile != nil || by == 0 {
		return
	}
	if n.stacked != stacked {
		n.a.absorb(stacked, atEnd, by, gap)
		n.b.absorb(stacked, atEnd, by, gap)
		return
	}
	length, first := n.box.width()-gap, n.a.box.width()
	if stacked {
		length, first = n.box.height()-gap, n.a.box.height()
	}
	next := n.b
	if !atEnd {
		first, next = first+by, n.a
	}
	if length+by > 0 {
		n.share = min(max(float64(first)/float64(length+by), 0), 1)
		n.chosen, n.moved = true, true
	}
	next.absorb(stacked, atEnd, by, gap)
}

// drop puts a window where the user let go of it: on the middle of another one
// they change places, and nearer to an edge it goes on that side. The place is
// given from -1 to 1, in both directions.
func (n *node) drop(leaf, at *node, x, y float64, gap int32) *node {
	if max(x, -x) < 0.4 && max(y, -y) < 0.4 {
		leaf.tile, at.tile = at.tile, leaf.tile
		return n
	}
	t := leaf.tile
	n = n.remove(leaf)
	stacked, first := false, x < 0
	if max(y, -y) > max(x, -x) {
		stacked, first = true, y < 0
	}
	// Only the place of the other one is divided, and the rest stays as it is.
	n.keep(gap)
	n = n.split(at, t, first)
	at.up.stacked, at.up.chosen = stacked, true
	return n
}

// grow makes a window larger, or smaller, at the side where that is possible.
func (leaf *node) grow(x, y, gap int32) {
	if x != 0 && !leaf.edge("r", x, gap) {
		leaf.edge("l", -x, gap)
	}
	if y != 0 && !leaf.edge("d", y, gap) {
		leaf.edge("u", -y, gap)
	}
}
