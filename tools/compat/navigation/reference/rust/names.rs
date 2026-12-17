use anyhow::{Context, Result};
use jni::{Env, bind_java_type};
use std::fmt::Write;

bind_java_type! {
    Mode => com.intellij.util.text.matching.MatchingMode,
    fields { static ignore { name = "IGNORE_CASE", sig = Mode, get = ignore } }
}
bind_java_type! {
    Matcher => com.intellij.psi.codeStyle.MinusculeMatcher,
    methods {
        fn spans { name = "match", sig = (name: JString) -> JList },
        fn matching_degree(name: JString, start: jboolean, spans: JList) -> jint,
    }
}
bind_java_type! {
    Util => com.intellij.psi.codeStyle.NameUtil,
    type_map { Matcher => com.intellij.psi.codeStyle.MinusculeMatcher,
               Mode => com.intellij.util.text.matching.MatchingMode },
    methods { static fn build_matcher(query: JString, mode: Mode) -> Matcher }
}
bind_java_type! {
    Fragment => com.intellij.util.text.matching.MatchedFragment,
    methods { fn get_start_offset() -> jint, fn get_end_offset() -> jint }
}

pub fn probe(env: &mut Env, row: &str) -> Result<String> {
    let (query, name) = row.split_once('\t').context("Expected pattern and name")?;
    let query = env.new_string(query)?;
    let name = env.new_string(name)?;
    let mode = Mode::ignore(env)?;
    let matcher = Util::build_matcher(env, &query, &mode)?;
    let spans = matcher.spans(env, &name)?;
    if spans.is_null() {
        return Ok(String::new());
    }
    let mut value = matcher
        .matching_degree(env, &name, false, &spans)?
        .to_string();
    for i in 0..spans.size(env)? {
        let span = spans.get(env, i)?;
        let span = env.cast_local::<Fragment>(span)?;
        write!(
            &mut value,
            ":{}-{}",
            span.get_start_offset(env)?,
            span.get_end_offset(env)?
        )?;
    }
    Ok(value)
}
