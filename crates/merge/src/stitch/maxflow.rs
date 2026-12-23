// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A minimum cut of a graph, for the merge's seams: Boykov and Kolmogorov's max-flow algorithm (Y. Boykov, V.
//! Kolmogorov, "An Experimental Comparison of Min-Cut/Max-Flow Algorithms for Energy Minimization in Vision",
//! IEEE TPAMI 26(9), 2004), as Tonalité for iPhone's `MaxFlow.swift` (Packages/TonaliteKit/Sources/Stitch) has it
//! from the paper, written again step for step: a graph has many cuts of the least cost, and which of them is
//! found hangs on the order the trees grow in. Integer capacities.

#[derive(Clone, Copy, PartialEq)]
enum Tree {
    Free,
    Source,
    Sink,
}

const NONE: i32 = -1;
const TO_TERMINAL: i32 = -2;

pub struct MaxFlow {
    // Arcs: each node's out-arcs are chained from `first` by `next`; `sister` is the reverse arc.
    head: Vec<i32>,
    next: Vec<i32>,
    sister: Vec<i32>,
    residual: Vec<i64>,
    first: Vec<i32>,
    /// Residual capacity from the source (positive) or to the sink (negative).
    terminal: Vec<i64>,
    flow: i64,
    tree: Vec<Tree>,
    /// The arc from a node to its parent; `TO_TERMINAL` for a root, `NONE` for no parent.
    parent: Vec<i32>,
    stamp: Vec<i32>,
    distance: Vec<i32>,
}

impl MaxFlow {
    pub fn new(nodes: usize) -> MaxFlow {
        MaxFlow {
            head: vec![],
            next: vec![],
            sister: vec![],
            residual: vec![],
            first: vec![-1; nodes],
            terminal: vec![0; nodes],
            flow: 0,
            tree: vec![Tree::Free; nodes],
            parent: vec![NONE; nodes],
            stamp: vec![0; nodes],
            distance: vec![0; nodes],
        }
    }

    /// What cutting `node` from the source costs (`source`) and from the sink (`sink`): a node on the sink's side
    /// pays `source`, on the source's side `sink`.
    pub fn set_terminals(&mut self, node: usize, source: i64, sink: i64) {
        let both = source.min(sink);
        self.flow += both;
        self.terminal[node] += (source - both) - (sink - both);
    }

    /// An edge between `a` and `b`: `ab` its capacity from a to b, `ba` from b to a.
    pub fn add_edge(&mut self, a: usize, b: usize, ab: i64, ba: i64) {
        let i = self.head.len() as i32;
        self.head.push(b as i32);
        self.next.push(self.first[a]);
        self.sister.push(i + 1);
        self.residual.push(ab);
        self.first[a] = i;
        self.head.push(a as i32);
        self.next.push(self.first[b]);
        self.sister.push(i);
        self.residual.push(ba);
        self.first[b] = i + 1;
    }

    /// Whether `node` is on the source's side of the minimum cut found (`solve`).
    pub fn on_source_side(&self, node: usize) -> bool {
        self.tree[node] == Tree::Source
    }

    /// The maximum flow; the cut is then `on_source_side`.
    pub fn solve(&mut self) -> i64 {
        let nodes = self.first.len();
        let mut active: Vec<i32> = Vec::with_capacity(nodes);
        let mut is_active = vec![false; nodes];
        fn activate(p: usize, active: &mut Vec<i32>, is_active: &mut [bool]) {
            if !is_active[p] {
                is_active[p] = true;
                active.push(p as i32);
            }
        }
        for p in 0..nodes {
            if self.terminal[p] > 0 {
                self.tree[p] = Tree::Source;
                self.parent[p] = TO_TERMINAL;
                self.distance[p] = 1;
                activate(p, &mut active, &mut is_active);
            } else if self.terminal[p] < 0 {
                self.tree[p] = Tree::Sink;
                self.parent[p] = TO_TERMINAL;
                self.distance[p] = 1;
                activate(p, &mut active, &mut is_active);
            }
        }
        let mut time: i32 = 0;
        let mut cursor = 0usize;
        let mut orphans: Vec<i32> = vec![];
        while cursor < active.len() {
            let p = active[cursor] as usize;
            // Growth: from `p`, until a path from the source to the sink is found.
            if self.tree[p] == Tree::Free {
                is_active[p] = false;
                cursor += 1;
                continue;
            }
            let mut middle: i32 = NONE;
            let mut a = self.first[p];
            while a >= 0 {
                let arc = a as usize;
                let q = self.head[arc] as usize;
                if self.tree[p] == Tree::Source {
                    if self.residual[arc] > 0 {
                        if self.tree[q] == Tree::Free {
                            self.tree[q] = Tree::Source;
                            self.parent[q] = self.sister[arc];
                            self.stamp[q] = self.stamp[p];
                            self.distance[q] = self.distance[p] + 1;
                            activate(q, &mut active, &mut is_active);
                        } else if self.tree[q] == Tree::Sink {
                            middle = a;
                            break;
                        }
                    }
                } else {
                    let back = self.sister[arc];
                    if self.residual[back as usize] > 0 {
                        if self.tree[q] == Tree::Free {
                            self.tree[q] = Tree::Sink;
                            self.parent[q] = back;
                            self.stamp[q] = self.stamp[p];
                            self.distance[q] = self.distance[p] + 1;
                            activate(q, &mut active, &mut is_active);
                        } else if self.tree[q] == Tree::Source {
                            middle = back;
                            break;
                        }
                    }
                }
                a = self.next[arc];
            }
            if middle < 0 {
                // Nothing more from `p`.
                is_active[p] = false;
                cursor += 1;
                continue;
            }
            // `p` stays active: it may touch the other tree again once this path is saturated.
            time += 1;
            self.augment(middle, &mut orphans);
            self.adopt(&mut orphans, time, &mut active, &mut is_active);
            if cursor > 1 << 16 {
                // Keep the queue short: drop what has been passed.
                active.drain(..cursor);
                cursor = 0;
            }
        }
        self.flow
    }

    /// Pushes the bottleneck along the path through `middle` (from a source tree node to a sink tree node).
    fn augment(&mut self, middle: i32, orphans: &mut Vec<i32>) {
        let m = middle as usize;
        let (u, v) = (
            self.head[self.sister[m] as usize] as usize,
            self.head[m] as usize,
        );
        // The bottleneck.
        let mut delta = self.residual[m];
        let mut x = u;
        while self.parent[x] != TO_TERMINAL {
            let pa = self.parent[x] as usize;
            delta = delta.min(self.residual[self.sister[pa] as usize]);
            x = self.head[pa] as usize;
        }
        delta = delta.min(self.terminal[x]);
        x = v;
        while self.parent[x] != TO_TERMINAL {
            let pa = self.parent[x] as usize;
            delta = delta.min(self.residual[pa]);
            x = self.head[pa] as usize;
        }
        delta = delta.min(-self.terminal[x]);
        // Through the middle.
        self.residual[m] -= delta;
        self.residual[self.sister[m] as usize] += delta;
        // The source's side.
        x = u;
        while self.parent[x] != TO_TERMINAL {
            let pa = self.parent[x] as usize;
            let back = self.sister[pa] as usize;
            self.residual[back] -= delta;
            self.residual[pa] += delta;
            let up = self.head[pa] as usize;
            if self.residual[back] == 0 {
                self.parent[x] = NONE;
                orphans.push(x as i32);
            }
            x = up;
        }
        self.terminal[x] -= delta;
        if self.terminal[x] == 0 {
            self.parent[x] = NONE;
            orphans.push(x as i32);
        }
        // The sink's side.
        x = v;
        while self.parent[x] != TO_TERMINAL {
            let pa = self.parent[x] as usize;
            self.residual[pa] -= delta;
            self.residual[self.sister[pa] as usize] += delta;
            let up = self.head[pa] as usize;
            if self.residual[pa] == 0 {
                self.parent[x] = NONE;
                orphans.push(x as i32);
            }
            x = up;
        }
        self.terminal[x] += delta;
        if self.terminal[x] == 0 {
            self.parent[x] = NONE;
            orphans.push(x as i32);
        }
        self.flow += delta;
    }

    /// Finds the orphans new parents in their own tree, or frees them.
    fn adopt(
        &mut self,
        orphans: &mut Vec<i32>,
        time: i32,
        active: &mut Vec<i32>,
        is_active: &mut [bool],
    ) {
        let mut k = 0;
        while k < orphans.len() {
            let p = orphans[k] as usize;
            k += 1;
            let side = self.tree[p];
            let mut best: i32 = NONE;
            let mut best_distance = i32::MAX;
            let mut a = self.first[p];
            while a >= 0 {
                let arc = a as usize;
                let q = self.head[arc] as usize;
                // A parent must carry flow towards `p` (source tree) or from it (sink tree).
                let carries = if side == Tree::Source {
                    self.residual[self.sister[arc] as usize] > 0
                } else {
                    self.residual[arc] > 0
                };
                if carries && self.tree[q] == side && self.parent[q] != NONE {
                    // Is `q` rooted at a terminal? Walk up, counting.
                    let mut d: i32 = 0;
                    let mut j = q;
                    let mut rooted = false;
                    loop {
                        if self.stamp[j] == time {
                            d += self.distance[j];
                            rooted = true;
                            break;
                        }
                        d += 1;
                        if self.parent[j] == TO_TERMINAL {
                            self.stamp[j] = time;
                            self.distance[j] = 1;
                            rooted = true;
                            break;
                        }
                        if self.parent[j] == NONE {
                            break;
                        }
                        j = self.head[self.parent[j] as usize] as usize;
                    }
                    if rooted {
                        if d < best_distance {
                            best_distance = d;
                            best = a;
                        }
                        // Mark the way up with its distances.
                        let mut j = q;
                        let mut dd = d;
                        while self.stamp[j] != time {
                            self.stamp[j] = time;
                            self.distance[j] = dd;
                            dd -= 1;
                            j = self.head[self.parent[j] as usize] as usize;
                        }
                    }
                }
                a = self.next[arc];
            }
            if best >= 0 {
                self.parent[p] = best;
                self.stamp[p] = time;
                self.distance[p] = best_distance + 1;
                continue;
            }
            // No parent: `p` is freed; its neighbours in its tree may grow into it again, its children are
            // orphans.
            a = self.first[p];
            while a >= 0 {
                let arc = a as usize;
                let q = self.head[arc] as usize;
                if self.tree[q] == side {
                    let carries = if side == Tree::Source {
                        self.residual[self.sister[arc] as usize] > 0
                    } else {
                        self.residual[arc] > 0
                    };
                    if carries && !is_active[q] {
                        is_active[q] = true;
                        active.push(q as i32);
                    }
                    if self.parent[q] >= 0 && self.head[self.parent[q] as usize] as usize == p {
                        self.parent[q] = NONE;
                        orphans.push(q as i32);
                    }
                }
                a = self.next[arc];
            }
            self.tree[p] = Tree::Free;
        }
        orphans.clear();
    }
}
