//! Which candidate each turn pairs with (ADR 8, decision 27): the longest chain of turns whose
//! transcript items run in order, so one bad match costs one wrong turn and not all after it.

/// A max-Fenwick tree over transcript positions: the longest chain ending before a position.
struct Best {
    tree: Vec<(u32, i64)>,
}

impl Best {
    fn new(n: usize) -> Self {
        Self {
            tree: vec![(0, -1); n + 2],
        }
    }

    /// The best (length, node) among positions below `pos`.
    fn before(&self, pos: usize) -> (u32, i64) {
        let mut best = (0, -1);
        let mut i = pos;
        while i > 0 {
            if self.tree[i].0 > best.0 {
                best = self.tree[i];
            }
            i -= i & i.wrapping_neg();
        }
        best
    }

    fn put(&mut self, pos: usize, value: (u32, i64)) {
        let mut i = pos + 1;
        while i < self.tree.len() {
            if value.0 > self.tree[i].0 {
                self.tree[i] = value;
            }
            i += i & i.wrapping_neg();
        }
    }
}

/// For each turn the index of its chosen candidate, from the first transcript position of each
/// candidate. `None` for a turn outside the longest chain.
pub(super) fn plan(positions: &[Vec<usize>], items: usize) -> Vec<Option<usize>> {
    let mut best = Best::new(items);
    // node: (turn, candidate, parent node)
    let mut nodes: Vec<(usize, usize, i64)> = Vec::new();
    let mut top = (0u32, -1i64);
    for (turn, cands) in positions.iter().enumerate() {
        let mut found = Vec::new();
        for (j, &at) in cands.iter().enumerate() {
            let (len, parent) = best.before(at);
            nodes.push((turn, j, parent));
            found.push((at, (len + 1, nodes.len() as i64 - 1)));
        }
        for (at, value) in found {
            best.put(at, value);
            if value.0 > top.0 {
                top = value;
            }
        }
    }
    let mut chosen = vec![None; positions.len()];
    let mut node = top.1;
    while node >= 0 {
        let (turn, cand, parent) = nodes[node as usize];
        chosen[turn] = Some(cand);
        node = parent;
    }
    chosen
}
