use rivo_core::Project;
use std::fs;

#[test]
fn reads_project_files_without_reaching_outside() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("project");
    fs::create_dir(&root)?;
    fs::write(dir.path().join("other"), "private")?;
    fs::write(root.join("App.java"), "class App {}\r\n")?;
    let project = Project::open(&root)?;
    assert_eq!(project.text("./App.java")?, "class App {}\r\n");
    assert_eq!(project.text(root.join("App.java"))?, "class App {}\r\n");
    assert!(project.text("../other").is_err());
    assert!(project.text(dir.path().join("other")).is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&dir, root.join("outside"))?;
        assert!(project.text("outside/other").is_err());
    }
    Ok(())
}
