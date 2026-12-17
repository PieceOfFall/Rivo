//! PSI is created on demand, using the opaque staged slot. The script never
//! supplies a path to open. Each example gets its own exact, relative-name map.
use super::super::{
    compiler::Project,
    psi::{self, Element, Key, PsiFile},
};
use crate::run::Entry;
use anyhow::{Context, Result, ensure};
use jni::{
    Env, bind_java_type,
    objects::{Global, Weak},
};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    sync::Mutex,
};

bind_java_type! {
    Index => java.lang.Integer,
    methods { static fn value_of(value: jint) -> Index, fn int_value() -> jint }
}

#[derive(Default)]
pub(super) struct Group {
    paths: HashMap<String, usize>,
    pub targets: Vec<usize>,
}

pub(super) struct Inputs {
    project: Global<Project<'static>>,
    key: Global<Key<'static>>,
    entries: Vec<Entry>,
    pub groups: BTreeMap<i32, Group>,
    loaded: Mutex<HashMap<usize, Weak<PsiFile<'static>>>>,
}

impl Inputs {
    pub fn load(env: &mut Env, project: &Project) -> Result<Self> {
        let entries: Vec<Entry> = serde_json::from_slice(&fs::read("inputs.json")?)?;
        ensure!(entries.len() <= 20_000, "Too many inspection inputs");
        let mut groups = BTreeMap::<i32, Group>::new();
        for (index, entry) in entries.iter().enumerate() {
            let group = groups.entry(entry.group.try_into()?).or_default();
            ensure!(
                group.paths.insert(entry.path.clone(), index).is_none(),
                "Duplicate inspection input"
            );
            if entry.target {
                group.targets.push(index);
            }
        }
        let name = env.new_string("rivo.input")?;
        let key = Key::create(env, &name)?;
        Ok(Self {
            project: env.new_global_ref(project)?,
            key: env.new_global_ref(&key)?,
            entries,
            groups,
            loaded: Mutex::default(),
        })
    }

    pub fn parse<'l>(&self, env: &mut Env<'l>, index: usize) -> Result<PsiFile<'l>> {
        if let Some(weak) = self.loaded.lock().unwrap().get(&index)
            && let Some(parsed) = weak.upgrade_local(env)?
        {
            return Ok(parsed);
        }
        let entry = self.entries.get(index).context("Unknown source file")?;
        let source = fs::read_to_string(format!("source-{index}"))?;
        ensure!(
            source.len() <= rivo_core::MAX_FILE_BYTES as usize,
            "Inspection input too large"
        );
        let name = entry.path.rsplit('/').next().context("Missing filename")?;
        let parsed = psi::parse(env, &self.project, name, &source)?;
        let id = Index::value_of(env, index.try_into()?)?;
        parsed.put_user_data(env, &*self.key, &id)?;
        let weak = env.new_weak_ref(&parsed)?;
        self.loaded.lock().unwrap().insert(index, weak);
        Ok(parsed)
    }

    pub fn lookup<'l>(&self, env: &mut Env<'l>, group: i32, path: &str) -> Result<PsiFile<'l>> {
        match self.groups.get(&group).and_then(|g| g.paths.get(path)) {
            Some(&index) => self.parse(env, index),
            None => Ok(PsiFile::default()),
        }
    }

    pub fn index(&self, env: &mut Env, group: i32, element: &Element) -> Result<usize> {
        let file = element.get_containing_file(env)?;
        let id = file.get_user_data(env, &*self.key)?;
        ensure!(!id.is_null(), "The problem must refer to an input file");
        let index: usize = env.cast_local::<Index>(id)?.int_value(env)?.try_into()?;
        let entry = self
            .entries
            .get(index)
            .context("Unknown inspection target")?;
        ensure!(
            entry.group == usize::try_from(group)?,
            "Problem belongs to another inspection example"
        );
        Ok(index)
    }
}
