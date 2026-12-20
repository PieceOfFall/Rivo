//! Match two overlapping or adjacent windows only when a corresponding
//! occurrence grows by exactly the same number of children.
use rivo_syntax::JavaFragment;

#[derive(Clone, Copy)]
pub(super) struct Site {
    pub(super) file: u32,
    pub(super) part: JavaFragment,
}

impl Site {
    fn siblings(self, other: Self) -> bool {
        self.file == other.file && self.part.parent == other.part.parent
    }
    fn intersects(self, other: Self) -> bool {
        self.siblings(other)
            && self.part.first <= other.part.last
            && other.part.first <= self.part.last
    }
    fn extension(self, other: Self) -> Option<u32> {
        (self.siblings(other)
            && self.part.first <= other.part.last
            && other.part.first <= self.part.last + 1)
            .then(|| other.part.last.saturating_sub(self.part.last))
    }
    fn union(self, other: Self) -> Self {
        let mut part = self.part;
        part.first = part.first.min(other.part.first);
        part.last = part.last.max(other.part.last);
        part.start = part.start.min(other.part.start);
        part.end = part.end.max(other.part.end);
        let end = (part.prefix + part.weight).max(other.part.prefix + other.part.weight);
        part.prefix = part.prefix.min(other.part.prefix);
        part.weight = end - part.prefix;
        Self {
            file: self.file,
            part,
        }
    }
}

pub(super) struct Candidate {
    pub(super) main: Site,
    pub(super) peers: Vec<Site>,
}
impl Candidate {
    fn join(&mut self, other: &Self) -> bool {
        let Some(delta) = self.main.extension(other.main) else {
            return false;
        };
        if delta == 0 {
            return true;
        }
        let main = self.main.union(other.main);
        let mut peers = Vec::new();
        for &left in &self.peers {
            if left.intersects(main) {
                continue;
            }
            if let Some(&right) = other
                .peers
                .iter()
                .find(|&&right| !right.intersects(main) && left.extension(right) == Some(delta))
            {
                peers.push(left.union(right));
            }
        }
        if peers.is_empty() {
            // When two incompatible matches overlap, keep the earlier one.
            return self.main.intersects(other.main);
        }
        self.main = main;
        self.peers = peers;
        true
    }
}

pub(super) fn unite(mut windows: Vec<Candidate>, result: &mut Vec<Candidate>) {
    windows.sort_by_key(|c| c.main.part.first);
    let mut iter = windows.into_iter();
    let Some(mut current) = iter.next() else {
        return;
    };
    for next in iter {
        if !current.join(&next) {
            if current.main.part.first != current.main.part.last {
                result.push(current);
            }
            current = next;
        }
    }
    if current.main.part.first != current.main.part.last {
        result.push(current);
    }
}
