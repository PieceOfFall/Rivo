use super::*;
use crate::native::selection;

pub(super) fn groups(
    project: Project,
    model: ProjectModel,
    request: BuildRequest,
    imported: Option<gradle::Model>,
    focus: Option<SourceSet>,
    budget: Budget,
) -> Result<(Vec<Group>, String)> {
    let partial = !request.files_to_rebuild.is_empty();
    let is_idea = crate::idea::isolated(&model);
    let mut batches = BTreeMap::<SourceSet, Inputs>::new();
    let mut revisions = revisions::Revisions::default();
    if is_idea && !partial {
        for set in crate::idea::build_sets(&model, focus.as_ref(), &budget)? {
            batches.insert(set, Inputs::default());
        }
    }
    let mut size = 0;
    let mut seen = BTreeSet::new();
    for path in selection::files(&project, &request, &budget)? {
        budget.check()?;
        let file = project.root().join(&path);
        let set = if let Some(gradle) = &imported {
            let (owner, tests) = gradle.source_set(&file)?;
            SourceSet {
                module: owner.key().to_owned(),
                tests,
            }
        } else if is_idea {
            let owner = model.module_for(&path);
            let Some((m, tests)) = owner.and_then(|m| m.idea_source_set(&path).map(|t| (m, t)))
            else {
                ensure!(
                    !partial,
                    "Selected file is excluded or lacks a unique IDEA source root: {}",
                    path.display()
                );
                continue;
            };
            let set = SourceSet {
                module: m.name.clone(),
                tests,
            };
            if !partial && !batches.contains_key(&set) {
                continue;
            }
            set
        } else {
            let owner = model
                .module_for(&path)
                .context("File is outside the Maven reactor")?;
            SourceSet {
                module: owner.name.clone(),
                tests: owner.is_test_path(&path),
            }
        };
        if !seen.insert(file.clone()) {
            continue;
        }
        let bytes = project.bytes(&path, rivo_core::MAX_FILE_BYTES)?;
        size += bytes.len();
        ensure!(
            size <= 384 * 1024 * 1024,
            "Compilation unit exceeds 384 MiB"
        );
        if is_idea && !partial {
            revisions.source(&set, &path, &bytes);
        }
        let input = batches.entry(set).or_default();
        if file.extension().is_some_and(|f| f == "kt") {
            input.kotlin.push(file);
        } else {
            input.java.push(file);
        }
    }
    ensure!(
        !seen.is_empty() && batches.len() <= if is_idea { 1024 } else { 128 },
        "No compilable sources or too many source sets"
    );
    let mut tasks = BTreeMap::new();
    for (set, mut inputs) in batches {
        let scope = if set.tests {
            Classpath::Test
        } else {
            Classpath::Compile
        };
        let paths = if crate::idea::isolated(&model) {
            crate::idea::compile_paths(&project, &model, &set, partial, &budget)?
        } else if let Some(gradle) = &imported {
            let module = gradle.named(&set.module)?;
            inputs.target = if set.tests {
                module.test_release.or(module.release)
            } else {
                module.release
            };
            gradle.compile_paths(&set, &budget)?
        } else {
            maven::paths(&project, &model, &set.module, scope, &budget)?
        };
        inputs.classpath = paths.entries;
        inputs.sources = paths.sources;
        if !inputs.kotlin.is_empty()
            && !inputs.classpath.iter().any(|p| {
                p.file_name()
                    .is_some_and(|s| s.to_string_lossy().starts_with("kotlin-stdlib-"))
            })
        {
            inputs.classpath.extend(commands::kotlin_libs());
        }
        let dependencies = paths.sets.into_iter().filter(|s| *s != set).collect();
        tasks.insert(
            set.clone(),
            Group {
                set,
                dependencies,
                inputs,
            },
        );
    }
    let mut ordered = Vec::new();
    while !tasks.is_empty() {
        budget.check()?;
        let key = tasks
            .values()
            .find(|group| !group.dependencies.iter().any(|s| tasks.contains_key(s)))
            .context("Cyclic dependency between selected source sets")?
            .set
            .clone();
        ordered.push(tasks.remove(&key).unwrap());
    }
    let stamp = if is_idea && !partial {
        revisions.finish(&project, &model, &mut ordered, &budget)?
    } else {
        String::new()
    };
    Ok((ordered, stamp))
}
