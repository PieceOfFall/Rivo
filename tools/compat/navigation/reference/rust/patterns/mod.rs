mod view;
use anyhow::{Context, Result, bail, ensure};
use jni::{Env, bind_java_type, objects::JString};
use view::{Fixture, Model, View};

bind_java_type! {
    Symbols => com.intellij.mcpserver.toolsets.general.SearchSymbolSupportKt,
    type_map { Model => com.intellij.ide.util.gotoByName.ChooseByNameModel },
    methods { static fn compute_choose_by_name_local_pattern(model: Model, raw: JString) -> JString }
}
bind_java_type! {
    Provider => com.intellij.ide.util.gotoByName.DefaultChooseByNameItemProvider,
    type_map { View => com.intellij.ide.util.gotoByName.ChooseByNameViewModel },
    methods {
        static fn build_name_pattern(view: View, raw: JString) -> JString,
        static fn convert_to_matching_pattern(view: View, raw: JString) -> JString,
        static fn build_full_pattern(view: View, raw: JString) -> JString,
        static fn normalize_exact_match_pattern(seps: JString[], raw: JString) -> JString,
        static fn is_exact_qualified_match(pattern: JString, name: JString) -> jboolean,
    }
}

fn show(s: &JString, env: &Env) -> Result<String> {
    Ok(if s.is_null() {
        "-".into()
    } else {
        s.try_to_string(env)?.replace('\0', "\\0")
    })
}

pub fn run(env: &mut Env) -> Result<()> {
    let classes = Fixture::new(env, &['$', '.'])?;
    let symbols = Fixture::new(env, &['#', '$', '.'])?;
    super::rows(env, |env, row| {
        let (kind, rest) = row.split_once('\t').context("Missing model")?;
        let (pattern, name) = rest.split_once('\t').context("Expected pattern and name")?;
        let f = match kind {
            "class" => &classes,
            "symbol" => &symbols,
            _ => bail!("Unknown model {kind}"),
        };
        let pattern = env.new_string(pattern)?;
        let short = Symbols::compute_choose_by_name_local_pattern(env, &f.model, &pattern)?;
        let local = Provider::build_name_pattern(env, &f.view, &pattern)?;
        ensure!(
            short.try_to_string(env)? == local.try_to_string(env)?,
            "Local pattern helpers disagree"
        );
        let exact = Provider::normalize_exact_match_pattern(env, &f.separators, &pattern)?;
        let name = env.new_string(name.replace(f.delimiters, "\0"))?;
        let suffix = !exact.is_null() && Provider::is_exact_qualified_match(env, &exact, &name)?;
        Ok([
            short.try_to_string(env)?,
            Provider::convert_to_matching_pattern(env, &f.view, &short)?.try_to_string(env)?,
            Provider::convert_to_matching_pattern(env, &f.view, &pattern)?.try_to_string(env)?,
            show(&Provider::build_full_pattern(env, &f.view, &pattern)?, env)?,
            show(&exact, env)?,
            suffix.to_string(),
        ]
        .join("\t"))
    })
}
