//! Where the separate side panels sit, and what moving one of them does to the others.
//! Panels are numbered 0 queue, 1 lyrics, 2 info. Nothing here draws anything.

/// Where a panel can be put.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DockTo {
    /// its own column at the outer left / right edge
    Left,
    Right,
    /// in the same column as another panel, over or under it
    Above(usize),
    Below(usize),
    /// its own column next to another panel's column (`true` = on the left of it)
    Beside(usize, bool),
    /// out of its column, into one of its own right next to it
    Unstack,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Arrangement {
    pub open: [bool; 3],
    /// which side of the window a column is on (`true` = left)
    pub left: [bool; 3],
    /// which panel each panel sits under; -1 = top of its own column
    pub below: [i8; 3],
    /// which columns are drawn first, and so end up nearest the window edge
    pub order: [u8; 3],
}

impl Arrangement {
    /// A panel is the top of a column unless it is stacked below another open panel.
    pub fn is_root(&self, i: usize) -> bool {
        let b = self.below[i];
        b < 0 || b as usize >= 3 || !self.open[b as usize] || b as usize == i
    }

    /// The open panels of the column that starts with `root`, top to bottom.
    pub fn members(&self, root: usize) -> Vec<usize> {
        let mut members = vec![root];
        let mut idx = 0;
        while idx < members.len() {
            let k = members[idx] as i8;
            for j in 0..3 {
                if self.open[j] && self.below[j] == k && !members.contains(&j) {
                    members.push(j);
                }
            }
            idx += 1;
        }
        members
    }

    /// The panel at the top of the column `i` is in.
    pub fn root_of(&self, i: usize) -> usize {
        let mut cur = i;
        for _ in 0..3 {
            if self.is_root(cur) {
                break;
            }
            cur = self.below[cur] as usize;
        }
        cur
    }

    /// All three panel numbers in drawing order, whatever the saved list contains.
    pub fn ordered(&self) -> [usize; 3] {
        let mut out = Vec::with_capacity(3);
        for k in self.order.iter().map(|k| *k as usize).chain(0..3) {
            if k < 3 && !out.contains(&k) {
                out.push(k);
            }
        }
        [out[0], out[1], out[2]]
    }

    /// The columns on screen: (on the left, panels top to bottom), left side first, outermost first.
    pub fn columns(&self) -> Vec<(bool, Vec<usize>)> {
        let mut out = Vec::new();
        for side in [true, false] {
            for r in self.ordered() {
                if self.open[r] && self.is_root(r) && self.left[r] == side {
                    out.push((side, self.members(r)));
                }
            }
        }
        out
    }

    fn set_order(&mut self, order: Vec<usize>) {
        for (slot, k) in self.order.iter_mut().zip(order) {
            *slot = k as u8;
        }
    }

    /// Puts `i` right before or right after `other` in the drawing order.
    fn reorder(&mut self, i: usize, other: usize, before: bool) {
        let mut order: Vec<usize> = self.ordered().into_iter().filter(|k| *k != i).collect();
        let at = order.iter().position(|k| *k == other).unwrap_or(0);
        order.insert(if before { at } else { at + 1 }, i);
        self.set_order(order);
    }

    /// Takes `i` out of its column; the others close the gap and stay where they are.
    fn detach(&mut self, i: usize) {
        let root = self.root_of(i);
        let column = self.members(root);
        let side = self.left[root];
        for j in 0..3 {
            // closed panels forget that they were under this one
            if !self.open[j] && self.below[j] == i as i8 {
                self.below[j] = -1;
            }
        }
        let rest: Vec<usize> = column.into_iter().filter(|k| *k != i).collect();
        let mut above: i8 = -1;
        for &k in &rest {
            self.below[k] = above;
            self.left[k] = side;
            above = k as i8;
        }
        self.below[i] = -1;
        self.left[i] = side;
        if root == i {
            if let Some(&next) = rest.first() {
                self.reorder(next, i, true);
            }
        }
    }

    /// Moves panel `i`. It must be open, and so must the panel it is put next to.
    pub fn dock(&mut self, i: usize, to: DockTo) {
        let target = match to {
            DockTo::Above(t) | DockTo::Below(t) | DockTo::Beside(t, _) => Some(t),
            _ => None,
        };
        if target.map_or(false, |t| t == i || t >= 3 || !self.open[t]) {
            return;
        }
        // one of the panels it is leaving behind, if it shares a column
        let neighbour = self.members(self.root_of(i)).into_iter().find(|&k| k != i);
        self.detach(i);
        match to {
            DockTo::Left | DockTo::Right => {
                self.left[i] = to == DockTo::Left;
                let first = self.ordered()[0];
                if first != i {
                    self.reorder(i, first, true);
                }
            }
            DockTo::Below(t) => {
                for j in 0..3 {
                    if j != i && self.open[j] && self.below[j] == t as i8 {
                        self.below[j] = i as i8;
                    }
                }
                self.below[i] = t as i8;
                self.left[i] = self.left[self.root_of(t)];
            }
            DockTo::Above(t) => {
                let t_root = self.root_of(t);
                self.left[i] = self.left[t_root];
                if t_root == t {
                    self.below[i] = -1;
                    self.reorder(i, t, true);
                } else {
                    self.below[i] = self.below[t];
                }
                self.below[t] = i as i8;
            }
            DockTo::Beside(t, on_left) => {
                let r = self.root_of(t);
                self.left[i] = self.left[r];
                // on the left side "left of" is towards the window edge, on the right side "right of" is
                self.reorder(i, r, on_left == self.left[r]);
            }
            DockTo::Unstack => {
                if let Some(n) = neighbour {
                    self.reorder(i, self.root_of(n), false);
                }
            }
        }
    }

    /// Would moving `i` there change what is on screen?
    pub fn changes(&self, i: usize, to: DockTo) -> bool {
        let mut after = *self;
        after.dock(i, to);
        after.columns() != self.columns()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_in_own_columns() -> Arrangement {
        Arrangement { open: [true; 3], left: [false; 3], below: [-1; 3], order: [0, 1, 2] }
    }

    fn right(panels: &[&[usize]]) -> Vec<(bool, Vec<usize>)> {
        panels.iter().map(|p| (false, p.to_vec())).collect()
    }

    #[test]
    fn above_and_below_stack_into_one_column() {
        let mut a = all_in_own_columns();
        a.dock(1, DockTo::Below(0));
        assert_eq!(a.columns(), right(&[&[0, 1], &[2]]));
        a.dock(2, DockTo::Above(0));
        assert_eq!(a.columns(), right(&[&[2, 0, 1]]));
        a.dock(1, DockTo::Above(0));
        assert_eq!(a.columns(), right(&[&[2, 1, 0]]));
    }

    #[test]
    fn moving_the_top_panel_leaves_the_rest_in_place() {
        let mut a = all_in_own_columns();
        a.dock(1, DockTo::Below(0));
        a.dock(0, DockTo::Left);
        assert_eq!(a.columns(), vec![(true, vec![0]), (false, vec![1]), (false, vec![2])]);
    }

    #[test]
    fn moving_within_a_column_swaps_places() {
        let mut a = all_in_own_columns();
        a.dock(1, DockTo::Below(0));
        a.dock(2, DockTo::Below(1));
        a.dock(0, DockTo::Below(2));
        assert_eq!(a.columns(), right(&[&[1, 2, 0]]));
        a.dock(2, DockTo::Above(1));
        assert_eq!(a.columns(), right(&[&[2, 1, 0]]));
    }

    #[test]
    fn beside_and_edges_choose_the_column_order() {
        let mut a = all_in_own_columns();
        // on the right side the first column drawn is the rightmost one
        a.dock(2, DockTo::Right);
        assert_eq!(a.columns(), right(&[&[2], &[0], &[1]]));
        a.dock(2, DockTo::Beside(0, true));
        assert_eq!(a.columns(), right(&[&[0], &[2], &[1]]));
        a.dock(2, DockTo::Beside(0, false));
        assert_eq!(a.columns(), right(&[&[2], &[0], &[1]]));
        a.dock(0, DockTo::Left);
        a.dock(1, DockTo::Beside(0, true));
        assert_eq!(a.columns()[..2], [(true, vec![1]), (true, vec![0])]);
    }

    #[test]
    fn unstack_goes_next_to_the_old_column() {
        let mut a = all_in_own_columns();
        a.dock(2, DockTo::Below(0));
        a.dock(2, DockTo::Unstack);
        assert_eq!(a.columns(), right(&[&[0], &[2], &[1]]));
    }

    #[test]
    fn drops_that_change_nothing_are_recognised() {
        let mut a = all_in_own_columns();
        a.dock(1, DockTo::Below(0));
        assert!(!a.changes(1, DockTo::Below(0)));
        assert!(!a.changes(0, DockTo::Above(1)));
        assert!(a.changes(1, DockTo::Above(0)));
        // panel 2 is already alone on the right
        assert!(!a.changes(2, DockTo::Unstack));
        assert!(!a.changes(2, DockTo::Beside(0, true)));
        assert!(a.changes(2, DockTo::Beside(0, false)));
    }

    #[test]
    fn unstacking_the_top_panel_stays_by_its_old_column() {
        let mut a = all_in_own_columns();
        a.dock(2, DockTo::Below(1));
        a.dock(1, DockTo::Unstack);
        assert_eq!(a.columns(), right(&[&[0], &[2], &[1]]));
    }

    #[test]
    fn closed_panels_and_bad_saved_order_do_no_harm() {
        let mut a = Arrangement { open: [true, false, true], left: [false; 3], below: [-1, 0, 1], order: [9, 9, 9] };
        assert_eq!(a.ordered(), [0, 1, 2]);
        assert_eq!(a.columns(), right(&[&[0], &[2]]));
        a.dock(2, DockTo::Below(0));
        a.open[1] = true;
        for i in 0..3 {
            assert!(a.is_root(a.root_of(i)));
        }
        assert_eq!(a.columns().iter().map(|c| c.1.len()).sum::<usize>(), 3);
    }

    #[test]
    fn no_move_ever_loses_or_doubles_a_panel() {
        let moves = |i: usize| {
            let mut v = vec![DockTo::Left, DockTo::Right, DockTo::Unstack];
            for t in (0..3).filter(|t| *t != i) {
                v.extend([DockTo::Above(t), DockTo::Below(t), DockTo::Beside(t, true), DockTo::Beside(t, false)]);
            }
            v
        };
        let mut seen = vec![all_in_own_columns()];
        let mut at = 0;
        while at < seen.len() {
            for i in 0..3 {
                for m in moves(i) {
                    let mut a = seen[at];
                    a.dock(i, m);
                    let mut shown: Vec<usize> = a.columns().into_iter().flat_map(|c| c.1).collect();
                    shown.sort();
                    assert_eq!(shown, vec![0, 1, 2], "{:?} then {i} {m:?}", seen[at]);
                    if !seen.contains(&a) {
                        seen.push(a);
                    }
                }
            }
            at += 1;
        }
    }
}
