//! Cross the real wire and verify that a local edit changes observable output.
use anyhow::{Context, Result, ensure};
use rivo_jdwp::{Connection, Kind, Location, Modifier, Policy, Step, Value};
use std::{
    fs,
    net::TcpListener,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

struct Launched(std::process::Child);
impl Drop for Launched {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn wait_for(vm: &mut Connection, kind: Kind) -> Result<rivo_jdwp::Event> {
    let packet = vm
        .next_event(Duration::from_secs(8))?
        .context("Missing VM event")?;
    packet
        .events
        .into_iter()
        .find(|e| e.kind == kind)
        .with_context(|| format!("Expected {kind:?}"))
}
#[test]
fn prepare_break_step_edit_and_resume_a_local_java_main() -> Result<()> {
    if Command::new("javac").arg("-version").output().is_err() {
        eprintln!("Skipped live JDWP test without a JDK");
        return Ok(());
    }
    let (_dir, mut child, mut vm, prepare) = launch(
        "Trial.java",
        "demo.Trial",
        include_str!("../../../tests/fixtures/jvm/Trial.java"),
    )?;
    assert_eq!(prepare.signature, "Ldemo/Trial;");
    let method = vm
        .methods(prepare.id)?
        .into_iter()
        .find(|m| m.name == "twice")
        .unwrap();
    let lines = vm.line_table(prepare.id, method.id)?;
    let location = Location {
        type_tag: prepare.type_tag,
        class: prepare.id,
        method: method.id,
        offset: lines.iter().find(|l| l.line == 4).unwrap().offset,
    };
    let request = vm.request_event(Kind::Breakpoint, Policy::All, &[Modifier::At(location)])?;
    vm.resume()?;
    let event = wait_for(&mut vm, Kind::Breakpoint)?;
    assert_eq!(event.request, request);
    assert_eq!(event.location, Some(location));
    vm.clear_event(Kind::Breakpoint, request)?;
    assert_eq!(vm.thread_name(event.thread)?, "main");
    let frames = vm.frames(event.thread, 0, -1)?;
    assert_eq!(frames.len(), 2);
    let vars = vm.variables(prepare.id, method.id)?;
    let n = vars.iter().find(|v| v.name == "n").unwrap();
    assert_eq!(
        vm.locals(event.thread, frames[0].id, &[(n.slot, b'I')])?,
        [Value::Int(0)]
    );
    vm.set_local(event.thread, frames[0].id, n.slot, &Value::Int(6))?;
    let step = vm.request_event(
        Kind::Step,
        Policy::All,
        &[Modifier::Step {
            thread: event.thread,
            depth: Step::Over,
        }],
    )?;
    vm.resume()?;
    let moved = wait_for(&mut vm, Kind::Step)?;
    vm.clear_event(Kind::Step, step)?;
    assert_eq!(
        moved.location.unwrap().offset,
        lines.iter().find(|l| l.line == 5).unwrap().offset
    );
    let frames = vm.frames(event.thread, 0, 1)?;
    let value = vars.iter().find(|v| v.name == "value").unwrap();
    assert_eq!(
        vm.locals(event.thread, frames[0].id, &[(value.slot, b'I')])?,
        [Value::Int(12)]
    );
    vm.resume()?;
    wait_for(&mut vm, Kind::VmDeath)?;
    let text = output(&mut child)?;
    assert_eq!(text.replace("\r\n", "\n"), "12\n2\n4\n6\n");
    Ok(())
}

fn launch(
    file: &str,
    class: &str,
    src: &str,
) -> Result<(tempfile::TempDir, Launched, Connection, rivo_jdwp::Class)> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join(file), src)?;
    let compilation = Command::new("javac")
        .current_dir(dir.path())
        .args(["-g", "-d", ".", file])
        .output()?;
    ensure!(
        compilation.status.success(),
        "{}",
        String::from_utf8_lossy(&compilation.stderr)
    );
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let flag = format!(
        "-agentlib:jdwp=transport=dt_socket,server=n,suspend=y,address={}",
        listener.local_addr()?
    );
    let mut child = Launched(
        Command::new("java")
            .current_dir(dir.path())
            .args([&flag, "-cp", ".", class])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?,
    );
    let deadline = Instant::now() + Duration::from_secs(8);
    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(err)
                if err.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
            {
                ensure!(
                    child.0.try_wait()?.is_none(),
                    "Debuggee exited during startup"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) => return Err(err.into()),
        }
    };
    let mut vm = Connection::handshake(stream)?;
    let start = wait_for(&mut vm, Kind::VmStart)?;
    assert!(start.thread > 0);
    vm.request_event(
        Kind::ClassPrepare,
        Policy::All,
        &[Modifier::ClassMatch(class)],
    )?;
    vm.resume()?;
    let prepare = wait_for(&mut vm, Kind::ClassPrepare)?.prepared.unwrap();
    Ok((dir, child, vm, prepare))
}

fn output(child: &mut Launched) -> Result<String> {
    let end = Instant::now() + Duration::from_secs(5);
    while child.0.try_wait()?.is_none() {
        ensure!(Instant::now() < end, "Debuggee did not exit");
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut text = String::new();
    std::io::Read::read_to_string(&mut child.0.stdout.take().unwrap(), &mut text)?;
    Ok(text)
}

#[test]
fn inspect_mutate_and_invoke_on_a_suspended_object() -> Result<()> {
    if Command::new("javac").arg("-version").output().is_err() {
        return Ok(());
    }
    let (_dir, mut child, mut vm, prepare) = launch(
        "HeapTrial.java",
        "demo.HeapTrial",
        include_str!("../../../tests/fixtures/jvm/HeapTrial.java"),
    )?;
    let class = prepare.id;
    let method = vm
        .methods(class)?
        .into_iter()
        .find(|m| m.name == "main")
        .unwrap();
    let loc = Location {
        type_tag: 1,
        class,
        method: method.id,
        offset: vm
            .line_table(class, method.id)?
            .into_iter()
            .find(|l| l.line == 18)
            .unwrap()
            .offset,
    };
    let ticket = vm.request_event(Kind::Breakpoint, Policy::All, &[Modifier::At(loc)])?;
    vm.resume()?;
    let event = wait_for(&mut vm, Kind::Breakpoint)?;
    vm.clear_event(Kind::Breakpoint, ticket)?;
    let fields = vm.fields(class)?;
    let key = |name: &str| fields.iter().find(|f| f.name == name).unwrap().id;
    let root = vm.static_fields(class, &[key("root")])?[0]
        .object()
        .unwrap();
    let target = vm.object_fields(root, &[key("next")])?[0].object().unwrap();
    assert_eq!(vm.object_type(target)?, (1, class));
    assert_eq!(vm.instance_counts(&[class])?, [2]);
    let instances = vm.instances(class, 5)?;
    assert_eq!(instances.len(), 2);
    assert!(instances.iter().any(|v| v.object() == Some(target)));
    assert!(
        vm.referrers(target, 20)?
            .iter()
            .any(|v| v.object() == Some(root))
    );
    let current = vm.object_fields(target, &[key("label"), key("data")])?;
    assert_eq!(vm.string_value(current[0].object().unwrap())?, "child");
    let data = current[1].object().unwrap();
    assert_eq!(vm.array_length(data)?, 2);
    assert_eq!(vm.array_values(data, 0, 2)?, [Value::Int(1), Value::Int(2)]);
    vm.set_array_element(data, 1, &Value::Int(22))?;
    vm.set_field(target, key("count"), &Value::Int(20))?;
    let label = vm.create_string("新值")?;
    vm.set_field(target, key("label"), &label)?;
    let total = vm
        .methods(class)?
        .into_iter()
        .find(|m| m.name == "total")
        .unwrap();
    assert_eq!(
        vm.invoke(event.thread, Some(target), class, total.id, &[])?,
        Value::Int(42)
    );
    vm.resume()?;
    wait_for(&mut vm, Kind::VmDeath)?;
    assert_eq!(output(&mut child)?.trim(), "新值:42");
    Ok(())
}
