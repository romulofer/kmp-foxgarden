//! Kotlin Multiplatform source sets (`PLAN.md` Track 30 Phase 1).
//!
//! A Kotlin Multiplatform module is a Gradle module applying the
//! `multiplatform` plugin, whose sources sit in one directory per source set
//! (`src/commonMain/kotlin`, `src/jvmTest/kotlin`, ...). Telling a file's
//! source set therefore takes only its path and one look at the module's
//! build file: no Gradle run, so it is cheap enough to ask whenever a tab is
//! focused.

use std::path::{Path, PathBuf};

use foxgarden_gradle_logic::{BuildLogic, targets};

use crate::tasks::covered;

/// The directories under `src/<source set>/` that hold sources.
pub(crate) const SOURCE_DIRS: [&str; 3] = ["kotlin", "java", "resources"];

/// The source set `file` belongs to, when it sits in a Kotlin Multiplatform
/// module of the project at `project_root`. An intermediate set (`iosMain`,
/// `nativeTest`) names the declared targets it groups, since its name alone
/// does not say which they are: `iosMain (iosArm64, iosX64)`. `None` for any
/// other file, including every file of an ordinary Gradle or Maven module,
/// whose `src/main` and `src/test` are not source sets in this sense.
pub fn source_set(project_root: &Path, file: &Path) -> Option<String> {
    let located = locate(project_root, file)?;
    let set = located.set.clone();
    let base = set.strip_suffix("Main").or_else(|| set.strip_suffix("Test")).unwrap_or(&set);
    if base == "common" {
        return Some(set);
    }
    let declared = targets(&located.build(project_root));
    let grouped: Vec<&str> = covered(base, &declared).iter().map(|t| t.name.as_str()).collect();
    // A target's own set (`jvmMain`, `androidUnitTest`) is already named by its target.
    if grouped.is_empty() || grouped == [base] || (grouped == ["android"] && base.starts_with("android")) {
        return Some(set);
    }
    Some(format!("{set} ({})", grouped.join(", ")))
}

/// Where a file of a multiplatform module sits.
pub(crate) struct Located {
    pub(crate) module: PathBuf,
    pub(crate) set: String,
}

impl Located {
    /// The code that says what the module is built for ([`BuildLogic::multiplatform_build`]).
    pub(crate) fn build(&self, project_root: &Path) -> String {
        BuildLogic::new(project_root).multiplatform_build(&self.module).unwrap_or_default()
    }
}

/// The multiplatform module `file` sits in and the source set within it.
pub(crate) fn locate(project_root: &Path, file: &Path) -> Option<Located> {
    let relative = file.strip_prefix(project_root).ok()?;
    let parts: Vec<&str> = relative.iter().filter_map(|p| p.to_str()).collect();
    // `src/<set>/<kotlin|java|resources>/<file...>`: the first `src` that
    // has that shape under it marks the module.
    let at = parts
        .windows(4)
        .position(|w| w[0] == "src" && SOURCE_DIRS.contains(&w[2]))?;
    let module = project_root.join(parts[..at].iter().collect::<PathBuf>());
    let set = parts[at + 1];
    // `main` and `test` are an ordinary module's, whose build logic is not read
    // to find out: this is asked at each change of tab.
    let is_ordinary = ["main", "test"].contains(&set);
    let logic = BuildLogic::new(project_root);
    let applies = if is_ordinary { logic.names_multiplatform(&module) } else { logic.is_multiplatform(&module) };
    applies.then(|| Located { module, set: set.to_string() })
}

#[cfg(test)]
#[path = "source_set_test.rs"]
mod source_set_test;
