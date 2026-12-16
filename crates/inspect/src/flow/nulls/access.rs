use super::{DATA, Flow, Node, Resolver, Value, bare};

enum Site<'t> {
    Call(Node<'t>),
    Element(Node<'t>),
    Reference,
    Unbox,
}

impl Flow<'_> {
    pub(in crate::flow) fn member_access(&mut self, n: Node<'_>) {
        let Some(receiver) = n.child_by_field_name("object") else {
            return;
        };
        let Some(member) = n
            .child_by_field_name("name")
            .or_else(|| n.child_by_field_name("field"))
        else {
            return;
        };
        if self.slot(receiver).is_none() && self.value(receiver) == Value::Unknown {
            return;
        }
        // Java permits accessing static members via an expression even if
        // the evaluated qualifier is null. Consult the project binding.
        if self.static_member(receiver, member) {
            let underlying = bare(receiver);
            if underlying != receiver
                && underlying.kind() == "identifier"
                && self.value(underlying) == Value::Null
            {
                self.known_null(underlying);
            }
            return;
        }
        let site = if n.kind() == "method_invocation" {
            Site::Call(member)
        } else {
            Site::Reference
        };
        self.consumed(receiver, site);
    }

    fn static_member(&mut self, receiver: Node<'_>, member: Node<'_>) -> bool {
        let Some(c) = self.checks.as_ref() else {
            return false;
        };
        let Some(site) = c.db.reference_at(c.file, member.start_byte() as u32) else {
            return false;
        };
        // A null qualifier is relevant to the inspection. Avoid expanding
        // signatures for every commonplace call on an unknown receiver.
        let at_risk = matches!(self.value(receiver), Value::Null | Value::Nullable);
        if !at_risk {
            let candidates = c.db.named(self.raw(member));
            if candidates.len() > 512
                || !candidates
                    .iter()
                    .any(|&id| c.db.symbol(id).has_flag("static"))
            {
                return false;
            }
        }
        let mut resolver = Resolver::new(c.db);
        if let Some(target) = resolver.definition(site) {
            return c.db.symbol(target.symbol).has_flag("static");
        }
        if !at_risk {
            return false;
        }
        let label = if let Some(api) = resolver.api_method(site, None) {
            if !api.is_static {
                return false;
            }
            format!("{}.{}({})", api.owner, api.name, api.params.join(", "))
        } else if let Some((owner, true)) = resolver.api_field(site, None) {
            format!("{owner}.{}", self.raw(member))
        } else {
            return false;
        };
        self.warn(
            receiver,
            "AccessStaticViaInstance",
            format!("Static member '{label}' accessed via instance reference"),
        );
        true
    }

    pub(in crate::flow) fn require_reference(&mut self, n: Node<'_>) {
        if n.kind() == "identifier" && self.value(n) == Value::Null {
            self.known_null(n);
        }
        self.dereference(n);
    }

    pub(in crate::flow) fn dereference(&mut self, receiver: Node<'_>) {
        self.consumed(receiver, Site::Reference);
    }

    pub(in crate::flow) fn array_access(&mut self, n: Node<'_>) {
        if let Some(a) = n.child_by_field_name("array") {
            self.consumed(a, Site::Element(n));
        }
    }

    pub(super) fn unbox(&mut self, n: Node<'_>) {
        self.consumed(n, Site::Unbox);
    }

    fn consumed(&mut self, receiver: Node<'_>, site: Site<'_>) {
        let value = self.value(receiver);
        if matches!(value, Value::Null | Value::Nullable) && !self.path.facts.impossible {
            let certainty = if value == Value::Null && !matches!(site, Site::Unbox) {
                "will"
            } else {
                "may"
            };
            let receiver = bare(receiver);
            let (anchor, action, subject) = match site {
                Site::Call(name) => (name, "Method invocation", name),
                Site::Element(expr) => (expr, "Array access", expr),
                Site::Reference => (receiver, "Dereference of", receiver),
                Site::Unbox => (receiver, "Unboxing of", receiver),
            };
            if subject.byte_range().len() <= 1024 {
                self.warn(
                    anchor,
                    DATA,
                    format!(
                        "{action} '{}' {certainty} produce 'NullPointerException'",
                        self.raw(subject)
                    ),
                );
            }
        }
        // Code following an actual dereference is reached only when the
        // receiver was non-null. This does not close the language-level path.
        if let Some(i) = self.slot(receiver) {
            self.path.facts.assume(i, Value::NonNull);
        } else if let Some(key) = self.read_key(receiver) {
            self.path.facts.assume_read(key, Value::NonNull);
        }
    }
}
