//! Bind only the two language factories and PSI accessors used by the worker.
use super::compiler::Project;
use anyhow::{Result, ensure};
use jni::{
    Env, bind_java_type,
    objects::{Global, JObjectArray},
};
use std::io::Write;

bind_java_type! { FileType => com.intellij.openapi.fileTypes.FileType }
bind_java_type! {
    JavaFileType => com.intellij.ide.highlighter.JavaFileType,
    type_map { FileType => com.intellij.openapi.fileTypes.FileType },
    is_instance_of { file_type = FileType },
    fields { static instance { name = "INSTANCE", sig = JavaFileType, get = instance } }
}
bind_java_type! {
    FileFactory => com.intellij.psi.PsiFileFactory,
    type_map {
        Project => com.intellij.openapi.project.Project,
        FileType => com.intellij.openapi.fileTypes.FileType,
        PsiFile => com.intellij.psi.PsiFile,
    },
    methods {
        static fn get_instance(project: Project) -> FileFactory,
        fn create_file_from_text(name: JString, ty: FileType, source: JCharSequence) -> PsiFile,
    }
}
bind_java_type! {
    KtFile => org.jetbrains.kotlin.psi.KtFile,
    type_map { PsiFile => com.intellij.psi.PsiFile },
    is_instance_of { psi = PsiFile },
}
bind_java_type! {
    KtFactory => org.jetbrains.kotlin.psi.KtPsiFactory,
    type_map {
        Project => com.intellij.openapi.project.Project,
        KtFile => org.jetbrains.kotlin.psi.KtFile,
    },
    constructors { fn new(project: Project, mark_generated: jboolean) },
    methods { fn create_file(name: JString, source: JString) -> KtFile }
}
bind_java_type! {
    pub Key => com.intellij.openapi.util.Key,
    methods { static fn create(name: JString) -> Key }
}
bind_java_type! {
    pub PsiFile => com.intellij.psi.PsiFile,
    type_map { Key => com.intellij.openapi.util.Key, Element => com.intellij.psi.PsiElement },
    is_instance_of { element = Element },
    methods {
        fn put_user_data(key: Key, value: JObject),
        fn get_user_data(key: Key) -> JObject,
    }
}
bind_java_type! {
    pub TextRange => com.intellij.openapi.util.TextRange,
    methods { fn get_start_offset() -> jint, fn get_end_offset() -> jint }
}
bind_java_type! {
    pub Element => com.intellij.psi.PsiElement,
    type_map { PsiFile => com.intellij.psi.PsiFile, TextRange => com.intellij.openapi.util.TextRange },
    methods {
        fn get_children() -> Element[],
        fn get_containing_file() -> PsiFile,
        fn get_text_range() -> TextRange,
    }
}

pub(super) fn parse<'frame>(
    env: &mut Env<'frame>,
    project: &Project,
    filename: &str,
    source: &str,
) -> Result<PsiFile<'frame>> {
    let name = env.new_string(filename)?;
    let text = env.new_string(source)?;
    if filename.ends_with(".java") {
        let factory = FileFactory::get_instance(env, project)?;
        let kind = JavaFileType::instance(env)?;
        Ok(factory.create_file_from_text(
            env,
            &name,
            kind.as_file_type(),
            text.as_char_sequence(),
        )?)
    } else {
        let factory = KtFactory::new(env, project, false)?;
        Ok(factory.create_file(env, &name, &text)?.into())
    }
}

struct Siblings {
    children: Global<JObjectArray<'static, Element<'static>>>,
    next: std::ops::Range<usize>,
}

fn visit(
    env: &mut Env,
    element: &Element,
    stack: &mut Vec<Siblings>,
    out: &mut impl Write,
) -> Result<()> {
    let depth = stack.len();
    ensure!(depth <= 384, "PSI tree too deep");
    let class = env.get_object_class(element)?;
    let name = env
        .call_method(
            &class,
            jni::jni_str!("getSimpleName"),
            jni::jni_sig!(() -> JString),
            &[],
        )?
        .l()?;
    let name = env
        .cast_local::<jni::objects::JString>(name)?
        .try_to_string(env)?;
    writeln!(out, "{depth}\t{name}")?;
    let children = element.get_children(env)?;
    let count = children.len(env)?;
    if count != 0 {
        stack.push(Siblings {
            children: env.new_global_ref(&children)?,
            next: 0..count,
        });
    }
    Ok(())
}

/// Depth first, in getChildren order. Keep only one array per active ancestor
/// and free temporary JNI references after each node, even for very wide files.
pub(super) fn tree(env: &mut Env, file: PsiFile, out: &mut impl Write) -> Result<()> {
    let mut stack = Vec::new();
    visit(env, &file.as_element(), &mut stack, out)?;
    while let Some(siblings) = stack.last_mut() {
        let Some(index) = siblings.next.next() else {
            stack.pop();
            continue;
        };
        env.with_local_frame(8, |env| {
            let child = stack.last().unwrap().children.get_element(env, index)?;
            visit(env, &child, &mut stack, out)
        })?;
    }
    Ok(())
}
