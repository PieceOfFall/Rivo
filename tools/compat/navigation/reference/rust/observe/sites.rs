//! Only instructions attested by verify.py for this IDE build may be observed.
use anyhow::{Context, Result, bail, ensure};
use rivo_jdwp::{Class, Connection, Kind, Location, Modifier, Policy};
use std::collections::{BTreeMap, HashMap, HashSet};

const INVENTORY: &str = include_str!("../../branches.tsv");

pub struct Sites {
    owners: BTreeMap<&'static str, Vec<Hook>>,
    installed: HashSet<u64>,
    requests: HashMap<u32, &'static str>,
}

struct Hook {
    method: &'static str,
    offsets: &'static [u64],
}

fn offsets(mode: &str, method: &str) -> &'static [u64] {
    match (mode, method) {
        ("keys", "lambda$processContributorNames$0") => &[10],
        ("navigation", "processByNames") => &[125],
        ("navigation", "processContributorNames") => &[66],
        ("navigation", "invokeSuspend$lambda$2$0$0") => &[81, 83],
        ("navigation", "invokeSuspend$lambda$0") => &[31],
        ("owner", "namedDescendants") => &[59, 93, 154],
        ("navigation", "namedDescendants") => &[93, 154],
        ("navigation", "resolveTargetPsiElements$addCandidates") => &[0],
        ("navigation", "resolveTargetSymbol") => &[366, 385, 625],
        ("navigation", "addUsage") => &[73],
        ("navigation", "areClassesRelated") => &[27, 73, 78],
        ("navigation", "process") => &[423],
        ("navigation", "processImplicitConstructorCall") => &[140],
        ("navigation", "compareTo") => &[77, 99, 106],
        _ => &[],
    }
}

impl Sites {
    pub fn register(vm: &mut Connection, mode: &str) -> Result<Self> {
        let count = match mode {
            "navigation" => 10,
            "keys" | "owner" => 1,
            _ => bail!("Unknown observation mode"),
        };
        let mut owners: BTreeMap<&str, Vec<Hook>> = BTreeMap::new();
        for row in INVENTORY.lines() {
            let mut fields = row.split('\t');
            let owner = fields.next().context("Missing class")?;
            let method = fields.next().context("Missing method")?;
            let verified = fields.next().context("Missing instructions")?;
            let offsets = offsets(mode, method);
            if offsets.is_empty() {
                continue;
            }
            for bci in offsets {
                let prefix = format!("{bci}=");
                ensure!(
                    verified.split_whitespace().any(|s| s.starts_with(&prefix)),
                    "Missing pinned instruction for {owner}.{method}+{bci}"
                );
            }
            owners
                .entry(owner)
                .or_default()
                .push(Hook { method, offsets });
        }
        ensure!(owners.len() == count, "Reference class inventory changed");
        let mut sites = Sites {
            owners,
            installed: HashSet::new(),
            requests: HashMap::new(),
        };
        // Subscribe first so a class prepared during the query cannot be missed.
        for name in sites.owners.keys().copied().collect::<Vec<_>>() {
            vm.request_event(
                Kind::ClassPrepare,
                Policy::Thread,
                &[Modifier::ClassMatch(name)],
            )?;
            let signature = format!("L{};", name.replace('.', "/"));
            for class in vm.classes_by_signature(&signature)? {
                if class.prepared() {
                    sites.install(vm, &class)?;
                }
            }
        }
        Ok(sites)
    }

    pub fn install(&mut self, vm: &mut Connection, class: &Class) -> Result<()> {
        if !self.installed.insert(class.id) {
            return Ok(());
        }
        let name = super::class_name(&class.signature);
        let hooks = self
            .owners
            .get(name.as_str())
            .context("Unexpected prepared type")?;
        let methods = vm.methods(class.id)?;
        for hook in hooks {
            // Exclude ACC_BRIDGE (the erased compareTo), native and abstract methods.
            let mut matches = methods
                .iter()
                .filter(|m| m.name == hook.method && m.flags & 0x0540 == 0);
            let method = matches
                .next()
                .with_context(|| format!("Missing {name}.{}", hook.method))?;
            ensure!(matches.next().is_none(), "Ambiguous {name}.{}", hook.method);
            for &offset in hook.offsets {
                let loc = Location {
                    type_tag: class.type_tag,
                    class: class.id,
                    method: method.id,
                    offset,
                };
                let id =
                    vm.request_event(Kind::Breakpoint, Policy::Thread, &[Modifier::At(loc)])?;
                self.requests.insert(id, hook.method);
            }
        }
        super::emit("installed", &[name])
    }

    pub fn method(&self, request: u32) -> Result<&'static str> {
        self.requests
            .get(&request)
            .copied()
            .context("Unexpected breakpoint")
    }
}
