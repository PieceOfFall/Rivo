use crate::{
    compile::compile,
    run::{Input, execute},
    runtime::Runtime,
};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project, slash};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Example {
    pub id: String,
    pub project_path: String,
    pub target_file_path: String,
}

#[derive(Default)]
pub(super) struct Batch {
    pub files: Vec<Input>,
    bytes: usize,
}

impl Batch {
    pub fn push(&mut self, input: Input) -> Result<()> {
        self.bytes += input.text.len();
        ensure!(
            self.bytes <= 128 * 1024 * 1024 && self.files.len() < 20_000,
            "Inspection workload exceeds 128 MiB or 20000 inputs"
        );
        self.files.push(input);
        Ok(())
    }
    pub fn add_sources(
        &mut self,
        p: &Project,
        group: usize,
        except: Option<&str>,
        budget: &Budget,
    ) -> Result<()> {
        for entry in p.walk(false) {
            budget.check()?;
            let entry = entry?;
            if !entry.file_type().is_some_and(|t| t.is_file())
                || !matches!(
                    entry.path().extension().and_then(|s| s.to_str()),
                    Some("java" | "kt" | "kts")
                )
            {
                continue;
            }
            let name = slash(entry.path().strip_prefix(p.root())?);
            if Some(name.as_str()) == except {
                continue;
            }
            self.push(Input::load(p, group, &name, None, except.is_none())?)?;
        }
        Ok(())
    }
    pub fn target(
        &mut self,
        project: &Project,
        input: Input,
        siblings: bool,
        budget: &Budget,
    ) -> Result<()> {
        if siblings {
            self.add_sources(project, input.group, Some(&input.path), budget)?;
        }
        self.push(input)
    }
}

pub async fn project(p: &Project, code: &str, budget: &Budget) -> Result<Value> {
    let runtime = Runtime::prepare(budget).await?;
    let program = compile(&runtime, code, budget).await?;
    if program.classes.is_none() {
        return Ok(json!({"compilation":program.status}));
    }
    let p = p.clone();
    let timer = budget.clone();
    let batch = tokio::task::spawn_blocking(move || -> Result<Batch> {
        let mut batch = Batch::default();
        batch.add_sources(&p, 0, None, &timer)?;
        Ok(batch)
    })
    .await??;
    let reports = execute(&runtime, &program, &batch.files, budget).await?;
    let problems = reports.into_iter().map(|p| p.data).collect::<Vec<_>>();
    Ok(json!({"compilation":program.status,"filesAnalyzed":batch.files.len(),"problems":problems}))
}

pub async fn examples(
    p: &Project,
    code: &str,
    examples: Vec<Example>,
    budget: &Budget,
) -> Result<Value> {
    ensure!(
        !examples.is_empty() && examples.len() <= 256,
        "Expected 1..256 inspection examples"
    );
    let siblings =
        code.contains("findPsiFileByRelativeToProjectPath") || code.contains("globalInspection");
    let p = p.clone();
    let timer = budget.clone();
    let (batch, mut results) = tokio::task::spawn_blocking(move || -> Result<_> {
        let mut batch = Batch::default();
        let mut results = vec![];
        let mut ids = HashSet::new();
        for (group, case) in examples.into_iter().enumerate() {
            timer.check()?;
            ensure!(
                !case.id.trim().is_empty() && ids.insert(case.id.clone()),
                "Expected distinct, nonempty example ids"
            );
            let project = p.subproject(&case.project_path)?;
            let target = Input::load(&project, group, &case.target_file_path, None, true)?;
            results.push(json!({"id":case.id,"targetFilePath":target.path,"problems":[]}));
            batch.target(&project, target, siblings, &timer)?;
        }
        Ok((batch, results))
    })
    .await??;
    let runtime = Runtime::prepare(budget).await?;
    let program = compile(&runtime, code, budget).await?;
    if program.classes.is_none() {
        return Ok(json!({"compilation":program.status}));
    }
    for problem in execute(&runtime, &program, &batch.files, budget).await? {
        results[problem.group]["problems"]
            .as_array_mut()
            .unwrap()
            .push(problem.data);
    }
    Ok(json!({"compilation":program.status,"results":results}))
}
