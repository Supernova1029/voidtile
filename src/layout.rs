//! Places on the screen, and the layout where the window in use grows.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// A place on the screen. Right and bottom are just outside of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
    pub fn is_empty(&self) -> bool {
        self.width() <= 0 || self.height() <= 0
    }
    pub fn flip(&self) -> Rect {
        Rect::new(self.top, self.left, self.bottom, self.right)
    }
    pub fn size(&self) -> i64 {
        self.width() as i64 * self.height() as i64
    }
    pub fn middle(&self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }
    pub fn has(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
    pub fn shrink(&self, by: i32) -> Rect {
        Rect::new(self.left + by, self.top + by, self.right - by, self.bottom - by)
    }
    /// Moves it into an area, and makes it smaller only if it has to.
    pub fn within(&self, area: Rect) -> Rect {
        let (wide, high) = (self.width().min(area.width()), self.height().min(area.height()));
        let x = area.left.max(self.left.min(area.right - wide));
        let y = area.top.max(self.top.min(area.bottom - high));
        Rect::new(x, y, x + wide, y + high)
    }
}

/// How the layout that grows divides the screen.
#[derive(Clone, Copy, Debug)]
pub struct Follow {
    pub focus: usize,
    pub at_end: bool,
    pub share: f64,
    pub gap: i32,
    pub deep: usize,
}

/// Gives each of n windows a place, if they can have any size.
pub fn arrange(area: Rect, n: usize, how: Follow) -> Vec<Rect> {
    fit(area, &vec![Point::default(); n], how).unwrap_or_default()
}

/// Gives each window a place that is not smaller than the least size it can
/// have. The one in focus gets a big part of the area, at its start or its end.
/// The others go in narrow columns on the other side, at most `deep` in one
/// column if that works. It gives nothing if there is no room for all.
pub fn fit(area: Rect, least: &[Point], how: Follow) -> Option<Vec<Rect>> {
    let n = least.len();
    if n == 0 {
        return Some(Vec::new());
    }
    if area.height() > area.width() {
        // An upright screen: the same, with rows in place of columns.
        let turned: Vec<Point> = least.iter().map(|p| Point { x: p.y, y: p.x }).collect();
        return fit(area.flip(), &turned, how).map(|list| list.iter().map(Rect::flip).collect());
    }
    if n == 1 {
        return Some(vec![area]);
    }
    let mut list = vec![Rect::default(); n];
    let focus = how.focus.min(n - 1);
    let gap = how.gap;
    // More than the whole screen can't be given to anything.
    let need: Vec<Point> = least.iter().map(|p| Point { x: p.x.max(1).min(area.width()), y: p.y.max(1).min(area.height()) }).collect();
    let small: Vec<usize> = (0..n).filter(|&i| i != focus).collect();
    // Wide ones together leave more room, but it changes the order. So that is
    // the second choice.
    let mut wide = small.clone();
    wide.sort_by(|&a, &b| need[b].x.cmp(&need[a].x));
    let deep = how.deep.max(1);
    for order in [&small, &wide] {
        for rows in deep..deep + small.len() {
            let (columns, widths) = fill(order, &need, area.height(), gap, rows);
            let side = gap * (columns.len() as i32 - 1) + widths.iter().sum::<i32>();
            let most = area.width() - gap - side;
            if most < need[focus].x {
                continue;
            }
            let big = (((area.width() - gap) as f64 * how.share) as i32).max(need[focus].x).min(most);
            let (mut main, mut rest) = (area, area);
            if how.at_end {
                main.left = area.right - big;
                rest.right = main.left - gap;
            } else {
                main.right = area.left + big;
                rest.left = main.right + gap;
            }
            list[focus] = main;
            let mut x = rest.left;
            for (column, width) in columns.iter().zip(spread(rest.width(), gap, &widths)) {
                let heights: Vec<i32> = column.iter().map(|&i| need[i].y).collect();
                let mut y = rest.top;
                for (&i, height) in column.iter().zip(spread(rest.height(), gap, &heights)) {
                    list[i] = Rect::new(x, y, x + width, y + height);
                    y += height + gap;
                }
                x += width + gap;
            }
            return Some(list);
        }
    }
    None
}

/// Puts windows in columns, and gives the least width of each column.
fn fill(order: &[usize], need: &[Point], height: i32, gap: i32, rows: usize) -> (Vec<Vec<usize>>, Vec<i32>) {
    let (mut columns, mut widths, mut used) = (Vec::<Vec<usize>>::new(), Vec::<i32>::new(), 0);
    for &i in order {
        if columns.last().is_none_or(|last| last.len() >= rows) || used + gap + need[i].y > height {
            columns.push(Vec::new());
            widths.push(0);
            used = -gap;
        }
        let last = columns.len() - 1;
        columns[last].push(i);
        widths[last] = widths[last].max(need[i].x);
        used += gap + need[i].y;
    }
    (columns, widths)
}

/// Divides a length as equally as the least sizes allow.
pub fn spread(length: i32, gap: i32, least: &[i32]) -> Vec<i32> {
    let (mut free, mut open) = (length - gap * (least.len() as i32 - 1), least.len() as i32);
    let mut list = vec![0; least.len()];
    let mut again = true;
    while again {
        again = false;
        for (one, &size) in list.iter_mut().zip(least) {
            if *one == 0 && open > 1 && size > free / open {
                *one = size;
                free -= size;
                open -= 1;
                again = true;
            }
        }
    }
    for one in list.iter_mut().filter(|one| **one == 0) {
        *one = free / open;
        free -= *one;
        open -= 1;
    }
    list
}

/// Cuts a length into equal parts with gaps between them, and gives the start
/// and end of one part.
pub fn split(from: i32, to: i32, gap: i32, parts: i32, one: i32) -> (i32, i32) {
    let free = (to - from) as i64 - gap as i64 * (parts - 1) as i64;
    let start = from + (free * one as i64 / parts as i64) as i32 + gap * one;
    let end = from + (free * (one + 1) as i64 / parts as i64) as i32 + gap * one;
    (start, end)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

impl Side {
    pub fn named(name: &str) -> Option<Side> {
        Some(match name {
            "l" => Side::Left,
            "r" => Side::Right,
            "u" => Side::Up,
            "d" => Side::Down,
            _ => return None,
        })
    }
}

/// Finds the nearest place in a direction.
pub fn neighbour(list: &[Rect], from: usize, direction: Side) -> Option<usize> {
    let (x, y) = list[from].middle();
    let mut best: Option<(i64, usize)> = None;
    for (i, r) in list.iter().enumerate().filter(|(i, _)| *i != from) {
        let (a, b) = r.middle();
        let (right, down) = ((a - x) as i64, (b - y) as i64);
        let (ahead, aside) = match direction {
            Side::Right => (right, down),
            Side::Left => (-right, down),
            Side::Up => (-down, right),
            Side::Down => (down, right),
        };
        if ahead <= 0 {
            continue;
        }
        // The first of two that are about as near wins.
        let far = ahead + 2 * aside.abs();
        if best.is_none_or(|(least, _)| far + 8 < least) {
            best = Some((far, i));
        }
    }
    best.map(|(_, i)| i)
}
