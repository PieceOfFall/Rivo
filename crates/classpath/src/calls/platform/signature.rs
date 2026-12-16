//! Relate a parsed SDK declaration to a JVM method without conflating
//! overloaded members. Binary names stay internal to the graph.
use super::graph::{Graph, Method};
use rivo_java::{Resolver, Snapshot, SymbolId, display_call_type};
use rivo_java_se::{descriptor, generics};

fn erased(descriptor: &str) -> Option<Vec<String>> {
    let mut rest = descriptor::parameters(descriptor)?;
    let mut types = Vec::new();
    while !rest.is_empty() {
        let ty = descriptor::decode(descriptor::take_type(&mut rest)?)?;
        types.push(display_call_type(&ty));
    }
    Some(types)
}

impl Graph {
    pub(super) fn owner_id(&self, mut name: String) -> Option<u32> {
        name = name.replace('.', "/");
        loop {
            if let Some(id) = self.id(&name)
                && self.class(id).is_some()
            {
                return Some(id);
            }
            let i = name.rfind('/')?;
            name.replace_range(i..i + 1, "$");
        }
    }

    /// A named local class has no qualified source name. Match its
    /// EnclosingMethod host and InnerClasses name only if both are unique.
    pub(super) fn class_key(&self, db: &Snapshot, class: SymbolId) -> Option<u32> {
        let unit = db.unit(class.file);
        if !unit.is_local_type(class.local) {
            return self.owner_id(db.fqn(class));
        }
        let host = db.owner_type(class)?;
        let name = &db.symbol(class).name;
        if db.named(name).iter().any(|&other| {
            other != class
                && other.file == class.file
                && unit.is_local_type(other.local)
                && db.owner_type(other) == Some(host)
        }) {
            return None;
        }
        let enclosing = self.owner_id(db.fqn(host))?;
        let simple = self.id(name)?;
        let mut matches = self
            .local_classes
            .iter()
            .filter_map(|(&key, &pair)| (pair == (enclosing, simple)).then_some(key));
        let owner = matches.next()?;
        matches.next().is_none().then_some(owner)
    }

    pub(super) fn key(&self, db: &Snapshot, id: SymbolId) -> Option<u32> {
        let symbol = db.symbol(id);
        let owner = self.class_key(db, db.owner_type(id)?)?;
        let name = self.id(&symbol.name)?;
        let candidates: Vec<_> = self
            .declared(owner, name)
            .iter()
            .copied()
            .filter(|&key| {
                let m = self.methods[key as usize];
                descriptor::arity(self.text(m.descriptor)) == Some(symbol.params.len())
            })
            .collect();
        match candidates.as_slice() {
            [] => None,
            &[key] => Some(key),
            _ => {
                let signature = db.call_signature(id);
                let parameters = Resolver::new(db)
                    .erased_parameters(id)
                    .iter()
                    .map(|p| display_call_type(p))
                    .collect::<Vec<_>>();
                let mut filtered = candidates.into_iter().filter(|&key| {
                    let m = self.methods[key as usize];
                    self.signature(m).as_ref() == Some(&signature)
                        || erased(self.text(m.descriptor)).as_ref() == Some(&parameters)
                });
                let key = filtered.next()?;
                filtered.next().is_none().then_some(key)
            }
        }
    }

    pub(super) fn caller_key(&self, db: &Snapshot, id: SymbolId, signature: &str) -> Option<u32> {
        match db.symbol(id).kind {
            rivo_syntax::Kind::Method => self.key(db, id),
            rivo_syntax::Kind::Constructor => {
                // Source constructors lack the synthetic enclosing instance
                // and enum parameters present in a JVM descriptor.
                let owner = self.class_key(db, db.owner_type(id)?)?;
                let mut candidates = self
                    .declared(owner, self.id("<init>")?)
                    .iter()
                    .copied()
                    .filter(|&key| {
                        let member = self.methods[key as usize];
                        self.signature(member).as_deref() == Some(signature)
                    });
                let key = candidates.next()?;
                candidates.next().is_none().then_some(key)
            }
            _ => None,
        }
    }

    pub(super) fn anonymous(&self, owner: u32) -> bool {
        self.text(owner)
            .rsplit_once('$')
            .is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    }

    /// When collapsing anonymous implementations into one row, keep
    /// navigation close to the selected API if its host shares the base.
    pub(super) fn related_host(&self, owner: u32) -> bool {
        if !self.anonymous(owner) {
            return false;
        }
        let Some((host, _)) = self.text(owner).split_once('$') else {
            return false;
        };
        let Some(host) = self.id(host) else {
            return false;
        };
        let Some(class) = self.class(owner) else {
            return false;
        };
        let Some(&base) = class
            .parents
            .iter()
            .find(|&&p| self.text(p) != "java/lang/Object")
        else {
            return false;
        };
        let mut queue = vec![host];
        let mut i = 0;
        while let Some(&next) = queue.get(i) {
            if next == base {
                return true;
            }
            if let Some(ty) = self.class(next) {
                for &parent in &ty.parents {
                    if queue.len() == 64 {
                        break;
                    }
                    if !queue.contains(&parent) {
                        queue.push(parent);
                    }
                }
            }
            i += 1;
        }
        false
    }

    pub(super) fn owner_name(&self, owner: u32) -> Option<String> {
        if let Some(&(_, name)) = self.local_classes.get(&owner) {
            return Some(self.text(name).to_owned());
        }
        if self.anonymous(owner) {
            let class = self.class(owner)?;
            let parent = class
                .parents
                .iter()
                .map(|&p| self.text(p))
                .find(|&p| p != "java/lang/Object")
                .unwrap_or("java/lang/Object");
            Some(format!("anonymous {}", parent.rsplit(['/', '$']).next()?))
        } else {
            Some(self.text(owner).replace(['/', '$'], "."))
        }
    }

    pub(super) fn signature(&self, m: Method) -> Option<String> {
        let owner = self.owner_name(m.owner)?;
        let name = self.text(m.name);
        let head = match name {
            "<clinit>" => return Some(owner),
            "<init>" => owner,
            _ => format!("{owner}.{name}"),
        };
        let mut params = if let Some(sig) = generics::parse_method(self.text(m.signature)) {
            sig.inputs
                .iter()
                .map(|t| display_call_type(&t.to_string()))
                .collect()
        } else {
            erased(self.text(m.descriptor))?
        };
        // Signature omits the enclosing instance and enum identity. An
        // erased constructor descriptor, on the other hand, carries both.
        if name == "<init>"
            && m.signature == m.descriptor
            && let Some(class) = self.class(m.owner)
        {
            if class.inner
                && let Some((parent, _)) = self.text(m.owner).rsplit_once('$')
                && self.text(m.descriptor).starts_with(&format!("(L{parent};"))
                && !params.is_empty()
            {
                params.remove(0);
            } else if class.flags & 0x4000 != 0
                && self.text(m.descriptor).starts_with("(Ljava/lang/String;I")
                && params.len() >= 2
            {
                params.drain(..2);
            }
        }
        if m.flags & 0x0080 != 0
            && let Some(last) = params.last_mut()
            && let Some(base) = last.strip_suffix("[]")
        {
            *last = format!("{base}...");
        }
        let display = rivo_java::display_call_parameters(params.into_iter(), true);
        Some(format!("{head}({display})"))
    }
}
