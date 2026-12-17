use anyhow::{Context, Result};
use jni::{
    Env, bind_java_type,
    objects::{JSet, JString},
};

bind_java_type! {
    Parts => com.intellij.mcpserver.toolsets.general.CallableSignatureParts,
    methods { fn describe { name = "toString", sig = () -> JString } }
}

bind_java_type! {
    Calls => com.intellij.mcpserver.toolsets.general.CallHierarchyAnalysisSupportKt,
    type_map { Parts => com.intellij.mcpserver.toolsets.general.CallableSignatureParts },
    methods {
        static fn single_line(query: JString) -> JString,
        static fn remove_value_parameters(query: JString) -> JString,
        static fn qualified_name_lookup_variants(query: JString) -> JSet,
        static fn member_separator_variants(query: JString) -> JSet,
        static fn comparable_name_variants(query: JString, qualified: jboolean) -> JSet,
        static fn parse_callable_signature(query: JString) -> Parts,
        static fn short_qualified_signature(query: JString) -> JString,
        static fn value_parameters(query: JString, name: JString) -> JString,
        static fn ambiguity_display(name: JString, query: JString) -> JString,
    }
}

fn show(value: JString, env: &Env) -> Result<String> {
    Ok(if value.is_null() {
        "-".into()
    } else {
        value.try_to_string(env)?
    })
}

fn variants(values: JSet, env: &mut Env) -> Result<String> {
    let it = values.iterator(env)?;
    let mut strings = vec![];
    while let Some(s) = it.next(env)? {
        strings.push(env.cast_local::<JString>(s)?.try_to_string(env)?);
    }
    Ok(strings.join("|"))
}

pub fn probe(env: &mut Env, row: &str) -> Result<String> {
    let (query, name) = row.split_once('\t').context("Expected query and name")?;
    let q = env.new_string(query)?;
    let name = env.new_string(name)?;
    let parts = Calls::parse_callable_signature(env, &q)?;
    Ok([
        show(Calls::single_line(env, &q)?, env)?,
        show(Calls::remove_value_parameters(env, &q)?, env)?,
        variants(Calls::qualified_name_lookup_variants(env, &q)?, env)?,
        variants(Calls::member_separator_variants(env, &q)?, env)?,
        variants(Calls::comparable_name_variants(env, &q, true)?, env)?,
        variants(Calls::comparable_name_variants(env, &q, false)?, env)?,
        if parts.is_null() {
            "-".into()
        } else {
            show(parts.describe(env)?, env)?
        },
        show(Calls::short_qualified_signature(env, &q)?, env)?,
        show(Calls::value_parameters(env, &q, &name)?, env)?,
        show(Calls::ambiguity_display(env, &name, &q)?, env)?,
    ]
    .join("\t"))
}
