//! Class.forName uses the VM's binary name. Keep the package, separators
//! and other strings untouched while renaming the selected component.
use super::{Result, fs, json, rename, sample};

const CLASSES: &str = r#"package mirror;
class Root {
    static class Member {
        public static String name() { return "ok"; }
    }
}
class Other { static class Member {} }
"#;
const CLIENT: &str = r#"package mirror;
public class App {
    public static void main(String[] args) throws Exception {
        String note = "mirror.Root$Member";
        Class<?> root = Class.forName("mirror.Root");
        Class<?> nested = java.lang.Class.forName("mirror.Root$Member");
        Class<?> other = Class.forName("mirror.Other$Member");
        System.out.println(note + "/" + Class.forName("mirror.Root$Member").getMethod("name").invoke(null));
    }
}
"#;

#[tokio::test]
async fn for_name_rewrites_only_the_selected_binary_name_component() -> Result<()> {
    for (owner, target, new_name, hits) in [
        ("mirror", "Root", "Container", 3),
        ("mirror.Root", "Member", "Entry", 2),
    ] {
        let (root, e) = sample(&[("mirror/Root.java", CLASSES), ("mirror/App.java", CLIENT)])?;
        let usages = e
            .call(
                "find_usages",
                json!({"symbolFqn":format!("{owner}.{target}")}),
                Default::default(),
            )
            .await?;
        assert_eq!(usages["total"], hits, "{usages}");
        let out=rename(&e,json!({"pathInProject":"mirror/Root.java","symbolName":target,
            "contextSnippet":if target=="Root" {"class Root"} else {"class Member {\n        public static"},
            "newName":new_name,"applyAutomaticRenamers":false})).await?;
        assert_eq!(out["ok"], true, "{out}");
        let expected = if target == "Root" {
            CLIENT.replace("forName(\"mirror.Root", "forName(\"mirror.Container")
        } else {
            CLIENT.replace(
                "forName(\"mirror.Root$Member",
                "forName(\"mirror.Root$Entry",
            )
        };
        assert_eq!(
            fs::read_to_string(root.path().join("mirror/App.java"))?,
            expected
        );
        let result = e
            .call(
                "execute_run_configuration",
                json!({"filePath":"mirror/App.java","line":3}),
                Default::default(),
            )
            .await?;
        assert_eq!(result["exitCode"], 0, "{result}");
        assert_eq!(result["output"], "mirror.Root$Member/ok\n", "{result}");
    }
    Ok(())
}

#[tokio::test]
async fn shadowed_factory_unrecognized_names_and_plain_strings_are_not_type_uses() -> Result<()> {
    let client = r#"package mirror;
class Class { static void forName(String s) {} }
class Uses {
    void run() throws Exception {
        Class.forName("mirror.Root");
        java.lang.Class.forName("mirror.Root$Missing");
        java.lang.Class.forName("mirror." + "Root");
        java.lang.Class.forName("mirror.Root");
    }
}
"#;
    let (root, e) = sample(&[("mirror/Root.java", CLASSES), ("mirror/Uses.java", client)])?;
    let out=rename(&e,json!({"pathInProject":"mirror/Root.java","symbolName":"Root","newName":"Container","applyAutomaticRenamers":false})).await?;
    assert_eq!(out["ok"], true, "{out}");
    assert_eq!(
        fs::read_to_string(root.path().join("mirror/Uses.java"))?,
        client.replace(
            "java.lang.Class.forName(\"mirror.Root\")",
            "java.lang.Class.forName(\"mirror.Container\")"
        )
    );
    Ok(())
}
