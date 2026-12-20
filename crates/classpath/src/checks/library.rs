//! JavaLibraryUtil treats a project library marker separately from a
//! versioned dependency in the module containing the inspected element.
use super::CheckClasspath;
use crate::archive::Location;
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_project::BuildSystem;
use std::path::Path;

fn artifact(path: &Path) -> Option<&str> {
    let mut name = path.file_stem()?.to_str()?;
    for prefix in ["processed_", "header_"] {
        name = name.strip_prefix(prefix).unwrap_or(name);
    }
    // A hyphen in an artifact id is not by itself a version delimiter.
    let end = name
        .as_bytes()
        .windows(2)
        .position(|w| w[0] == b'-' && w[1].is_ascii_digit());
    Some(&name[..end.unwrap_or(name.len())])
}

#[derive(Default)]
pub(super) struct Versions {
    implementation: Option<String>,
    spring: Option<String>,
}

fn versions(data: &[u8]) -> Versions {
    let mut result = Versions::default();
    let Ok(text) = std::str::from_utf8(data) else {
        return result;
    };
    // The first empty line ends the main attributes. Named sections are
    // per-entry overrides and do not declare a library version.
    let mut current: Option<&mut String> = None;
    for line in text.lines() {
        if line.is_empty() {
            break;
        }
        if let Some(tail) = line.strip_prefix(' ') {
            if let Some(value) = current.as_deref_mut()
                && value.len() + tail.len() <= 256
            {
                value.push_str(tail);
            }
            continue;
        }
        current = None;
        let Some((key, value)) = line.split_once(": ") else {
            continue;
        };
        if value.len() <= 256 {
            if key.eq_ignore_ascii_case("Implementation-Version") {
                current = Some(result.implementation.insert(value.into()));
            } else if key.eq_ignore_ascii_case("Spring-Version") {
                current = Some(result.spring.insert(value.into()));
            }
        }
    }
    result
}

impl CheckClasspath {
    /// Test the selected class path first. JPS project-level availability
    /// can also be supplied by a different module or test source set.
    pub fn has_project_library(
        &self,
        project: &Project,
        names: &[&str],
        budget: &Budget,
    ) -> Result<bool> {
        budget.check()?;
        if self.active().is_some_and(|idx| {
            idx.archives
                .roots
                .iter()
                .any(|r| artifact(&r.path).is_some_and(|a| names.contains(&a)))
        }) {
            return Ok(true);
        }
        if !matches!(self.model.system, BuildSystem::Idea) {
            return Ok(false);
        }
        if self.idea_artifacts.get().is_none() {
            let mut all = std::collections::HashSet::new();
            for library in
                rivo_toolchain::idea::libraries(project, &self.model, None, true, false, budget)?
            {
                for entry in library.classes {
                    if !entry.directory
                        && let Some(name) = artifact(&entry.relative)
                    {
                        all.insert(name.to_owned());
                    }
                }
            }
            let _ = self.idea_artifacts.set(all);
        }
        Ok(self
            .idea_artifacts
            .get()
            .is_some_and(|all| names.iter().any(|name| all.contains(*name))))
    }

    /// Read only from this revision's validated source-set archives. A
    /// failed/cancelled read never installs an empty version in the cache.
    pub fn spring_version(&self, budget: &Budget) -> Result<Option<&str>> {
        budget.check()?;
        let Some(idx) = self.active() else {
            return Ok(None);
        };
        for (root, jar) in idx.archives.roots.iter().enumerate() {
            if artifact(&jar.path) != Some("spring-core") {
                continue;
            }
            let cached = &idx.directories[root].versions;
            if cached.get().is_none() {
                let loc = Location {
                    root,
                    entry: "META-INF/MANIFEST.MF".into(),
                };
                let Ok(data) = idx.archives.optional(&loc, budget) else {
                    budget.check()?;
                    continue;
                };
                let attributes = data.as_deref().map(versions).unwrap_or_default();
                budget.check()?;
                let _ = cached.set(attributes);
            }
            if let Some(version) = cached
                .get()
                .and_then(|v| v.implementation.as_deref().or(v.spring.as_deref()))
            {
                return Ok(Some(version));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jar_marker_preserves_artifact_hyphens_and_recognizes_bazel_prefixes() {
        for (name, expected) in [
            ("spring-core.jar", "spring-core"),
            ("processed_header_spring-core-7.0.10.jar", "spring-core"),
            ("spring-core-test-1.jar", "spring-core-test"),
            ("spring-core-x.jar", "spring-core-x"),
            ("spring-webmvc-7.0.jar", "spring-webmvc"),
        ] {
            assert_eq!(artifact(Path::new(name)), Some(expected));
        }
    }

    #[test]
    fn version_attributes_are_case_insensitive_and_limited_to_the_main_section() {
        let result = versions(b"Spring-Version: 5.1\r\nimplementation-version: 7.0.\r\n 11\r\n\r\nName: test\r\nImplementation-Version: 9.0\r\n");
        assert_eq!(result.implementation.as_deref(), Some("7.0.11"));
        assert_eq!(result.spring.as_deref(), Some("5.1"));
        assert!(
            versions(b"Manifest-Version: 1.0\n\nSpring-Version: 6.0")
                .spring
                .is_none()
        );
    }
}
