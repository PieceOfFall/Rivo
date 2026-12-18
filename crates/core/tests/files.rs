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
        assert!(project.text(root.join("outside/other")).is_err());

        // An external symlink alias to the project root resolves cleanly,
        // while an internal symlink loop back to root is still rejected by cap-std.
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&root, &alias)?;
        assert_eq!(project.text(alias.join("App.java"))?, "class App {}\r\n");
        assert_eq!(
            project.relative(alias.join("missing/New.java"))?,
            std::path::Path::new("missing/New.java")
        );
        assert!(project.relative(alias.join("../other")).is_err());

        std::os::unix::fs::symlink(&root, root.join("loop_root"))?;
        assert!(project.text(alias.join("loop_root/App.java")).is_err());
    }
    Ok(())
}
