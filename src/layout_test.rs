//! What has to be true of the layouts, whatever windows there are.

use crate::layout::*;
use crate::motion::between;
use crate::tree::*;

/// Numbers that look random, and are the same every time.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: i32) -> i32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % n as u64) as i32
    }

    fn part(&mut self) -> f64 {
        self.below(1 << 20) as f64 / (1 << 20) as f64
    }
}

fn too_close(a: Rect, b: Rect, gap: i32) -> bool {
    a.left < b.right + gap && b.left < a.right + gap && a.top < b.bottom + gap && b.top < a.bottom + gap
}

fn leaf(window: usize, x: i32, y: i32) -> Leaf {
    Leaf { window, least: Point { x, y } }
}

/// Splits as if every window was opened from the last one.
fn row(count: usize, least: Point) -> Tree {
    let mut tree = Tree::default();
    let mut at = tree.plant(leaf(1, least.x, least.y));
    for window in 2..=count {
        at = tree.split(at, leaf(window, least.x, least.y), false);
    }
    tree
}

fn area_of(tree: &Tree, window: usize) -> Rect {
    tree.node(tree.find(window).unwrap()).area
}

const SMALL: Point = Point { x: 100, y: 60 };

#[test]
fn the_one_in_use_grows() {
    let area = Rect::new(0, 0, 1000, 600);
    let list = arrange(area, 3, Follow { focus: 0, at_end: false, share: 0.7, gap: 10, deep: 4 });
    assert_eq!(list, [Rect::new(0, 0, 693, 600), Rect::new(703, 0, 1000, 295), Rect::new(703, 305, 1000, 600)]);
    for (from, to, want) in [(0, "r", Some(1)), (0, "l", None), (1, "l", Some(0)), (1, "d", Some(2)), (2, "u", Some(1)), (2, "d", None)] {
        assert_eq!(neighbour(&list, from, Side::named(to).unwrap()), want, "from {from} {to}");
    }
    // The last one grows where it is: on the right.
    let list = arrange(area, 3, Follow { focus: 2, at_end: true, share: 0.7, gap: 10, deep: 4 });
    assert_eq!((list[2], list[0].right, list[0].bottom), (Rect::new(307, 0, 1000, 600), 297, 295));
}

/// Windows stay inside the area, never overlap, and are never smaller than they
/// can be.
#[test]
fn growing_always_fits() {
    let (mut dice, mut fits) = (Dice(5), 0);
    for _ in 0..20000 {
        let (x, y) = (dice.below(500) - 250, dice.below(500) - 250);
        let area = Rect::new(x, y, x + 800 + dice.below(3000), y + 800 + dice.below(3000));
        let n = 1 + dice.below(12);
        let least: Vec<Point> = (0..n).map(|_| Point { x: 100 + dice.below(700), y: 60 + dice.below(500) }).collect();
        let gap = dice.below(20);
        let how = Follow { focus: dice.below(n) as usize, at_end: dice.below(2) == 0, share: 0.4 + dice.part() * 0.45, gap, deep: 1 + dice.below(6) as usize };
        let Some(list) = fit(area, &least, how) else { continue };
        fits += 1;
        for (a, one) in list.iter().enumerate() {
            assert!(one.width() >= least[a].x && one.height() >= least[a].y, "{one:?} is smaller than {:?}", least[a]);
            assert!(one.left >= area.left && one.top >= area.top && one.right <= area.right && one.bottom <= area.bottom, "{one:?} is outside of {area:?}");
            assert!(list.iter().enumerate().all(|(b, two)| a == b || !too_close(*one, *two, gap)), "{list:?} with gap {gap}");
        }
    }
    assert!(fits > 5000, "only {fits} had room");
}

/// Discord can't be narrower than 816, and still has to go beside a terminal.
#[test]
fn a_wide_one_fits() {
    let (area, wide) = (Rect::new(10, 10, 1590, 852), Point { x: 816, y: 508 });
    let how = || Follow { focus: 0, at_end: false, share: 0.68, gap: 8, deep: 4 };
    let list = fit(area, &[Point { x: 480, y: 103 }, wide, Point { x: 161, y: 243 }], how()).unwrap();
    assert_eq!((list[1].width(), list[0].width()), (816, 1580 - 8 - 816));
    assert!(fit(area, &[wide, wide], how()).is_none());
}

#[test]
fn places_come_back_inside() {
    let area = Rect::new(0, 0, 1600, 852);
    for (from, to) in [
        (Rect::new(100, 100, 500, 400), Rect::new(100, 100, 500, 400)),
        (Rect::new(792, 462, 1691, 988), Rect::new(701, 326, 1600, 852)),
        (Rect::new(-50, -20, 350, 280), Rect::new(0, 0, 400, 300)),
        (Rect::new(-100, 50, 1900, 950), Rect::new(0, 0, 1600, 852)),
    ] {
        assert_eq!(from.within(area), to);
    }
    assert_eq!((between(area, Rect::default(), 0.0), between(area, Rect::default(), 1.0)), (area, Rect::default()));
}

/// Every new window splits the last one, first beside and then below.
#[test]
fn windows_split() {
    let area = Rect::new(0, 0, 1010, 610);
    let mut tree = Tree::default();
    let mut at = tree.plant(leaf(1, 100, 60));
    tree.place(area, 10);
    for window in 2..=3 {
        at = tree.split(at, leaf(window, 100, 60), false);
        tree.turn(area, 10);
        tree.place(area, 10);
    }
    let all = |tree: &Tree| [1, 2, 3].map(|window| area_of(tree, window));
    assert_eq!(all(&tree), [Rect::new(0, 0, 500, 610), Rect::new(510, 0, 1010, 300), Rect::new(510, 310, 1010, 610)]);
    // Only the edge that is moved moves.
    let second = tree.find(2).unwrap();
    tree.edge(second, Side::named("d").unwrap(), 100, 10);
    tree.place(area, 10);
    assert_eq!(all(&tree), [Rect::new(0, 0, 500, 610), Rect::new(510, 0, 1010, 400), Rect::new(510, 410, 1010, 610)]);
    assert!(!tree.edge(second, Side::named("r").unwrap(), 50, 10), "the edge of the screen can't move");
    tree.remove(second);
    tree.place(area, 10);
    assert_eq!(area_of(&tree, 3), Rect::new(510, 0, 1010, 610), "the one beside it gets the room");
}

#[test]
fn windows_can_be_dropped() {
    let area = Rect::new(0, 0, 1010, 610);
    for (x, y, want) in [
        (0.0, 0.0, Rect::new(510, 310, 1010, 610)),
        (-0.9, 0.0, Rect::new(510, 0, 755, 610)),
        (0.9, 0.1, Rect::new(765, 0, 1010, 610)),
        (0.0, -0.9, Rect::new(510, 0, 1010, 300)),
        (0.2, 0.9, Rect::new(510, 310, 1010, 610)),
    ] {
        let mut tree = row(3, SMALL);
        tree.turn(area, 10);
        tree.drop(tree.find(1).unwrap(), tree.find(3).unwrap(), x, y, 10);
        tree.turn(area, 10);
        tree.place(area, 10);
        assert_eq!(area_of(&tree, 1), want, "dropped at {x} {y}");
    }
}

/// Whatever happens, nothing overlaps, no room is lost, and no window gets smaller
/// than it can be.
#[test]
fn splitting_always_fits() {
    let (mut dice, mut fits) = (Dice(9), 0);
    for _ in 0..3000 {
        let area = Rect::new(0, 0, 900 + dice.below(2500), 700 + dice.below(1500));
        let gap = dice.below(20);
        let mut tree = Tree::default();
        for window in 1..=1 + dice.below(8) as usize {
            let one = leaf(window, 100 + dice.below(500), 60 + dice.below(300));
            let leaves = tree.leaves();
            if leaves.is_empty() {
                tree.plant(one);
            } else {
                tree.split(leaves[dice.below(leaves.len() as i32) as usize], one, dice.below(2) == 0);
            }
        }
        for step in 0..6 {
            let leaves = tree.leaves();
            if leaves.is_empty() {
                break;
            }
            let one = leaves[dice.below(leaves.len() as i32) as usize];
            if step == 0 || dice.below(3) == 0 {
                if step > 0 {
                    tree.remove(one);
                }
                if tree.is_empty() || !tree.turn(area, gap) {
                    break;
                }
            } else {
                let side = Side::named(["l", "r", "u", "d"][dice.below(4) as usize]).unwrap();
                tree.edge(one, side, dice.below(800) - 400, gap);
            }
            tree.place(area, gap);
            fits += 1;
            let all: Vec<(Rect, Point)> = tree.leaves().into_iter().map(|id| (tree.node(id).area, tree.leaf(id).unwrap().least)).collect();
            for (i, (r, least)) in all.iter().enumerate() {
                assert!(all.len() == 1 || r.width() >= least.x && r.height() >= least.y, "{r:?} is smaller than {least:?}");
                assert!(all.iter().enumerate().all(|(j, (o, _))| i == j || !too_close(*r, *o, gap)), "{all:?} with gap {gap}");
            }
            let with_gap = |r: Rect| (r.width() + gap) as i64 * (r.height() + gap) as i64;
            assert_eq!(all.iter().map(|(r, _)| with_gap(*r)).sum::<i64>(), with_gap(area), "some of the screen isn't used");
        }
    }
    assert!(fits > 3000, "only {fits} had room");
}

/// Discord needs much room. In whatever order these are opened, nothing may end up
/// as a thin strip.
#[test]
fn no_strips() {
    const NEEDS: [(i32, i32); 5] = [(802, 501), (480, 200), (300, 236), (480, 200), (450, 200)];
    let area = Rect::new(10, 10, 1590, 852);
    let (mut orders, mut waiting) = (0, vec![Vec::new()]);
    while let Some(open) = waiting.pop() {
        waiting.extend((0..5).filter(|i| !open.contains(i)).map(|i| [&open[..], &[i]].concat()));
        if open.is_empty() {
            continue;
        }
        orders += 1;
        let (mut tree, mut room) = (Tree::default(), true);
        for (window, &which) in (1..).zip(&open) {
            let mut targets = tree.leaves();
            if window > 1 {
                tree.nearest_first(tree.find(window - 1).unwrap(), &mut targets);
            }
            room = tree.add(leaf(window, NEEDS[which].0, NEEDS[which].1), &targets, area, 8, GOOD_ENOUGH, 0);
            if !room {
                assert_eq!(open.len(), 5, "no room for {open:?}");
                break; // one of them has to wait
            }
        }
        let low = if open.len() == 5 { 200 } else { 270 }; // about a third
        for r in tree.leaves().into_iter().map(|id| tree.node(id).area).filter(|_| room) {
            assert!(r.height() >= low && r.width() >= 300, "opened as {open:?}, one is only {r:?}");
        }
    }
    assert_eq!(orders, 325);
}

/// Dragging an edge moves only that edge, also with more windows in a row.
#[test]
fn an_edge_moves_alone() {
    let (area, least) = (Rect::new(0, 0, 600, 1220), Point { x: 100, y: 200 });
    for way in 0..2 {
        // (1 2) 3 and 1 (2 3)
        let one = |window| leaf(window, least.x, least.y);
        let mut tree = Tree::default();
        let first = tree.plant(one(1));
        if way == 0 {
            tree.split(first, one(3), false);
            tree.split(first, one(2), false);
        } else {
            let second = tree.split(first, one(2), false);
            tree.split(second, one(3), false);
        }
        tree.stack_all();
        tree.place(area, 10);
        let ends = |tree: &Tree| [1, 2, 3].map(|window| (area_of(tree, window).top, area_of(tree, window).bottom));
        assert_eq!(ends(&tree), [(0, 400), (410, 810), (820, 1220)], "way {way}");
        let mut pull = |window: usize, side: &str, by: i32| {
            tree.edge(tree.find(window).unwrap(), Side::named(side).unwrap(), by, 10);
            tree.place(area, 10);
            ends(&tree)
        };
        assert_eq!(pull(2, "d", 60), [(0, 400), (410, 870), (880, 1220)], "the end, way {way}");
        assert_eq!(pull(2, "u", -50), [(0, 350), (360, 870), (880, 1220)], "the start, way {way}");
        // Further than the neighbour can: then the next one has to give room too.
        let [first, second, third] = pull(1, "d", 900);
        assert!(first.1 <= 800 && second.1 - second.0 >= 200 && third.1 - third.0 >= 200, "too far, way {way}");
    }
}
