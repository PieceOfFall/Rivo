use super::{Flow, Node, Path, children};
use anyhow::Result;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Label,
    Loop,
    Switch,
    SwitchValue,
}

#[derive(Clone)]
pub(super) struct Target<'s> {
    label: Option<&'s str>,
    kind: Kind,
    pub(super) breaks: Path,
    pub(super) continues: Path,
}

impl<'s> Flow<'s> {
    pub(super) fn enter(&mut self, kind: Kind, label: Option<&'s str>) {
        self.targets.push(Target {
            kind,
            label,
            breaks: Path::default(),
            continues: Path::default(),
        });
    }

    pub(super) fn labeled(&mut self, node: Node<'_>, depth: usize) -> Result<()> {
        let mut parts = children(node);
        let (Some(name), Some(body)) = (parts.next(), parts.next()) else {
            return Ok(());
        };
        let label = self.raw(name);
        if matches!(
            body.kind(),
            "for_statement" | "enhanced_for_statement" | "while_statement" | "do_statement"
        ) {
            return self.loop_body(body, Some(label), depth + 1);
        }
        self.enter(Kind::Label, Some(label));
        self.statement(body, depth + 1)?;
        let target = self.targets.pop().unwrap();
        self.path.merge(&target.breaks);
        Ok(())
    }

    pub(super) fn yield_value(&mut self) {
        if let Some(target) = self
            .targets
            .iter_mut()
            .rev()
            .find(|t| t.kind == Kind::SwitchValue)
        {
            target.breaks.merge(&std::mem::take(&mut self.path));
        }
    }

    pub(super) fn jump(&mut self, node: Node<'_>) {
        let continuing = node.kind() == "continue_statement";
        let name = children(node).find(|n| n.kind() == "identifier");
        let label = name.map(|n| self.raw(n));
        let target = self.targets.iter_mut().rev().find(|t| {
            if label.is_some() {
                return t.label == label;
            }
            t.kind == Kind::Loop || (!continuing && t.kind == Kind::Switch)
        });
        match target {
            None if let (Some(name), Some(label)) = (name, label) => {
                self.issue(name.start_byte(), format!("Undefined label: '{label}'"));
            }
            None => self.issue(
                node.start_byte(),
                if continuing {
                    "'continue' statement outside of loop"
                } else {
                    "'break' outside of switch or loop"
                },
            ),
            Some(t) if continuing && t.kind != Kind::Loop => {
                self.issue(
                    node.start_byte(),
                    format!(
                        "'continue' target must be a loop label: '{}'",
                        label.unwrap()
                    ),
                );
            }
            Some(t) => {
                let path = std::mem::take(&mut self.path);
                if continuing {
                    t.continues.merge(&path);
                } else {
                    t.breaks.merge(&path);
                }
            }
        }
    }
}
