use crate::Severity;
use anyhow::Result;
use rivo_core::{Budget, Project};
use roxmltree::{Document, ParsingOptions};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct VisibilityOptions {
    pub module_api: bool,
    pub public_api: bool,
    pub package_local: bool,
}

impl Default for VisibilityOptions {
    fn default() -> Self {
        Self {
            module_api: true,
            public_api: true,
            package_local: false,
        }
    }
}

#[derive(Default)]
pub struct Profile {
    rules: BTreeMap<String, Option<Severity>>,
    pub(crate) javadoc_tags: BTreeSet<String>,
    pub(crate) entry_annotations: BTreeSet<String>,
    pub(crate) entry_prefixes: BTreeSet<String>,
    pub(crate) ignore_module_entries: bool,
    pub(crate) duplicates: crate::duplicates::Settings,
    pub(crate) visibility: VisibilityOptions,
    pub(crate) evaluate_bitwise_constants: bool,
}
impl Profile {
    pub fn read(p: &Project, budget: &Budget) -> Result<Self> {
        let mut profile = Self::default();
        if let Some(text) = p.snapshot(".idea/misc.xml")?
            && text.contains("EntryPointsManager")
            && let Ok(doc) = Document::parse_with_options(
                &text,
                ParsingOptions {
                    nodes_limit: 100_000,
                    ..Default::default()
                },
            )
        {
            for component in doc.descendants().filter(|n| {
                n.has_tag_name("component") && n.attribute("name") == Some("EntryPointsManager")
            }) {
                for item in component
                    .children()
                    .filter(|n| n.has_tag_name("list"))
                    .flat_map(|list| list.children())
                    .filter(|n| n.has_tag_name("item"))
                {
                    budget.check()?;
                    if let Some(name) = item.attribute("itemvalue") {
                        if let Some(prefix) = name.strip_suffix(".*") {
                            profile.entry_prefixes.insert(prefix.to_owned());
                        } else {
                            profile.entry_annotations.insert(name.to_owned());
                        }
                    }
                }
            }
        }
        let paths = p.direct_files(".idea/inspectionProfiles", budget)?;
        let selected =
            if let Some(text) = p.snapshot(".idea/inspectionProfiles/profiles_settings.xml")? {
                let doc = Document::parse_with_options(
                    &text,
                    ParsingOptions {
                        nodes_limit: 100_000,
                        ..Default::default()
                    },
                )?;
                doc.descendants()
                    .find(|n| n.attribute("name") == Some("PROJECT_PROFILE"))
                    .and_then(|n| n.attribute("value"))
                    .map(str::to_string)
            } else {
                None
            }
            .unwrap_or_else(|| "Project Default".into());
        for path in paths {
            if path.extension().is_none_or(|s| s != "xml")
                || !path
                    .file_stem()
                    .is_some_and(|v| v.to_string_lossy().replace('_', " ") == selected)
            {
                continue;
            }
            let raw = p.text(path)?;
            let doc = Document::parse_with_options(
                &raw,
                ParsingOptions {
                    nodes_limit: 200_000,
                    ..Default::default()
                },
            )?;
            for tool in doc
                .descendants()
                .filter(|n| n.has_tag_name("inspection_tool"))
            {
                if let Some(id) = tool.attribute("class") {
                    let level = if tool.attribute("enabled") == Some("false")
                        || tool.attribute("enabled_by_default") == Some("false")
                    {
                        None
                    } else {
                        match tool.attribute("level") {
                            Some("ERROR") => Some(Severity::Error),
                            Some("DEBUGGER_SUGGESTION") => Some(Severity::DebuggerSuggestion),
                            Some("WEAK WARNING" | "WEAK_WARNING") => Some(Severity::WeakWarning),
                            _ => Some(Severity::Warning),
                        }
                    };
                    if id == "unused" {
                        profile.ignore_module_entries = tool.children().any(|n| {
                            n.attribute("name")
                                == Some("ADD_EXPORTED_PACKAGES_AND_SERVICES_TO_ENTRIES")
                                && n.attribute("value") == Some("false")
                        });
                    }
                    if id == "DuplicatedCode" {
                        profile.duplicates.read(tool);
                    }
                    if id == "PointlessBitwiseExpression" {
                        profile.evaluate_bitwise_constants = tool.children().any(|n| {
                            n.has_tag_name("option")
                                && n.attribute("name")
                                    == Some("m_ignoreExpressionsContainingConstants")
                                && n.attribute("value")
                                    .is_some_and(|v| v.eq_ignore_ascii_case("false"))
                        });
                    }
                    if id == "ClassEscapesItsScope" {
                        for option in tool.children().filter(|n| n.has_tag_name("option")) {
                            let flag = match option.attribute("name") {
                                Some("checkModuleApi") => &mut profile.visibility.module_api,
                                Some("checkPublicApi") => &mut profile.visibility.public_api,
                                Some("checkPackageLocal") => &mut profile.visibility.package_local,
                                _ => continue,
                            };
                            if let Some(value) = option.attribute("value") {
                                *flag = value.eq_ignore_ascii_case("true");
                            }
                        }
                    }
                    if id == "JavadocDeclaration" {
                        for option in tool
                            .children()
                            .filter(|n| n.attribute("name") == Some("ADDITIONAL_TAGS"))
                        {
                            if let Some(value) = option.attribute("value") {
                                profile.javadoc_tags.extend(
                                    value
                                        .split([',', ' '])
                                        .filter(|tag| !tag.is_empty())
                                        .map(str::to_owned),
                                );
                            }
                        }
                    }
                    profile.rules.insert(id.into(), level);
                }
            }
        }
        Ok(profile)
    }
    pub(crate) fn promotes_warnings(&self) -> bool {
        self.rules
            .values()
            .any(|level| *level == Some(Severity::Error))
    }

    pub(crate) fn level(&self, id: &str, default: Severity) -> Option<Severity> {
        self.rules.get(id).cloned().unwrap_or(Some(default))
    }
}
