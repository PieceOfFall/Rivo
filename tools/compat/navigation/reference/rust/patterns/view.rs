//! Supply the two separator lists to the IDE's real MCP view model, without
//! opening a project. The helpers read only getSeparators() from the model.
//! JDK proxies allow the test to supply that value entirely from Rust.
use anyhow::Result;
use jni::{
    Env, bind_java_type, jni_str,
    objects::{JClass, JObject, JObjectArray, JString},
};

bind_java_type! { Handle => java.lang.invoke.MethodHandle }
bind_java_type! {
    Handles => java.lang.invoke.MethodHandles,
    type_map { Handle => java.lang.invoke.MethodHandle },
    methods {
        static fn constant(ty: JClass, value: JObject) -> Handle,
        static fn drop_arguments(handle: Handle, start: jint, types: JClass[]) -> Handle,
    }
}
bind_java_type! {
    Proxies => java.lang.invoke.MethodHandleProxies,
    type_map { Handle => java.lang.invoke.MethodHandle },
    methods { static fn as_interface_instance(ty: JClass, handle: Handle) -> JObject }
}
bind_java_type! { Handler => java.lang.reflect.InvocationHandler }
bind_java_type! {
    Proxy => java.lang.reflect.Proxy,
    type_map { Handler => java.lang.reflect.InvocationHandler },
    methods { static fn new_proxy_instance(loader: JClassLoader, types: JClass[], handler: Handler) -> JObject }
}

fn constant_proxy<'f>(
    env: &mut Env<'f>,
    interface: JClass,
    value: &JObject,
) -> Result<JObject<'f>> {
    let object = env.find_class(jni_str!("java/lang/Object"))?;
    let signature = JObjectArray::<JClass>::new(env, 3, &object)?;
    let method = env.find_class(jni_str!("java/lang/reflect/Method"))?;
    let args = env.find_class(jni_str!("[Ljava/lang/Object;"))?;
    signature.set_element(env, 1, &method)?;
    signature.set_element(env, 2, &args)?;
    let constant = Handles::constant(env, &object, value)?;
    let handle = Handles::drop_arguments(env, &constant, 0, &signature)?;
    let handler_type = env.find_class(jni_str!("java/lang/reflect/InvocationHandler"))?;
    let handler = Proxies::as_interface_instance(env, &handler_type, &handle)?;
    let handler = env.cast_local::<Handler>(handler)?;
    let loader = interface.get_class_loader(env)?;
    let types = JObjectArray::<JClass>::new(env, 1, &interface)?;
    Ok(Proxy::new_proxy_instance(env, &loader, &types, &handler)?)
}

bind_java_type! { Project => com.intellij.openapi.project.Project }
bind_java_type! { pub Model => com.intellij.ide.util.gotoByName.ChooseByNameModel }
bind_java_type! { pub View => com.intellij.ide.util.gotoByName.ChooseByNameViewModel }
bind_java_type! {
    McpView => com.intellij.mcpserver.toolsets.general.McpChooseByNameViewModel,
    type_map {
        Project => com.intellij.openapi.project.Project,
        Model => com.intellij.ide.util.gotoByName.ChooseByNameModel,
        View => com.intellij.ide.util.gotoByName.ChooseByNameViewModel,
    },
    is_instance_of { view = View },
    constructors { fn new(project: Project, model: Model, limit: jint) }
}

pub struct Fixture<'f> {
    pub model: Model<'f>,
    pub view: View<'f>,
    pub separators: JObjectArray<'f, JString<'f>>,
    pub delimiters: &'static [char],
}

impl<'f> Fixture<'f> {
    pub fn new(env: &mut Env<'f>, delimiters: &'static [char]) -> Result<Self> {
        let separators = JObjectArray::<JString>::new(env, delimiters.len(), JString::default())?;
        for (index, delimiter) in delimiters.iter().enumerate() {
            let sep = env.new_string(delimiter.to_string())?;
            separators.set_element(env, index, &sep)?;
        }
        let ty = env.find_class(jni_str!(
            "com/intellij/ide/util/gotoByName/ChooseByNameModel"
        ))?;
        let model = constant_proxy(env, ty, &separators)?;
        let model = env.cast_local::<Model>(model)?;
        let ty = env.find_class(jni_str!("com/intellij/openapi/project/Project"))?;
        let project = constant_proxy(env, ty, &JObject::null())?;
        let project = env.cast_local::<Project>(project)?;
        let view = McpView::new(env, &project, &model, 20)?.into();
        Ok(Self {
            model,
            view,
            separators,
            delimiters,
        })
    }
}
