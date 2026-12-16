//! Direct, processor-free IDEA, Maven and Gradle builds. Keep the source path as narrow
//! as the binary classpath. Compile selected prerequisites before dependents.
mod binaries;
mod plan;
mod revisions;
use super::{Inputs, compile_units, merge_outputs};
use crate::{BuildRequest, Report, commands, gradle, maven, output_dir, paths::SourceSet};
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use rivo_project::{ProjectModel, maven::Classpath};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

struct Group {
    set: SourceSet,
    dependencies: Vec<SourceSet>,
    inputs: Inputs,
}

pub(crate) async fn compile(
    p: &Project,
    model: &ProjectModel,
    req: &BuildRequest,
    focus: Option<SourceSet>,
    budget: &Budget,
) -> Result<Report> {
    let imported = if model.system == rivo_project::BuildSystem::Gradle {
        Some(gradle::for_compile(p, budget).await?)
    } else {
        None
    };
    let system = if imported.is_some() {
        "gradle"
    } else {
        "maven"
    };
    let workspace = focus.is_none();
    let args = (p.clone(), model.clone(), req.clone(), budget.clone());
    let (groups, stamp) = tokio::task::spawn_blocking(move || {
        plan::groups(args.0, args.1, args.2, imported, focus, args.3)
    })
    .await??;
    let target = output_dir(p)?;
    let idea = crate::idea::isolated(model);
    let full = idea && req.files_to_rebuild.is_empty();
    if full
        && workspace
        && !req.rebuild
        && fs::read_to_string(target.join(".rivo-compiled"))
            .as_deref()
            .ok()
            == Some(stamp.as_str())
    {
        budget.check()?;
        return Ok(Report {
            is_success: true,
            problems: vec![],
            timed_out: false,
        });
    }
    let base = target.parent().context("Missing JVM build directory")?;
    fs::create_dir_all(base)?;
    let work = tempfile::Builder::new()
        .prefix("selected-files-")
        .tempdir_in(base)?;
    let mut done = BTreeMap::<SourceSet, PathBuf>::new();
    let mut problems = Vec::new();
    for (n, mut group) in groups.into_iter().enumerate() {
        budget.check()?;
        if full && !req.rebuild {
            let prev = target.join(crate::idea::relative(&group.set));
            if fs::read_to_string(prev.join(".rivo-compiled"))
                .as_deref()
                .ok()
                == Some(group.inputs.fingerprint.as_str())
            {
                done.insert(group.set, prev);
                continue;
            }
        }
        let stage = work.path().join(n.to_string());
        fs::create_dir(&stage)?;
        let dependencies = group
            .dependencies
            .iter()
            .filter_map(|set| done.get(set))
            .cloned();
        group.inputs.classpath.splice(0..0, dependencies);
        if idea && group.inputs.sources.is_empty() {
            // An empty JVM path component would refer to the working directory.
            group.inputs.sources.push(stage.clone());
        }
        let report = compile_units(p, model, &group.inputs, work.path(), &stage, budget).await?;
        problems.extend(report.problems);
        if !report.is_success {
            return Ok(Report {
                is_success: false,
                problems,
                timed_out: report.timed_out,
            });
        }
        if full {
            fs::write(stage.join(".rivo-compiled"), group.inputs.fingerprint)?;
        }
        done.insert(group.set, stage);
    }
    budget.check()?;
    if idea {
        super::publish::modules(
            work.path(),
            &target,
            done,
            if !full {
                super::publish::Mode::Selected
            } else if workspace {
                super::publish::Mode::Workspace(&stamp)
            } else {
                super::publish::Mode::Launch
            },
            budget,
        )?;
        return Ok(Report {
            is_success: true,
            problems,
            timed_out: false,
        });
    }
    // Publish only after every group has compiled. A complete build
    // or launch always uses the build system's own output directories.
    for (set, stage) in done {
        let output = if model.modules.len() == 1 && !set.tests {
            target.clone()
        } else {
            let id = blake3::hash(set.module.as_bytes()).to_hex();
            base.join(system)
                .join(id.as_str())
                .join(if set.tests { "test" } else { "main" })
        };
        merge_outputs(&stage, &output, budget)?;
    }
    Ok(Report {
        is_success: true,
        problems,
        timed_out: false,
    })
}
