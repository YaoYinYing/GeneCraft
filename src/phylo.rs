//! Phylogenetic trees from aligned sequences: pairwise p-distance, Neighbor-Joining and
//! Newick export.
//!
//! The tree is unrooted (Neighbor-Joining, Saitou & Nei 1987). It is stored as a rooted binary
//! structure whose root is the last join, which is enough to draw it, to write it as Newick and
//! to compare path lengths with the input distances; the choice of root has no meaning.

/// One node of the tree. Leaves have a name and no children; internal nodes have children.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Leaf name (`None` for internal nodes).
    pub name: Option<String>,
    /// Child node indices (empty for a leaf).
    pub children: Vec<usize>,
    /// Length of the branch from the parent to this node (the root's is 0).
    pub branch_len: f32,
}

/// A Neighbor-Joining tree. Leaves are nodes `0..n_leaves` in input order.
#[derive(Clone, Debug, PartialEq)]
pub struct Tree {
    pub nodes: Vec<Node>,
    pub root: usize,
    pub n_leaves: usize,
}

impl Tree {
    /// Indices of the leaves (nodes without children), in node order.
    pub fn leaves(&self) -> Vec<usize> {
        (0..self.nodes.len()).filter(|&i| self.nodes[i].children.is_empty()).collect()
    }

    /// Parent index of every node (`None` for the root).
    fn parents(&self) -> Vec<Option<usize>> {
        let mut p = vec![None; self.nodes.len()];
        for (i, n) in self.nodes.iter().enumerate() {
            for &c in &n.children {
                if let Some(slot) = p.get_mut(c) {
                    *slot = Some(i);
                }
            }
        }
        p
    }

    /// Distance from the root (sum of branch lengths on the path down to the node).
    pub fn depths(&self) -> Vec<f32> {
        let mut d = vec![0.0f32; self.nodes.len()];
        fn walk(tree: &Tree, i: usize, acc: f32, d: &mut Vec<f32>) {
            d[i] = acc + tree.nodes[i].branch_len;
            for &c in &tree.nodes[i].children {
                walk(tree, c, d[i], d);
            }
        }
        if !self.nodes.is_empty() {
            d[self.root] = 0.0;
            for &c in &self.nodes[self.root].children {
                walk(self, c, 0.0, &mut d);
            }
        }
        d
    }

    /// Total length of all branches.
    pub fn total_length(&self) -> f32 {
        self.nodes.iter().enumerate().filter(|(i, _)| *i != self.root).map(|(_, n)| n.branch_len).sum()
    }

    /// Leaf order for drawing: left to right as the rooted structure is laid out.
    pub fn leaf_order(&self) -> Vec<usize> {
        let mut out = Vec::new();
        fn walk(tree: &Tree, i: usize, out: &mut Vec<usize>) {
            if tree.nodes[i].children.is_empty() {
                out.push(i);
            } else {
                for &c in &tree.nodes[i].children {
                    walk(tree, c, out);
                }
            }
        }
        if !self.nodes.is_empty() {
            walk(self, self.root, &mut out);
        }
        out
    }

    /// Path distance between two nodes along the tree (sum of branch lengths).
    pub fn distance(&self, a: usize, b: usize) -> f32 {
        if a >= self.nodes.len() || b >= self.nodes.len() {
            return 0.0;
        }
        let parent = self.parents();
        let mut anc = vec![false; self.nodes.len()];
        let mut cur = Some(a);
        while let Some(i) = cur {
            anc[i] = true;
            cur = parent[i];
        }
        // walk up from b to the first common ancestor, summing both paths
        let mut b_path = 0.0f32;
        let mut cur_b = b;
        while !anc[cur_b] {
            b_path += self.nodes[cur_b].branch_len;
            match parent[cur_b] {
                Some(p) => cur_b = p,
                None => break,
            }
        }
        let lca = cur_b;
        let mut a_path = 0.0f32;
        let mut cur_a = a;
        while cur_a != lca {
            a_path += self.nodes[cur_a].branch_len;
            match parent[cur_a] {
                Some(p) => cur_a = p,
                None => break,
            }
        }
        a_path + b_path
    }

    /// Draw positions: `xs` = distance from the root, `ys` = leaf rank (in-leaf order) with
    /// every internal node midway between its children.
    pub fn layout(&self) -> TreeLayout {
        let mut xs = self.depths();
        let mut ys = vec![0.0f32; self.nodes.len()];
        let mut next_leaf = 0.0f32;
        // returns the (lowest, highest) leaf y of the subtree; an internal node sits midway
        // between the top and bottom leaf of its subtree
        fn walk(tree: &Tree, i: usize, next: &mut f32, ys: &mut Vec<f32>) -> (f32, f32) {
            if tree.nodes[i].children.is_empty() {
                ys[i] = *next;
                *next += 1.0;
                return (ys[i], ys[i]);
            }
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for &c in &tree.nodes[i].children {
                let (a, b) = walk(tree, c, next, ys);
                lo = lo.min(a);
                hi = hi.max(b);
            }
            if lo > hi {
                lo = 0.0;
                hi = 0.0;
            }
            ys[i] = (lo + hi) * 0.5;
            (lo, hi)
        }
        if !self.nodes.is_empty() {
            walk(self, self.root, &mut next_leaf, &mut ys);
        }
        // xs are depths; keep the root at 0
        for (i, x) in xs.iter_mut().enumerate() {
            if i == self.root {
                *x = 0.0;
            }
        }
        TreeLayout { xs, ys }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TreeLayout {
    pub xs: Vec<f32>,
    pub ys: Vec<f32>,
}

/// Pairwise p-distance of aligned rows: the fraction of columns where two rows differ, over
/// the columns where both have a residue (gaps are ignored pairwise). `0..=1`.
pub fn p_distance(rows: &[Vec<u8>]) -> Vec<Vec<f32>> {
    let n = rows.len();
    let mut d = vec![vec![0.0f32; n]; n];
    for i in 0..n {
        for j in (i + 1)..n {
            let cols = rows[i].len().min(rows[j].len());
            let (mut diff, mut compared) = (0usize, 0usize);
            for c in 0..cols {
                let a = rows[i][c].to_ascii_uppercase();
                let b = rows[j][c].to_ascii_uppercase();
                if !a.is_ascii_alphabetic() || !b.is_ascii_alphabetic() || a == b'-' || b == b'-' {
                    continue;
                }
                compared += 1;
                if a != b {
                    diff += 1;
                }
            }
            let v = if compared > 0 { diff as f32 / compared as f32 } else { 0.0 };
            d[i][j] = v;
            d[j][i] = v;
        }
    }
    d
}

/// Neighbor-Joining (Saitou & Nei 1987): build an unrooted tree from a distance matrix.
/// Negative branch lengths (possible with non-additive distances such as p-distance) are
/// clamped to 0. Ties in Q are broken by taking the first pair in index order.
pub fn neighbor_joining(names: &[String], dist: &[Vec<f32>]) -> Tree {
    let n = names.len();
    if n == 0 {
        return Tree { nodes: Vec::new(), root: 0, n_leaves: 0 };
    }
    let mut nodes: Vec<Node> = names.iter().map(|nm| Node { name: Some(nm.clone()), children: Vec::new(), branch_len: 0.0 }).collect();
    if n == 1 {
        return Tree { nodes, root: 0, n_leaves: 1 };
    }
    let mut active: Vec<usize> = (0..n).collect();
    let mut d: Vec<Vec<f32>> = (0..n)
        .map(|i| (0..n).map(|j| if i == j { 0.0 } else { dist.get(i).and_then(|r| r.get(j)).copied().unwrap_or(0.0).max(0.0) }).collect())
        .collect();
    // NJ requires a positive distance for the branch-length split to stay finite; keep a tiny
    // floor only when dividing, never for the reported lengths.
    while active.len() > 2 {
        let m = active.len();
        let r: Vec<f32> = (0..m).map(|i| (0..m).map(|j| d[i][j]).sum()).collect();
        let mut best: Option<(usize, usize, f32)> = None;
        for i in 0..m {
            for j in (i + 1)..m {
                let q = (m as f32 - 2.0) * d[i][j] - r[i] - r[j];
                if best.map_or(true, |(_, _, bq)| q < bq - 1e-6) {
                    best = Some((i, j, q));
                }
            }
        }
        let (i, j, _) = best.unwrap_or((0, 1, 0.0));
        let dij = d[i][j];
        let li = (0.5 * dij + (r[i] - r[j]) / (2.0 * (m as f32 - 2.0))).max(0.0);
        let lj = (dij - li).max(0.0);
        let u = nodes.len();
        nodes.push(Node { name: None, children: vec![active[i], active[j]], branch_len: 0.0 });
        let ci = active[i];
        let cj = active[j];
        nodes[ci].branch_len = li;
        nodes[cj].branch_len = lj;
        // distances from the new node to the others, in the remaining order
        let rem: Vec<(usize, f32)> = (0..m)
            .filter(|&k| k != i && k != j)
            .map(|k| (k, (0.5 * (d[i][k] + d[j][k] - dij)).max(0.0)))
            .collect();
        let (hi, lo) = if i > j { (i, j) } else { (j, i) };
        active.remove(hi);
        active.remove(lo);
        for row in d.iter_mut() {
            row.remove(hi);
            row.remove(lo);
        }
        d.remove(hi);
        d.remove(lo);
        let mut new_row: Vec<f32> = rem.iter().map(|&(_, v)| v).collect();
        new_row.push(0.0);
        for (row_idx, row) in d.iter_mut().enumerate() {
            row.push(rem[row_idx].1);
        }
        d.push(new_row);
        active.push(u);
    }
    // join the last two nodes at the root
    let root = nodes.len();
    let (a, b) = (active[0], active[1]);
    let half = (d[0][1] * 0.5).max(0.0);
    nodes.push(Node { name: None, children: vec![a, b], branch_len: 0.0 });
    nodes[a].branch_len = half;
    nodes[b].branch_len = half;
    Tree { nodes, root, n_leaves: n }
}

/// Make a leaf name safe for Newick: no whitespace or tree punctuation.
pub fn newick_name(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| if c.is_whitespace() || "(),:;[]'\"".contains(c) { '_' } else { c })
        .collect();
    if s.is_empty() {
        "seq".to_string()
    } else {
        s
    }
}

fn fmt_len(v: f32) -> String {
    let s = format!("{:.4}", v.max(0.0));
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() {
        "0".to_string()
    } else {
        s.to_string()
    }
}

/// Newick text of the tree, e.g. `((A:0.1,B:0.1):0.2,C:0.25);`.
pub fn to_newick(tree: &Tree) -> String {
    fn walk(tree: &Tree, i: usize, root: bool, out: &mut String) {
        let node = &tree.nodes[i];
        if node.children.is_empty() {
            out.push_str(&newick_name(node.name.as_deref().unwrap_or("seq")));
        } else {
            out.push('(');
            for (k, &c) in node.children.iter().enumerate() {
                if k > 0 {
                    out.push(',');
                }
                walk(tree, c, false, out);
            }
            out.push(')');
        }
        if !root {
            out.push(':');
            out.push_str(&fmt_len(node.branch_len));
        }
    }
    let mut out = String::new();
    if tree.nodes.is_empty() {
        return String::new();
    }
    walk(tree, tree.root, true, &mut out);
    out.push(';');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// Leaf set below every node.
    fn leaf_sets(tree: &Tree) -> Vec<Vec<usize>> {
        fn walk(tree: &Tree, i: usize, out: &mut Vec<Vec<usize>>) -> Vec<usize> {
            let mut set = Vec::new();
            if tree.nodes[i].children.is_empty() {
                set.push(i);
            } else {
                for &c in &tree.nodes[i].children {
                    set.extend(walk(tree, c, out));
                }
            }
            out.push(set.clone());
            set
        }
        let mut out = Vec::new();
        walk(tree, tree.root, &mut out);
        out
    }

    #[test]
    fn p_distance_ignores_gap_columns_pairwise() {
        let rows = vec![b"ACGT-".to_vec(), b"ACGA-".to_vec(), b"TCGT-".to_vec()];
        let d = p_distance(&rows);
        assert!((d[0][1] - 0.25).abs() < 1e-6, "d(0,1)={}", d[0][1]);
        assert!((d[0][2] - 0.25).abs() < 1e-6, "d(0,2)={}", d[0][2]);
        assert!((d[1][2] - 0.5).abs() < 1e-6, "d(1,2)={}", d[1][2]);
        assert_eq!(d[0][0], 0.0);
        assert_eq!(d[1][0], d[0][1], "symmetric");
        // identical rows are at distance 0; all-gap overlaps do not divide by zero
        let same = p_distance(&[b"ACGT".to_vec(), b"ACGT".to_vec()]);
        assert_eq!(same[0][1], 0.0);
        let gaps = p_distance(&[b"AC--".to_vec(), b"AC--".to_vec()]);
        assert_eq!(gaps[0][1], 0.0);
    }

    #[test]
    fn neighbor_joining_recovers_an_additive_tree_and_its_lengths() {
        // distance matrix of the tree ((A:0.1,B:0.1):0.2,(C:0.1,D:0.1):0.2)
        let dist = vec![
            vec![0.0, 0.2, 0.6, 0.6],
            vec![0.2, 0.0, 0.6, 0.6],
            vec![0.6, 0.6, 0.0, 0.2],
            vec![0.6, 0.6, 0.2, 0.0],
        ];
        let tree = neighbor_joining(&names(&["A", "B", "C", "D"]), &dist);
        assert_eq!(tree.n_leaves, 4);
        assert_eq!(tree.leaves(), vec![0, 1, 2, 3]);
        // the path lengths between leaves reproduce the input matrix
        for i in 0..4 {
            for j in 0..4 {
                let got = tree.distance(i, j);
                assert!((got - dist[i][j]).abs() < 1e-4, "d({},{}) = {} expected {}", i, j, got, dist[i][j]);
            }
        }
        // the unrooted split separates {A,B} from {C,D}: one branch has exactly the leaves {0,1}
        let sets = leaf_sets(&tree);
        assert!(sets.iter().any(|s| s.len() == 2 && s.contains(&0) && s.contains(&1)), "no {{A,B}} clade: {:?}", sets);
        assert!((tree.total_length() - 0.8).abs() < 1e-4, "total branch length {}", tree.total_length());
    }

    #[test]
    fn neighbor_joining_clamps_negative_branches_and_handles_small_inputs() {
        // non-additive distances can demand a negative branch: it is clamped, never emitted
        let dist = vec![vec![0.0, 0.05, 0.9, 0.9], vec![0.05, 0.0, 0.9, 0.9], vec![0.9, 0.9, 0.0, 0.01], vec![0.9, 0.9, 0.01, 0.0]];
        let tree = neighbor_joining(&names(&["A", "B", "C", "D"]), &dist);
        assert!(tree.nodes.iter().all(|n| n.branch_len >= 0.0), "negative branch length in {:?}", tree.nodes);
        // two sequences: both attach to the root with half the distance
        let two = neighbor_joining(&names(&["X", "Y"]), &[vec![0.0, 0.4], vec![0.4, 0.0]]);
        assert_eq!(two.root, 2);
        assert_eq!(two.nodes[0].branch_len, 0.2);
        assert_eq!(two.nodes[1].branch_len, 0.2);
        // one sequence is its own root, no NaN
        let one = neighbor_joining(&names(&["only"]), &[vec![0.0]]);
        assert_eq!(one.root, 0);
        assert_eq!(to_newick(&one), "only;");
        assert!(neighbor_joining(&[], &[]).nodes.is_empty());
    }

    #[test]
    fn newick_has_branch_lengths_sanitised_names_and_semicolon() {
        let tree = neighbor_joining(
            &names(&["seq 1:x", "seq,2", "third"]),
            &[vec![0.0, 0.3, 0.5], vec![0.3, 0.0, 0.5], vec![0.5, 0.5, 0.0]],
        );
        let nwk = to_newick(&tree);
        assert!(nwk.ends_with(';'), "{}", nwk);
        assert!(nwk.contains("seq_1_x") && nwk.contains("seq_2") && nwk.contains("third"), "{}", nwk);
        assert!(!nwk.contains(' '), "no spaces in {}", nwk);
        assert_eq!(nwk.matches('(').count(), nwk.matches(')').count(), "balanced parentheses: {}", nwk);
        // a branch length is written without trailing zeros
        let hand = Tree {
            nodes: vec![
                Node { name: Some("A".into()), children: vec![], branch_len: 0.1 },
                Node { name: Some("B".into()), children: vec![], branch_len: 0.25 },
                Node { name: None, children: vec![0, 1], branch_len: 0.0 },
            ],
            root: 2,
            n_leaves: 2,
        };
        assert_eq!(to_newick(&hand), "(A:0.1,B:0.25);");
    }

    #[test]
    fn layout_puts_leaves_in_order_and_internal_nodes_between_their_children() {
        // ((A:0.1,B:0.2):0.3,C:0.4)
        let tree = Tree {
            nodes: vec![
                Node { name: Some("A".into()), children: vec![], branch_len: 0.1 },
                Node { name: Some("B".into()), children: vec![], branch_len: 0.2 },
                Node { name: Some("C".into()), children: vec![], branch_len: 0.4 },
                Node { name: None, children: vec![0, 1], branch_len: 0.3 },
                Node { name: None, children: vec![3, 2], branch_len: 0.0 },
            ],
            root: 4,
            n_leaves: 3,
        };
        assert_eq!(tree.leaf_order(), vec![0, 1, 2]);
        let l = tree.layout();
        assert_eq!(l.xs[4], 0.0);
        assert!((l.xs[3] - 0.3).abs() < 1e-6 && (l.xs[0] - 0.4).abs() < 1e-6 && (l.xs[2] - 0.4).abs() < 1e-6, "{:?}", l.xs);
        assert_eq!((l.ys[0], l.ys[1], l.ys[2]), (0.0, 1.0, 2.0));
        assert_eq!(l.ys[3], 0.5, "internal node midway between its two leaves");
        assert_eq!(l.ys[4], 1.0, "root midway between its two children");
    }
}
