//! How the panes of a tab share its area.
use egui::{Pos2, Rect, pos2};

pub const DIVIDER: f32 = 4.0;

/// Named like Guake: `Vertical` has a vertical divider, with panes side by side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Vertical,
    Horizontal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug)]
enum Node {
    Pane(u64),
    Split { dir: Dir, ratio: f32, children: Box<[Node; 2]> },
}

#[derive(Debug)]
pub struct Layout {
    root: Node,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Divider {
    /// Which child to take at each split to reach the one this divides.
    path: Vec<usize>,
    pub dir: Dir,
    pub rect: Rect,
    area: Rect,
}

impl Divider {
    /// The ratio that puts the divider's middle at `pos`.
    pub fn ratio_at(&self, pos: Pos2) -> f32 {
        let (at, start, size) = match self.dir {
            Dir::Vertical => (pos.x, self.area.left(), self.area.width()),
            Dir::Horizontal => (pos.y, self.area.top(), self.area.height()),
        };
        (at - DIVIDER / 2.0 - start) / (size - DIVIDER)
    }
}

/// Splits `area` into the first child, the divider and the second child.
fn cut(area: Rect, dir: Dir, ratio: f32) -> [Rect; 3] {
    let Rect { min, max } = area;
    match dir {
        Dir::Vertical => {
            let x = min.x + ((area.width() - DIVIDER) * ratio).round();
            [
                Rect { min, max: pos2(x, max.y) },
                Rect { min: pos2(x, min.y), max: pos2(x + DIVIDER, max.y) },
                Rect { min: pos2(x + DIVIDER, min.y), max },
            ]
        }
        Dir::Horizontal => {
            let y = min.y + ((area.height() - DIVIDER) * ratio).round();
            [
                Rect { min, max: pos2(max.x, y) },
                Rect { min: pos2(min.x, y), max: pos2(max.x, y + DIVIDER) },
                Rect { min: pos2(min.x, y + DIVIDER), max },
            ]
        }
    }
}

impl Node {
    fn find(&mut self, pane: u64) -> Option<&mut Node> {
        match self {
            Node::Pane(id) if *id == pane => Some(self),
            Node::Pane(_) => None,
            Node::Split { children, .. } => children.iter_mut().find_map(|c| c.find(pane)),
        }
    }

    fn first(&self) -> u64 {
        match self {
            Node::Pane(id) => *id,
            Node::Split { children, .. } => children[0].first(),
        }
    }

    /// Replaces the split holding `pane` with its other child, and returns a pane from there.
    fn close(&mut self, pane: u64) -> Option<u64> {
        let Node::Split { children, .. } = self else { return None };
        match children.iter().position(|c| matches!(c, Node::Pane(id) if *id == pane)) {
            Some(i) => {
                *self = std::mem::replace(&mut children[1 - i], Node::Pane(pane));
                Some(self.first())
            }
            None => children.iter_mut().find_map(|c| c.close(pane)),
        }
    }

    fn walk(
        &self,
        area: Rect,
        path: &mut Vec<usize>,
        panes: &mut Vec<(u64, Rect)>,
        dividers: &mut Vec<Divider>,
    ) {
        match self {
            Node::Pane(id) => panes.push((*id, area)),
            Node::Split { dir, ratio, children } => {
                let [first, rect, second] = cut(area, *dir, *ratio);
                dividers.push(Divider { path: path.clone(), dir: *dir, rect, area });
                for (i, area) in [first, second].into_iter().enumerate() {
                    path.push(i);
                    children[i].walk(area, path, panes, dividers);
                    path.pop();
                }
            }
        }
    }
}

impl Layout {
    pub fn new(pane: u64) -> Self {
        Self { root: Node::Pane(pane) }
    }

    pub fn split(&mut self, target: u64, new: u64, dir: Dir) {
        if let Some(node) = self.root.find(target) {
            let children = Box::new([Node::Pane(target), Node::Pane(new)]);
            *node = Node::Split { dir, ratio: 0.5, children };
        }
    }

    /// Removes a pane and returns the one that should get the focus, or `None` if it was the last.
    pub fn close(&mut self, pane: u64) -> Option<u64> {
        self.root.close(pane)
    }

    pub fn rects(&self, area: Rect) -> Vec<(u64, Rect)> {
        self.walk(area).0
    }

    pub fn dividers(&self, area: Rect) -> Vec<Divider> {
        self.walk(area).1
    }

    fn walk(&self, area: Rect) -> (Vec<(u64, Rect)>, Vec<Divider>) {
        let (mut panes, mut dividers) = (vec![], vec![]);
        self.root.walk(area, &mut vec![], &mut panes, &mut dividers);
        (panes, dividers)
    }

    pub fn set_ratio(&mut self, divider: &Divider, value: f32) {
        let mut node = &mut self.root;
        for &i in &divider.path {
            let Node::Split { children, .. } = node else { return };
            node = &mut children[i];
        }
        if let Node::Split { ratio, .. } = node {
            *ratio = value.clamp(0.1, 0.9);
        }
    }

    /// The pane on that side sharing the longest edge.
    pub fn neighbor(&self, area: Rect, from: u64, side: Side) -> Option<u64> {
        let rects = self.rects(area);
        let from = rects.iter().find(|(id, _)| *id == from)?.1;
        let shared = |r: &Rect| {
            let gap = match side {
                Side::Up => from.top() - r.bottom(),
                Side::Down => r.top() - from.bottom(),
                Side::Left => from.left() - r.right(),
                Side::Right => r.left() - from.right(),
            };
            let both = from.intersect(*r);
            let edge = match side {
                Side::Up | Side::Down => both.width(),
                Side::Left | Side::Right => both.height(),
            };
            ((0.0..=DIVIDER + 0.5).contains(&gap) && edge > 0.0).then_some(edge)
        };
        rects
            .iter()
            .filter_map(|(id, r)| Some((*id, shared(r)?)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    const AREA: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(804.0, 404.0) };

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }

    /// 1 | 2
    /// 3 | 4
    fn grid() -> Layout {
        let mut l = Layout::new(1);
        l.split(1, 2, Dir::Vertical);
        l.split(1, 3, Dir::Horizontal);
        l.split(2, 4, Dir::Horizontal);
        l
    }

    #[test]
    fn one_pane_fills_the_area() {
        assert_eq!(Layout::new(1).rects(AREA), [(1, AREA)]);
        assert!(Layout::new(1).dividers(AREA).is_empty());
    }

    #[test]
    fn vertical_puts_panes_side_by_side() {
        let mut l = Layout::new(1);
        l.split(1, 2, Dir::Vertical);
        let expected = [(1, rect(0.0, 0.0, 400.0, 404.0)), (2, rect(404.0, 0.0, 400.0, 404.0))];
        assert_eq!(l.rects(AREA), expected);
        assert_eq!(l.dividers(AREA)[0].rect, rect(400.0, 0.0, 4.0, 404.0));
    }

    #[test]
    fn horizontal_stacks_panes() {
        let mut l = Layout::new(1);
        l.split(1, 2, Dir::Horizontal);
        let expected = [(1, rect(0.0, 0.0, 804.0, 200.0)), (2, rect(0.0, 204.0, 804.0, 200.0))];
        assert_eq!(l.rects(AREA), expected);
    }

    #[test]
    fn dividers_resize_their_own_split_within_limits() {
        let mut l = grid();
        let right = l.dividers(AREA).into_iter().find(|d| d.rect.min == pos2(404.0, 200.0));
        let right = right.expect("the right column has a divider");
        assert_eq!(right.dir, Dir::Horizontal);
        l.set_ratio(&right, 0.25);
        let rects = l.rects(AREA);
        assert_eq!(rects.iter().find(|r| r.0 == 2).unwrap().1, rect(404.0, 0.0, 400.0, 100.0));
        assert_eq!(rects.iter().find(|r| r.0 == 1).unwrap().1, rect(0.0, 0.0, 400.0, 200.0));
        l.set_ratio(&right, 0.0);
        assert_eq!(l.rects(AREA).iter().find(|r| r.0 == 2).unwrap().1.height(), 40.0);
        l.set_ratio(&right, 1.0);
        assert_eq!(l.rects(AREA).iter().find(|r| r.0 == 2).unwrap().1.height(), 360.0);
    }

    #[test]
    fn the_pointer_position_gives_the_ratio() {
        let mut l = Layout::new(1);
        l.split(1, 2, Dir::Vertical);
        assert_eq!(l.dividers(AREA)[0].ratio_at(pos2(202.0, 10.0)), 0.25);
    }

    #[test]
    fn closing_gives_the_space_to_the_sibling() {
        let mut l = grid();
        assert_eq!(l.close(4), Some(2));
        assert!(l.rects(AREA).contains(&(2, rect(404.0, 0.0, 400.0, 404.0))));
        assert_eq!(l.close(2), Some(1));
        assert_eq!(l.close(1), Some(3));
        assert_eq!(l.rects(AREA), [(3, AREA)]);
        assert_eq!(l.close(3), None);
    }

    #[test]
    fn neighbors_share_an_edge() {
        let l = grid();
        assert_eq!(l.neighbor(AREA, 1, Side::Right), Some(2));
        assert_eq!(l.neighbor(AREA, 1, Side::Down), Some(3));
        assert_eq!(l.neighbor(AREA, 4, Side::Left), Some(3));
        assert_eq!(l.neighbor(AREA, 4, Side::Up), Some(2));
        assert_eq!(l.neighbor(AREA, 1, Side::Left), None);
        assert_eq!(l.neighbor(AREA, 1, Side::Up), None);
    }

    #[test]
    fn the_neighbor_with_the_longest_shared_edge_wins() {
        let mut l = grid();
        let left = l.dividers(AREA).into_iter().find(|d| d.rect.min == pos2(0.0, 200.0)).unwrap();
        l.set_ratio(&left, 0.7);
        assert_eq!(l.neighbor(AREA, 1, Side::Right), Some(2));
        assert_eq!(l.neighbor(AREA, 3, Side::Right), Some(4));
        l.set_ratio(&left, 0.1);
        let right = l.dividers(AREA).into_iter().find(|d| d.rect.min == pos2(404.0, 200.0));
        l.set_ratio(&right.unwrap(), 0.9);
        assert_eq!(l.neighbor(AREA, 3, Side::Right), Some(2));
    }
}
