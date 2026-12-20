//! Consecutive child runs in blocks and polyadic expressions. A growing
//! window can also produce a match before its leftmost child can be removed.
use super::{Child, Fragment};

const WINDOW: u32 = 15;

#[derive(Default)]
pub(super) struct Fragments {
    pub(super) items: Vec<Fragment>,
    parent: u32,
}

impl Fragments {
    pub(super) fn record(&mut self, node: Child, children: &[Child], ignored: bool, runs: bool) {
        if node.weight < WINDOW {
            return;
        }
        if !ignored {
            self.items.push(Fragment {
                key: key(node.hash),
                start: node.start,
                end: node.end,
                weight: node.weight,
                prefix: 0,
                parent: 0,
                first: 0,
                last: 0,
            });
        }
        if !runs {
            return;
        }
        self.parent += 1;
        let mut left = 0;
        let mut right = 0;
        let mut weight = 0;
        let mut prefix = 0;
        while weight < WINDOW {
            let Some(next) = children.get(right) else {
                return;
            };
            weight += next.weight;
            right += 1;
        }
        loop {
            let nodes = &children[left..right];
            let mut hash = 0i64;
            for item in nodes {
                hash = super::fold(hash, item.hash);
            }
            // Preserve the original child indices for joining. Leading and
            // trailing operators are not part of the final highlighted range.
            let first = nodes[0];
            let last = nodes[nodes.len() - 1];
            let from = usize::from(first.edge);
            let to = nodes.len() - 1 - usize::from(last.edge);
            self.items.push(Fragment {
                key: key(hash),
                start: nodes[from].start,
                end: nodes[to].end,
                weight: weight
                    - if first.edge { first.weight } else { 0 }
                    - if last.edge { last.weight } else { 0 },
                prefix: prefix + if first.edge { first.weight } else { 0 },
                parent: self.parent,
                first: left as u32,
                last: (right - 1) as u32,
            });
            if weight - first.weight < WINDOW {
                let Some(next) = children.get(right) else {
                    break;
                };
                right += 1;
                weight += next.weight;
            }
            if weight - first.weight >= WINDOW {
                left += 1;
                prefix += first.weight;
                weight -= first.weight;
            }
        }
    }
}

// HashFragmentIndexer uses Long.hashCode for the FileBasedIndex key.
fn key(hash: i64) -> u32 {
    (hash ^ (hash >> 32)) as u32
}
