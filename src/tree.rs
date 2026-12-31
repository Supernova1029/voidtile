//! The dwindle layout, as in Hyprland: every new window splits the place of
//! another one in two.

use crate::layout::{Point, Rect, Side};

/// A window in the tree, and the smallest size that it can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leaf {
    pub window: usize,
    pub least: Point,
}

/// The number of a node in its tree. It stays the same while the node is there.
pub type Id = usize;

#[derive(Clone, Copy, Debug)]
enum Kind {
    Window(Leaf),
    Split(Id, Id),
}

/// A node is either a window or a split in two parts, a and b.
#[derive(Clone, Copy, Debug)]
pub struct Node {
    up: Option<Id>,
    kind: Kind,
    /// How much of the length a gets, if the user chose that.
    pub share: f64,
    /// The user did.
    pub moved: bool,
    /// a is above b, not beside it.
    pub stacked: bool,
    /// The user decided that, so keep it.
    pub chosen: bool,
    pub area: Rect,
}

#[derive(Clone, Debug, Default)]
pub struct Tree {
    nodes: Vec<Node>,
    free: Vec<Id>,
    root: Option<Id>,
}

/// Good enough not to look for something better.
const WELL_BALANCED: f64 = 0.9;

/// What a new window accepts to be beside the one in use. With less, one of
/// them would be only a strip.
pub const GOOD_ENOUGH: f64 = 0.8;

impl Tree {
    fn new_node(&mut self, up: Option<Id>, kind: Kind, share: f64) -> Id {
        let node = Node { up, kind, share, moved: false, stacked: false, chosen: false, area: Rect::default() };
        if let Some(id) = self.free.pop() {
            self.nodes[id] = node;
            return id;
        }
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    pub fn node(&self, id: Id) -> &Node {
        &self.nodes[id]
    }

    pub fn leaf(&self, id: Id) -> Option<Leaf> {
        match self.nodes[id].kind {
            Kind::Window(leaf) => Some(leaf),
            Kind::Split(..) => None,
        }
    }

    /// Programs tell their least size later than their first place.
    pub fn set_least(&mut self, window: usize, least: Point) {
        if let Some(id) = self.find(window) {
            self.nodes[id].kind = Kind::Window(Leaf { window, least });
        }
    }

    fn walk(&self, at: Option<Id>, windows: bool, list: &mut Vec<Id>) {
        let Some(id) = at else { return };
        match self.nodes[id].kind {
            Kind::Window(_) if windows => list.push(id),
            Kind::Window(_) => {}
            Kind::Split(a, b) => {
                if !windows {
                    list.push(id);
                }
                self.walk(Some(a), windows, list);
                self.walk(Some(b), windows, list);
            }
        }
    }

    pub fn leaves(&self) -> Vec<Id> {
        let mut list = Vec::new();
        self.walk(self.root, true, &mut list);
        list
    }

    /// Puts everything above each other.
    #[cfg(test)]
    pub fn stack_all(&mut self) {
        for id in self.splits() {
            (self.nodes[id].stacked, self.nodes[id].chosen) = (true, true);
        }
    }

    pub fn splits(&self) -> Vec<Id> {
        self.splits_in(self.root)
    }

    fn splits_in(&self, at: Option<Id>) -> Vec<Id> {
        let mut list = Vec::new();
        self.walk(at, false, &mut list);
        list
    }

    pub fn find(&self, window: usize) -> Option<Id> {
        self.leaves().into_iter().find(|&id| self.leaf(id).is_some_and(|leaf| leaf.window == window))
    }

    fn replace(&mut self, up: Option<Id>, old: Id, new: Id) {
        match up {
            None => self.root = Some(new),
            Some(up) => {
                if let Kind::Split(a, b) = &mut self.nodes[up].kind {
                    *(if *a == old { a } else { b }) = new;
                }
            }
        }
        self.nodes[new].up = up;
    }

    /// Puts a window beside another one, and gives its node.
    pub fn split(&mut self, at: Id, leaf: Leaf, first: bool) -> Id {
        let up = self.nodes[at].up;
        let new = self.new_node(None, Kind::Window(leaf), 0.0);
        let s = self.new_node(up, if first { Kind::Split(new, at) } else { Kind::Split(at, new) }, 0.5);
        self.replace(up, at, s);
        self.nodes[at].up = Some(s);
        self.nodes[new].up = Some(s);
        new
    }

    /// Puts the first window into an empty tree.
    pub fn plant(&mut self, leaf: Leaf) -> Id {
        let id = self.new_node(None, Kind::Window(leaf), 0.0);
        self.root = Some(id);
        id
    }

    /// Takes a window out. The one beside it gets the room.
    pub fn remove(&mut self, leaf: Id) {
        self.free.push(leaf);
        let Some(s) = self.nodes[leaf].up else {
            *self = Tree::default();
            return;
        };
        if let Kind::Split(a, b) = self.nodes[s].kind {
            self.replace(self.nodes[s].up, s, if a == leaf { b } else { a });
        }
        self.free.push(s);
    }

    /// The smallest size that a part of the tree can have.
    fn smallest(&self, id: Id, gap: i32) -> Point {
        match self.nodes[id].kind {
            Kind::Window(leaf) => leaf.least,
            Kind::Split(a, b) => {
                let (a, b) = (self.smallest(a, gap), self.smallest(b, gap));
                if self.nodes[id].stacked {
                    Point { x: a.x.max(b.x), y: a.y + gap + b.y }
                } else {
                    Point { x: a.x + gap + b.x, y: a.y.max(b.y) }
                }
            }
        }
    }

    /// Gives every part of the tree its box.
    pub fn place(&mut self, area: Rect, gap: i32) {
        if let Some(root) = self.root {
            self.place_at(root, area, gap);
        }
    }

    fn place_at(&mut self, id: Id, area: Rect, gap: i32) {
        self.nodes[id].area = area;
        let Kind::Split(a, b) = self.nodes[id].kind else { return };
        self.even(id, gap);
        let (least, other) = (self.smallest(a, gap), self.smallest(b, gap));
        let (mut one, mut two) = (area, area);
        if self.nodes[id].stacked {
            one.bottom = area.top + part(area.height() - gap, self.nodes[id].share, least.y, other.y);
            two.top = one.bottom + gap;
        } else {
            one.right = area.left + part(area.width() - gap, self.nodes[id].share, least.x, other.x);
            two.left = one.right + gap;
        }
        self.place_at(a, one, gap);
        self.place_at(b, two, gap);
    }

    /// Counts what is next to each other in one direction, in one row. A part
    /// that is divided the other way counts as one: what happens in there
    /// doesn't change the size of the rest.
    fn row(&self, id: Id, stacked: bool) -> i32 {
        match self.nodes[id].kind {
            Kind::Split(a, b) if self.nodes[id].stacked == stacked => self.row(a, stacked) + self.row(b, stacked),
            _ => 1,
        }
    }

    /// The length of a node in one direction.
    fn length(&self, id: Id, stacked: bool) -> i32 {
        let area = self.nodes[id].area;
        if stacked {
            area.height()
        } else {
            area.width()
        }
    }

    /// Divides the room of a split fairly: with three windows above each other,
    /// each gets a third, and not one a half and the others a quarter.
    fn even(&mut self, id: Id, gap: i32) {
        let (node, Kind::Split(a, b)) = (self.nodes[id], self.nodes[id].kind) else { return };
        if node.moved {
            return;
        }
        let (a, b, length) = (self.row(a, node.stacked), self.row(b, node.stacked), self.length(id, node.stacked));
        let mut share = a as f64 / (a + b) as f64;
        if length > gap {
            // the gaps count too
            share = (share * (length + gap) as f64 - gap as f64) / (length - gap) as f64;
        }
        self.nodes[id].share = share;
    }

    pub fn fits(&self, area: Rect, gap: i32) -> bool {
        match self.root {
            Some(root) if self.leaf(root).is_none() => {
                let need = self.smallest(root, gap);
                need.x <= area.width() && need.y <= area.height()
            }
            _ => true, // a single window can't do better than the whole screen
        }
    }

    /// Decides for each split whether the two go beside or above each other:
    /// along the longer side, unless that leaves too little room for a program.
    /// It reports false if there is no way to fit them all.
    pub fn turn(&mut self, area: Rect, gap: i32) -> bool {
        self.turn_freely(self.root, area, gap);
        self.place(area, gap);
        if self.fits(area, gap) && self.balance(area) >= WELL_BALANCED {
            return true;
        }
        let mut splits = self.splits();
        if splits.len() > 8 {
            splits.drain(..splits.len() - 8);
        }
        let before: Vec<bool> = splits.iter().map(|&s| self.nodes[s].stacked).collect();
        let (mut best, mut chosen) = (None, 0u32);
        for way in 0..1u32 << splits.len() {
            self.use_way(&splits, &before, way);
            if !self.fits(area, gap) {
                continue;
            }
            self.place(area, gap);
            // As few changes as possible, and rather not what the user chose.
            let mut score = self.balance(area) - 0.03 * way.count_ones() as f64;
            if splits.iter().enumerate().any(|(i, &s)| way >> i & 1 == 1 && self.nodes[s].chosen) {
                score -= 1.0;
            }
            if best.is_none_or(|best| score > best) {
                (best, chosen) = (Some(score), way);
            }
        }
        self.use_way(&splits, &before, chosen);
        self.place(area, gap);
        best.is_some()
    }

    fn use_way(&mut self, splits: &[Id], before: &[bool], way: u32) {
        for (i, (&s, &was)) in splits.iter().zip(before).enumerate() {
            self.nodes[s].stacked = was != (way >> i & 1 == 1);
        }
    }

    /// Tells how evenly the room is divided, up to 1. It is low if a program
    /// that needs much leaves only a strip for the one beside it.
    pub fn balance(&self, all: Rect) -> f64 {
        self.root.map_or(1.0, |root| self.evenness(root, all))
    }

    /// The balance of only this part of the screen.
    fn evenness(&self, id: Id, all: Rect) -> f64 {
        let mut worst = 1.0f64;
        for s in self.splits_in(Some(id)) {
            let node = &self.nodes[s];
            let Kind::Split(a, b) = node.kind else { continue };
            if node.moved {
                continue; // the user wanted it like that
            }
            let each = self.length(a, node.stacked) as f64 / self.row(a, node.stacked) as f64;
            let other = self.length(b, node.stacked) as f64 / self.row(b, node.stacked) as f64;
            worst = worst.min(2.0 * each.min(other) / (each + other).max(1.0));
        }
        let mut leaves = Vec::new();
        self.walk(Some(id), true, &mut leaves);
        for leaf in leaves {
            // Lower than a third of the screen or narrower than a fifth is little.
            let area = self.nodes[leaf].area;
            worst = worst.min(area.height() as f64 / all.height() as f64 * 3.0).min(area.width() as f64 / all.width() as f64 * 5.0);
        }
        worst
    }

    /// Gives a new window a place, by splitting one of the others. The first one
    /// where that works out well enough is taken, or else the one that works out
    /// best. It should end up beside the window that `near` names, if any. It
    /// reports false if there is no room.
    pub fn add(&mut self, leaf: Leaf, targets: &[Id], area: Rect, gap: i32, enough: f64, near: usize) -> bool {
        if self.root.is_none() {
            self.plant(leaf);
            self.place(area, gap);
            return true;
        }
        let pair = (near, leaf.window);
        // If the two can share that place, nothing else has to move.
        for &at in targets {
            let new = self.split(at, leaf, false);
            let s = self.nodes[new].up.expect("it was just split");
            let high = self.nodes[at].area.height() > self.nodes[at].area.width();
            for stacked in [high, !high] {
                self.nodes[s].stacked = stacked;
                self.place(area, gap);
                if self.fits(area, gap) && self.evenness(s, area) >= enough && self.beside(pair, gap) {
                    return true;
                }
            }
            self.remove(new);
            self.place(area, gap);
        }
        let mut best: Option<(Id, f64)> = None;
        for &at in targets {
            let new = self.split(at, leaf, false);
            if self.turn(area, gap) {
                let mut score = self.balance(area);
                if !self.beside(pair, gap) {
                    score -= 0.5;
                }
                if score >= enough {
                    return true;
                }
                if best.is_none_or(|(_, most)| score > most + 0.05) {
                    best = Some((at, score));
                }
            }
            self.remove(new);
        }
        if let Some((at, _)) = best {
            self.split(at, leaf, false);
        }
        self.turn(area, gap);
        best.is_some()
    }

    /// Makes the shares stay as they are now.
    pub fn keep(&mut self, gap: i32) {
        for s in self.splits() {
            self.even(s, gap);
            self.nodes[s].moved = true;
        }
    }

    /// The place of the whole tree.
    pub fn area(&self) -> Rect {
        self.root.map_or(Rect::default(), |root| self.nodes[root].area)
    }

    /// Lets two windows change places.
    pub fn swap(&mut self, a: Id, b: Id) {
        let kind = self.nodes[a].kind;
        self.nodes[a].kind = self.nodes[b].kind;
        self.nodes[b].kind = kind;
    }

    /// Turns the split that a window is in, if there is one.
    pub fn toggle(&mut self, leaf: Id) -> bool {
        let Some(s) = self.nodes[leaf].up else { return false };
        self.nodes[s].stacked = !self.nodes[s].stacked;
        self.nodes[s].chosen = true;
        true
    }

    /// Tells whether the user arranged something here.
    pub fn touched(&self) -> bool {
        self.splits().iter().any(|&s| self.nodes[s].chosen)
    }

    /// Tells whether two windows have a side in common. It is true as well if
    /// one of them isn't here.
    pub fn beside(&self, pair: (usize, usize), gap: i32) -> bool {
        let mut found = self.leaves().into_iter().filter(|&id| self.leaf(id).is_some_and(|leaf| leaf.window == pair.0 || leaf.window == pair.1));
        let (Some(a), Some(b)) = (found.next(), found.next()) else { return true };
        let (wide, high) = apart(self.nodes[a].area, self.nodes[b].area);
        wide.max(high) <= gap + 2 && wide.min(high) < 0
    }

    /// Sorts places by how far they are from one of them, which comes first.
    pub fn nearest_first(&self, from: Id, places: &mut [Id]) {
        let start = self.nodes[from].area;
        let (x, y) = start.middle();
        places.sort_by_key(|&id| {
            if id == from {
                return -1;
            }
            let area = self.nodes[id].area;
            let (wide, high) = apart(start, area);
            let (a, b) = area.middle();
            let (dx, dy) = ((a - x) as i64, (b - y) as i64);
            (((wide.max(0) + high.max(0)) as i64) << 32) + dx * dx + dy * dy
        });
    }

    fn turn_freely(&mut self, at: Option<Id>, area: Rect, gap: i32) {
        let Some(id) = at else { return };
        let node = &mut self.nodes[id];
        let Kind::Split(a, b) = node.kind else { return };
        if !node.chosen {
            node.stacked = area.height() > area.width();
        }
        if !node.moved {
            node.share = 0.5; // the parts below aren't known yet
        }
        let (mut one, mut two) = (area, area);
        if node.stacked {
            one.bottom = one.top + ((area.height() - gap) as f64 * node.share) as i32;
            two.top = one.bottom + gap;
        } else {
            one.right = one.left + ((area.width() - gap) as f64 * node.share) as i32;
            two.left = one.right + gap;
        }
        self.turn_freely(Some(a), one, gap);
        self.turn_freely(Some(b), two, gap);
    }

    /// Moves one side of a window by some pixels to the right or down. The
    /// window on the other side of it gets or gives the room. It reports false at
    /// the edge of the screen.
    pub fn edge(&mut self, leaf: Id, side: Side, by: i32, gap: i32) -> bool {
        let stacked = matches!(side, Side::Up | Side::Down);
        let second = matches!(side, Side::Left | Side::Up);
        let mut at = leaf;
        while let Some(s) = self.nodes[at].up {
            let Kind::Split(a, b) = self.nodes[s].kind else { return false };
            if self.nodes[s].stacked != stacked || (b == at) != second {
                at = s;
                continue;
            }
            let (length, now) = (self.length(s, stacked) - gap, self.length(a, stacked));
            let (one, two) = (self.smallest(a, gap), self.smallest(b, gap));
            let (low, high) = if stacked { (one.y, length - two.y) } else { (one.x, length - two.x) };
            if length > 0 {
                let to = low.max(high.min(now + by));
                let node = &mut self.nodes[s];
                node.share = to as f64 / length as f64;
                (node.chosen, node.moved) = (true, true);
                self.absorb(a, stacked, true, to - now, gap);
                self.absorb(b, stacked, false, now - to, gap);
            }
            return true;
        }
        false
    }

    /// Is for a part of the tree that gets larger at its end or its start. Only
    /// the windows there take that, and the others stay as they are.
    fn absorb(&mut self, id: Id, stacked: bool, at_end: bool, by: i32, gap: i32) {
        let Kind::Split(a, b) = self.nodes[id].kind else { return };
        if by == 0 {
            return;
        }
        if self.nodes[id].stacked != stacked {
            self.absorb(a, stacked, at_end, by, gap);
            self.absorb(b, stacked, at_end, by, gap);
            return;
        }
        let (length, mut first) = (self.length(id, stacked) - gap, self.length(a, stacked));
        let mut next = b;
        if !at_end {
            (first, next) = (first + by, a);
        }
        if length + by > 0 {
            let node = &mut self.nodes[id];
            node.share = (first as f64 / (length + by) as f64).clamp(0.0, 1.0);
            (node.chosen, node.moved) = (true, true);
        }
        self.absorb(next, stacked, at_end, by, gap);
    }

    /// Puts a window where the user let go of it: on the middle of another one
    /// they change places, and nearer to an edge it goes on that side. The place
    /// is given from -1 to 1, in both directions.
    pub fn drop(&mut self, leaf: Id, at: Id, x: f64, y: f64, gap: i32) {
        if x.abs() < 0.4 && y.abs() < 0.4 {
            self.swap(leaf, at);
            return;
        }
        let Some(window) = self.leaf(leaf) else { return };
        self.remove(leaf);
        let (stacked, first) = if y.abs() > x.abs() { (true, y < 0.0) } else { (false, x < 0.0) };
        // Only the place of the other one is divided, and the rest stays as it is.
        self.keep(gap);
        self.split(at, window, first);
        if let Some(s) = self.nodes[at].up {
            (self.nodes[s].stacked, self.nodes[s].chosen) = (stacked, true);
        }
    }

    /// Makes a window larger, or smaller, at the side where that is possible.
    pub fn grow(&mut self, leaf: Id, x: i32, y: i32, gap: i32) {
        if x != 0 && !self.edge(leaf, Side::Right, x, gap) {
            self.edge(leaf, Side::Left, -x, gap);
        }
        if y != 0 && !self.edge(leaf, Side::Down, y, gap) {
            self.edge(leaf, Side::Up, -y, gap);
        }
    }
}

fn part(length: i32, share: f64, least: i32, other: i32) -> i32 {
    ((length as f64 * share + 0.5) as i32).min(length - other).max(least)
}

/// How far two places are from each other, in both directions. It is less than
/// nothing where they overlap.
pub fn apart(a: Rect, b: Rect) -> (i32, i32) {
    (a.left.max(b.left) - a.right.min(b.right), a.top.max(b.top) - a.bottom.min(b.bottom))
}

/// Arranges windows from nothing, in the best of a few ways. It gives nothing if
/// they don't all fit. The two in `pair` should be side by side.
pub fn anew(tiles: &[Leaf], area: Rect, gap: i32, pair: (usize, usize)) -> Option<(Tree, f64)> {
    let mut orders = vec![tiles.to_vec()];
    let sizes: [fn(Point) -> i64; 3] = [|p| p.x as i64 * p.y as i64, |p| p.x as i64, |p| ((p.y as i64) << 16) + p.x as i64];
    for size in sizes {
        let mut order = tiles.to_vec();
        order.sort_by_key(|t| std::cmp::Reverse(size(t.least)));
        orders.push(order);
    }
    // And some more in no special order, always the same ones.
    let mut dice = 1u32;
    for _ in 0..if tiles.len() > 2 { 60 } else { 0 } {
        let mut order = tiles.to_vec();
        for j in (1..order.len()).rev() {
            dice = dice.wrapping_mul(1664525).wrapping_add(1013904223);
            order.swap(j, (dice >> 16) as usize % (j + 1));
        }
        orders.push(order);
    }
    let mut best: Option<(Tree, f64)> = None;
    for order in orders {
        if best.as_ref().is_some_and(|(_, score)| *score >= WELL_BALANCED) {
            break;
        }
        let mut tree = Tree::default();
        let fits = order.iter().all(|&t| {
            let mut targets = tree.leaves();
            targets.sort_by_key(|&id| std::cmp::Reverse(tree.nodes[id].area.size()));
            let done = tree.add(t, &targets, area, gap, WELL_BALANCED * 0.95, 0);
            tree.place(area, gap);
            done
        });
        if !fits || tree.is_empty() {
            continue;
        }
        let mut now = tree.balance(area);
        if !tree.beside(pair, gap) {
            now -= 0.5;
        }
        if best.as_ref().is_none_or(|(_, score)| now > score + 0.01) {
            best = Some((tree, now));
        }
    }
    best
}
