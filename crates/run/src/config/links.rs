//! XML option spans are a dedicated view of the same launchers used for
//! execution. Do not treat program arguments, VM options or envs as symbols.
use super::{Document, ParsingOptions};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use std::{ops::Range, path::Path};

pub struct EntryPoint<'a> {
    pub class: &'a str,
    pub class_range: Range<usize>,
    pub method: Option<(&'a str, Range<usize>)>,
}

pub fn option_links(
    project: &Project,
    budget: &Budget,
    mut visit: impl FnMut(&Path, &str, EntryPoint<'_>) -> Result<()>,
) -> Result<()> {
    super::visit(project, budget, |path, xml, node| {
        let kind = node.attribute("type").unwrap_or_default();
        let test = matches!(kind, "JUnit" | "TestNG");
        if !test
            && !matches!(
                kind,
                "Application"
                    | "SpringBootApplicationConfigurationType"
                    | "KotlinRunConfigurationType"
                    | "KotlinRunConfiguration"
            )
        {
            return Ok(());
        }
        let option = |name: &str| {
            let attr = node
                .children()
                .find(|n| n.has_tag_name("option") && n.attribute("name") == Some(name))?
                .attribute_node("value")?;
            Some((attr.value(), attr.range_value()))
        };
        let Some((class, class_range)) = option("MAIN_CLASS_NAME")
            .or_else(|| option("SPRING_BOOT_MAIN_CLASS"))
            .or_else(|| test.then(|| option("CLASS_NAME")).flatten())
        else {
            return Ok(());
        };
        let method = if test { option("METHOD_NAME") } else { None };
        visit(
            path,
            xml,
            EntryPoint {
                class,
                class_range,
                method,
            },
        )
    })
}

pub fn validate_xml(text: &str) -> Result<()> {
    let doc = Document::parse_with_options(
        text,
        ParsingOptions {
            nodes_limit: 200_000,
            ..Default::default()
        },
    )?;
    ensure!(
        doc.descendants().any(|n| n.has_tag_name("configuration")),
        "No configuration in launch settings"
    );
    Ok(())
}
