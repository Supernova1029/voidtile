package main

import "sort"

// rect is a place on the screen. Right and bottom are just outside of it.
type rect struct{ left, top, right, bottom int32 }

func (r rect) width() int32  { return r.right - r.left }
func (r rect) height() int32 { return r.bottom - r.top }
func (r rect) empty() bool   { return r.width() <= 0 || r.height() <= 0 }
func (r rect) flip() rect    { return rect{r.top, r.left, r.bottom, r.right} }
func (r rect) size() int64   { return int64(r.width()) * int64(r.height()) }
func (r rect) middle() (int32, int32) {
	return (r.left + r.right) / 2, (r.top + r.bottom) / 2
}
func (r rect) has(x, y int32) bool {
	return x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
func (r rect) shrink(by int32) rect {
	return rect{r.left + by, r.top + by, r.right - by, r.bottom - by}
}

// arrange gives each of n windows a place, if they can have any size.
func arrange(area rect, n, focus int, atEnd bool, share float64, gap int32, deep int) []rect {
	list, _ := fit(area, make([]point, n), focus, atEnd, share, gap, deep)
	return list
}

// fit gives each window a place that is not smaller than the least size it
// can have. The one in focus gets a big part of the area, at its start or its
// end. The others go in narrow columns on the other side, at most deep in one
// column if that works. It reports false if there is no room for all.
func fit(area rect, least []point, focus int, atEnd bool, share float64, gap int32, deep int) ([]rect, bool) {
	n := len(least)
	if n == 0 {
		return nil, true
	}
	if area.height() > area.width() {
		// An upright screen: the same, with rows in place of columns.
		turned := make([]point, n)
		for i, p := range least {
			turned[i] = point{p.y, p.x}
		}
		list, ok := fit(area.flip(), turned, focus, atEnd, share, gap, deep)
		for i := range list {
			list[i] = list[i].flip()
		}
		return list, ok
	}
	list := make([]rect, n)
	if n == 1 {
		list[0] = area
		return list, true
	}
	focus = min(max(focus, 0), n-1)
	need := make([]point, n)
	var small []int
	for i, p := range least {
		// More than the whole screen can't be given to anything.
		need[i] = point{min(max(p.x, 1), area.width()), min(max(p.y, 1), area.height())}
		if i != focus {
			small = append(small, i)
		}
	}
	// Wide ones together leave more room, but it changes the order. So that
	// is the second choice.
	wide := append([]int(nil), small...)
	sort.SliceStable(wide, func(a, b int) bool { return need[wide[a]].x > need[wide[b]].x })
	for _, order := range [][]int{small, wide} {
		for rows := max(deep, 1); rows < max(deep, 1)+len(small); rows++ {
			columns, widths := fill(order, need, area.height(), gap, rows)
			side := gap * int32(len(columns)-1)
			for _, width := range widths {
				side += width
			}
			most := area.width() - gap - side
			if most < need[focus].x {
				continue
			}
			big := min(max(int32(float64(area.width()-gap)*share), need[focus].x), most)
			main, rest := area, area
			if atEnd {
				main.left = area.right - big
				rest.right = main.left - gap
			} else {
				main.right = area.left + big
				rest.left = main.right + gap
			}
			list[focus] = main
			x := rest.left
			for c, width := range spread(rest.width(), gap, widths) {
				var heights []int32
				for _, i := range columns[c] {
					heights = append(heights, need[i].y)
				}
				y := rest.top
				for r, height := range spread(rest.height(), gap, heights) {
					list[columns[c][r]] = rect{x, y, x + width, y + height}
					y += height + gap
				}
				x += width + gap
			}
			return list, true
		}
	}
	return nil, false
}

// fill puts windows in columns, and gives the least width of each column.
func fill(order []int, need []point, height, gap int32, rows int) (columns [][]int, widths []int32) {
	used := int32(0)
	for _, i := range order {
		last := len(columns) - 1
		if last < 0 || len(columns[last]) >= rows || used+gap+need[i].y > height {
			columns, widths = append(columns, nil), append(widths, 0)
			last++
			used = -gap
		}
		columns[last] = append(columns[last], i)
		widths[last] = max(widths[last], need[i].x)
		used += gap + need[i].y
	}
	return columns, widths
}

// spread divides a length as equally as the least sizes allow.
func spread(length, gap int32, least []int32) []int32 {
	free, open := length-gap*int32(len(least)-1), int32(len(least))
	list := make([]int32, len(least))
	for again := true; again; {
		again = false
		for i, size := range least {
			if list[i] == 0 && open > 1 && size > free/open {
				list[i] = size
				free -= size
				open--
				again = true
			}
		}
	}
	for i := range list {
		if list[i] == 0 {
			list[i] = free / open
			free -= list[i]
			open--
		}
	}
	return list
}

// split cuts a length into equal parts with gaps between them, and gives the
// start and end of one part.
func split(from, to, gap int32, parts, one int) [2]int32 {
	free := int64(to-from) - int64(gap)*int64(parts-1)
	start := from + int32(free*int64(one)/int64(parts)) + gap*int32(one)
	end := from + int32(free*int64(one+1)/int64(parts)) + gap*int32(one)
	return [2]int32{start, end}
}

// neighbour finds the nearest place in a direction: l, r, u or d. It gives
// -1 if there is none.
func neighbour(list []rect, from int, direction string) int {
	x, y := list[from].middle()
	best, found := int64(0), -1
	for i, r := range list {
		if i == from {
			continue
		}
		a, b := r.middle()
		ahead, aside := int64(a-x), int64(b-y)
		switch direction {
		case "l":
			ahead = -ahead
		case "u":
			ahead, aside = -aside, ahead
		case "d":
			ahead, aside = aside, ahead
		}
		if ahead <= 0 {
			continue
		}
		// The first of two that are about as near wins.
		if far := ahead + 2*max(aside, -aside); found < 0 || far+8 < best {
			best, found = far, i
		}
	}
	return found
}
