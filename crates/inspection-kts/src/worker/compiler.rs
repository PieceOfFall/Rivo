//! Standalone Kotlin 2.5 compiler ABI. No application, indexing or IDEA installation.
use anyhow::Result;
use jni::{Env, bind_java_type};

bind_java_type! { pub Project => com.intellij.openapi.project.Project }
bind_java_type! { Disposable => com.intellij.openapi.Disposable }
bind_java_type! {
    Disposer => com.intellij.openapi.util.Disposer,
    type_map { Disposable => com.intellij.openapi.Disposable },
    methods {
        static fn new_disposable() -> Disposable,
        static fn dispose(lifetime: Disposable),
    }
}
bind_java_type! { Key => org.jetbrains.kotlin.config.CompilerConfigurationKey }
bind_java_type! {
    Keys => org.jetbrains.kotlin.config.CommonConfigurationKeys,
    type_map { Key => org.jetbrains.kotlin.config.CompilerConfigurationKey },
    fields {
        static module { name = "MODULE_NAME", sig = Key, get = module },
        static messages { name = "MESSAGE_COLLECTOR_KEY", sig = Key, get = messages },
    }
}
bind_java_type! {
    Configuration => org.jetbrains.kotlin.config.CompilerConfiguration,
    type_map { Key => org.jetbrains.kotlin.config.CompilerConfigurationKey },
    constructors { fn new() },
    methods { fn put(key: Key, value: JObject) }
}
bind_java_type! {
    Collector => org.jetbrains.kotlin.cli.common.messages.MessageCollector,
    type_map { Companion => "org.jetbrains.kotlin.cli.common.messages.MessageCollector$Companion" },
    fields { static companion { name = "Companion", sig = Companion, get = companion } }
}
bind_java_type! {
    Companion => "org.jetbrains.kotlin.cli.common.messages.MessageCollector$Companion",
    type_map { Collector => org.jetbrains.kotlin.cli.common.messages.MessageCollector },
    methods { fn none { name = "getNONE", sig = () -> Collector } }
}
bind_java_type! {
    Extensions => "org.jetbrains.kotlin.compiler.plugin.CompilerPluginRegistrar$ExtensionStorage",
    constructors { fn new() }
}
bind_java_type! {
    Frontend => org.jetbrains.kotlin.cli.FrontendConfigurationKeysKt,
    type_map {
        Configuration => org.jetbrains.kotlin.config.CompilerConfiguration,
        Extensions => "org.jetbrains.kotlin.compiler.plugin.CompilerPluginRegistrar$ExtensionStorage",
    },
    methods { static fn set_extensions_storage(config: Configuration, storage: Extensions) }
}
bind_java_type! {
    ConfigFiles => org.jetbrains.kotlin.cli.jvm.compiler.EnvironmentConfigFiles,
    fields { static jvm { name = "JVM_CONFIG_FILES", sig = ConfigFiles, get = jvm } }
}
bind_java_type! {
    Environment => org.jetbrains.kotlin.cli.jvm.compiler.KotlinCoreEnvironment,
    type_map {
        Disposable => com.intellij.openapi.Disposable,
        Configuration => org.jetbrains.kotlin.config.CompilerConfiguration,
        ConfigFiles => org.jetbrains.kotlin.cli.jvm.compiler.EnvironmentConfigFiles,
        Project => com.intellij.openapi.project.Project,
    },
    methods {
        static fn create_for_production(lifetime: Disposable, config: Configuration, files: ConfigFiles) -> Environment,
        fn get_project() -> Project,
    }
}

fn project<'frame>(env: &mut Env<'frame>, lifetime: &Disposable) -> Result<Project<'frame>> {
    let config = Configuration::new(env)?;
    let module = Keys::module(env)?;
    let name = env.new_string("rivo")?;
    config.put(env, &module, &name)?;
    let messages = Keys::messages(env)?;
    let silent = Collector::companion(env)?.none(env)?;
    config.put(env, &messages, &silent)?;
    let storage = Extensions::new(env)?;
    Frontend::set_extensions_storage(env, &config, &storage)?;
    let files = ConfigFiles::jvm(env)?;
    Ok(Environment::create_for_production(env, lifetime, &config, &files)?.get_project(env)?)
}

pub(super) fn with_project(
    env: &mut Env,
    run: impl FnOnce(&mut Env, &Project) -> Result<()>,
) -> Result<()> {
    let lifetime = Disposer::new_disposable(env)?;
    let result = project(env, &lifetime).and_then(|project| run(env, &project));
    // A pending exception forbids arbitrary JNI calls. The worker will log
    // that exception and exit, releasing the entire process.
    if !env.exception_check() {
        Disposer::dispose(env, &lifetime)?;
    }
    result
}
