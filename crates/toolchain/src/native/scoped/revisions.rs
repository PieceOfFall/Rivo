//! Only successful, complete source sets get a reusable revision. A
//! dependency's revision propagates even across unchanged caller sources,
//! including inlined Java constants. The hash includes the compiler choice.
use super::{BTreeMap, Budget, Context, Group, Project, ProjectModel, Result, SourceSet};
use crate::jdk;
use std::path::Path;

#[derive(Default)]
pub(super) struct Revisions(BTreeMap<SourceSet, blake3::Hasher>);

pub(super) fn add(hash: &mut blake3::Hasher, value: &[u8]) {
    hash.update(&value.len().to_le_bytes());
    hash.update(value);
}

impl Revisions {
    pub fn source(&mut self, set: &SourceSet, file: &Path, bytes: &[u8]) {
        let state = self.0.entry(set.clone()).or_default();
        add(state, file.as_os_str().as_encoded_bytes());
        state.update(blake3::hash(bytes).as_bytes());
    }

    pub fn finish(
        mut self,
        p: &Project,
        model: &ProjectModel,
        ordered: &mut [Group],
        budget: &Budget,
    ) -> Result<String> {
        let home = jdk::project_home()?;
        let mut seed = blake3::Hasher::new();
        seed.update(b"idea-source-set-v2");
        add(&mut seed, home.as_os_str().as_encoded_bytes());
        seed.update(&jdk::major(&home).unwrap_or(0).to_le_bytes());
        let mut workspace = seed.clone();
        let mut done = BTreeMap::new();
        let mut binaries = super::binaries::Binaries::new(p);
        for group in ordered {
            budget.check()?;
            let module = model.by_name(&group.set.module)?;
            let mut hash = seed.clone();
            add(&mut hash, module.name.as_bytes());
            hash.update(&[u8::from(group.set.tests)]);
            add(
                &mut hash,
                module
                    .java_version
                    .as_deref()
                    .unwrap_or_default()
                    .as_bytes(),
            );
            let descriptor = p
                .snapshot(&module.build_file)?
                .context("IDEA module descriptor disappeared")?;
            add(&mut hash, descriptor.as_bytes());
            if !group.inputs.kotlin.is_empty() {
                add(&mut hash, jdk::tools_home()?.as_os_str().as_encoded_bytes());
            }
            for path in &group.inputs.classpath {
                add(&mut hash, path.as_os_str().as_encoded_bytes());
                hash.update(binaries.identify(path, budget)?.as_bytes());
            }
            hash.update(
                self.0
                    .remove(&group.set)
                    .unwrap_or_default()
                    .finalize()
                    .as_bytes(),
            );
            for dep in &group.dependencies {
                let revision: &blake3::Hash =
                    done.get(dep).context("IDEA dependency was not scheduled")?;
                hash.update(revision.as_bytes());
            }
            let revision = hash.finalize();
            group.inputs.fingerprint = revision.to_hex().to_string();
            done.insert(group.set.clone(), revision);
            workspace.update(revision.as_bytes());
        }
        Ok(workspace.finalize().to_hex().to_string())
    }
}
