//! Non-method source members do not necessarily have a JVM declaration.
//! Attribute a reference only with a matching source, line and compatible
//! owner. Line numbers never determine the callee or its applicability.
use super::{Budget, HashMap, HashSet, Result, Session, Snapshot, ensure};
use crate::archive::Location;
use rivo_java::SymbolId;
use rivo_java_se::descriptor;
use rivo_syntax::Kind;

pub(super) struct Origins<'a> {
    session: &'a Session,
    lines: HashMap<(&'a Location, u32), Vec<u32>>,
}

impl<'a> Origins<'a> {
    pub(super) fn new(
        session: &'a Session,
        name: u32,
        missing: &HashSet<u32>,
        budget: &Budget,
    ) -> Result<Self> {
        let graph = &session.data.graph;
        let mut lines = HashMap::<_, Vec<_>>::new();
        let mut total = 0;
        for (i, call) in graph.invoking(name).iter().enumerate() {
            if i % 512 == 0 {
                budget.check()?;
            }
            if call.line() == 0 || !missing.contains(&call.caller) {
                continue;
            }
            let m = graph.methods[call.caller as usize];
            if !matches!(graph.text(m.name), "<init>" | "<clinit>") && !graph.anonymous(m.owner) {
                continue;
            }
            if let Some(location) = session.source(m.owner) {
                let keys = lines.entry((location, u32::from(call.line()))).or_default();
                if keys.len() <= 64 && !keys.contains(&call.caller) {
                    total += 1;
                    ensure!(total <= 262144, "SDK source line limit exceeded");
                    keys.push(call.caller);
                }
            }
        }
        Ok(Self { session, lines })
    }

    pub(super) fn callers(
        &self,
        location: &Location,
        db: &Snapshot,
        owner: SymbolId,
        line: u32,
    ) -> Vec<u32> {
        let Some(candidates) = self.lines.get(&(location, line)).filter(|c| c.len() <= 64) else {
            return vec![];
        };
        let graph = &self.session.data.graph;
        let symbol = db.symbol(owner);
        let class = if symbol.kind.is_type() {
            owner
        } else if let Some(class) = db.owner_type(owner) {
            class
        } else {
            return vec![];
        };
        let anon = db.symbol(class).is_anonymous();
        let key = graph.class_key(db, class);
        let mut keys = vec![];
        for &key_id in candidates {
            let m = graph.methods[key_id as usize];
            let name = graph.text(m.name);
            let fits = match symbol.kind {
                Kind::Method if anon => {
                    graph.anonymous(m.owner)
                        && name == symbol.name
                        && descriptor::arity(graph.text(m.descriptor)) == Some(symbol.params.len())
                }
                Kind::Constructor => Some(m.owner) == key && name == "<init>",
                Kind::Field | Kind::Constant => {
                    let is_static = symbol.has_flag("static") || symbol.kind == Kind::Constant;
                    Some(m.owner) == key && name == if is_static { "<clinit>" } else { "<init>" }
                }
                _ => false,
            };
            if fits {
                keys.push(key_id);
            }
        }
        // The same instance initializer can be emitted in several
        // constructors. Methods and explicit constructors must be unique.
        if symbol.kind.callable() && keys.len() > 1 {
            keys.clear();
        }
        keys
    }
}
