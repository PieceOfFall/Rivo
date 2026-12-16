//! Attribute calls in synthetic lambda bodies to the unique source method
//! or initializer that constructs that lambda, including nested lambdas.
use super::super::graph::Graph;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Lambdas {
    creators: HashMap<(u32, u32), Option<u32>>,
}

impl Lambdas {
    pub fn link(&mut self, name: u32, descriptor: u32, creator: u32) {
        let prev = self
            .creators
            .entry((name, descriptor))
            .or_insert(Some(creator));
        if *prev != Some(creator) {
            *prev = None;
        }
    }

    pub fn finish(self, graph: &mut Graph, calls: usize, lookups: usize) {
        if self.creators.is_empty() {
            return;
        }
        let source = |caller: &mut u32| {
            let mut key = *caller;
            for _ in 0..32 {
                let m = graph.methods[key as usize];
                if m.flags & 0x1000 == 0 {
                    *caller = key;
                    break;
                }
                let Some(Some(next)) = self.creators.get(&(m.name, m.descriptor)) else {
                    break;
                };
                key = *next;
            }
        };
        for call in &mut graph.calls[calls..] {
            source(&mut call.caller);
        }
        for site in &mut graph.lookups[lookups..] {
            source(&mut site.caller);
        }
    }
}
