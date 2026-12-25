//! Per-target Gradle tasks (`PLAN.md` Track 30 Phase 3).
//!
//! A multiplatform module declares its targets in the build file
//! (`jvm()`, `js(IR)`, `iosArm64()`), and Gradle derives a task set from each:
//! `jvmTest`, `linkDebugExecutableIosArm64`, plus the module-wide `allTests`.
//! The tasks are read from the build file's text, not from a Gradle run, so
//! listing them is cheap enough to do when the command palette opens. They
//! run through the project's own Gradle wrapper.

use std::path::{Path, PathBuf};

use fg_extension::{CommandSpec, ProjectTask};
use foxgarden_gradle_logic::BuildLogic;

use crate::source_set::{Located, locate};

/// Directories a module is not looked for in.
const SKIPPED: [&str; 7] = [".git", ".gradle", ".idea", "build", "node_modules", "out", "target"];

/// How far below the project root a module is looked for: the root itself
/// and one level of subprojects (`shared`, `composeApp`), then one more for
/// `libs/core`-style layouts.
const MAX_DEPTH: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Jvm,
    Js,
    Native,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) name: String,
    kind: Kind,
    /// A JS target whose block calls `browser()`: only those have a dev
    /// server to run (`nodejs()` ones have `<name>NodeRun`, not offered).
    browser: bool,
}

/// What follows one of `NATIVE_PREFIXES` in a target's name. Build logic has
/// functions of its own that begin like one (`iosTargets()`).
const NATIVE_ARCHITECTURES: [&str; 8] = ["X64", "X86", "Arm64", "SimulatorArm64", "DeviceArm64", "Arm32", "Arm32Hfp", "ArmV7k"];

impl Target {
    /// The tasks that may run its tests, each with a report directory of its name.
    fn test_tasks(&self) -> Vec<String> {
        let environments: &[&str] = if self.kind == Kind::Js { &["Node", "Browser", "D8"] } else { &[""] };
        environments.iter().map(|environment| format!("{}{environment}Test", self.name)).collect()
    }
}

const NATIVE_PREFIXES: [&str; 7] = ["ios", "macos", "tvos", "watchos", "linux", "mingw", "androidNative"];

/// The targets a build file declares, in declaration order.
pub(crate) fn targets(build_file: &str) -> Vec<Target> {
    let mut found: Vec<Target> = Vec::new();
    // The target whose block a following `browser()` belongs to.
    let mut current: Option<usize> = None;
    for line in build_file.lines().map(str::trim).filter(|l| !l.starts_with("//")) {
        let bytes = line.as_bytes();
        let mut at = 0;
        while at < bytes.len() {
            if !(bytes[at].is_ascii_alphabetic()) || (at > 0 && is_word(bytes[at - 1])) {
                at += 1;
                continue;
            }
            let end = (at..bytes.len()).find(|&i| !is_word(bytes[i])).unwrap_or(bytes.len());
            let word = &line[at..end];
            let rest = line[end..].trim_start();
            at = end;
            let called = rest.starts_with('(') || rest.starts_with('{');
            if word == "browser" && called {
                if let Some(target) = current.and_then(|i| found.get_mut(i)).filter(|t| t.kind == Kind::Js) {
                    target.browser = true;
                }
                continue;
            }
            let Some(kind) = kind_of(word) else { continue };
            if !called {
                continue;
            }
            // `jvm("desktop")` renames the target, and with it its tasks.
            let name = rest
                .strip_prefix('(')
                .and_then(|args| args.strip_prefix('"'))
                .and_then(|args| args.split('"').next())
                .filter(|name| !name.is_empty() && name.bytes().all(is_word))
                .unwrap_or(word);
            current = found.iter().position(|t| t.name == name);
            if current.is_none() {
                found.push(Target { name: name.to_string(), kind, browser: false });
                current = Some(found.len() - 1);
            }
        }
    }
    found
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn kind_of(word: &str) -> Option<Kind> {
    match word {
        "jvm" => Some(Kind::Jvm),
        "js" | "wasmJs" => Some(Kind::Js),
        _ => NATIVE_PREFIXES
            .iter()
            .any(|prefix| word.strip_prefix(prefix).is_some_and(|rest| NATIVE_ARCHITECTURES.contains(&rest)))
            .then_some(Kind::Native),
    }
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map(|c| c.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default()
}

/// The task names a module with `targets` offers, `allTests` first.
fn task_names(targets: &[Target]) -> Vec<String> {
    let mut names = vec!["allTests".to_string()];
    for target in targets {
        names.push(format!("{}Test", target.name));
        if target.kind == Kind::Native {
            names.push(format!("linkDebugExecutable{}", capitalized(&target.name)));
        }
        if target.browser {
            names.push(format!("{}BrowserDevelopmentRun", target.name));
        }
    }
    names
}

/// Multiplatform modules at or below `root`: the directory and its Gradle
/// project path (`""` for the root, `":shared"` below it), with the targets it
/// is built for.
fn modules(root: &Path) -> Vec<(PathBuf, String, Vec<Target>)> {
    let logic = BuildLogic::new(root);
    let mut found = Vec::new();
    let mut pending = vec![(root.to_path_buf(), String::new(), 0)];
    while let Some((dir, path, depth)) = pending.pop() {
        if let Some(build) = logic.multiplatform_build(&dir) {
            found.push((dir.clone(), path.clone(), targets(&build)));
        }
        if depth == MAX_DEPTH {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for child in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            let Some(name) = child.file_name().and_then(|n| n.to_str()) else { continue };
            if name.starts_with('.') || SKIPPED.contains(&name) || logic.is_other_build(&child) {
                continue;
            }
            pending.push((child.clone(), format!("{path}:{name}"), depth + 1));
        }
    }
    found.sort_by(|a, b| a.1.cmp(&b.1));
    found
}

/// The Gradle launcher for a project: its wrapper when it has one, else
/// whatever `gradle` is on the path.
fn gradle_program(root: &Path) -> PathBuf {
    let wrapper = root.join(if cfg!(windows) { "gradlew.bat" } else { "gradlew" });
    if wrapper.is_file() { wrapper } else { PathBuf::from(if cfg!(windows) { "gradle.bat" } else { "gradle" }) }
}

/// The task running `names` (task names within the module at `path`) for the
/// module in `dir`, launched from `root`. A test task reports into a directory
/// named after it, and `allTests` runs every target's.
/// A JavaScript target's test task only gathers those of its environments
/// (`jsNodeTest`), which report on their own.
fn build_task(root: &Path, dir: &Path, path: &str, names: &[String], declared: &[Target]) -> ProjectTask {
    let results = dir.join("build").join("test-results");
    let mut args = vec!["--console=plain".to_string()];
    let mut report_dirs = Vec::new();
    let mut labels = Vec::new();
    for name in names {
        // The root module's tasks need no project path.
        let task = if path.is_empty() { name.clone() } else { format!("{path}:{name}") };
        if name == "allTests" {
            report_dirs.extend(declared.iter().flat_map(Target::test_tasks).map(|task| results.join(task)));
        } else if let Some(target) = declared.iter().find(|t| *name == format!("{}Test", t.name)) {
            report_dirs.extend(target.test_tasks().into_iter().map(|task| results.join(task)));
        }
        labels.push(task.clone());
        args.push(task);
    }
    let mut command = CommandSpec::new(gradle_program(root), root);
    command.args = args;
    ProjectTask { label: format!("Gradle: {}", labels.join(" ")), command, report_dirs }
}

/// Every per-target task of every multiplatform module in the project.
pub fn project_tasks(root: &Path) -> Vec<ProjectTask> {
    let mut tasks = Vec::new();
    for (dir, path, declared) in modules(root) {
        for name in task_names(&declared) {
            tasks.push(build_task(root, &dir, &path, &[name], &declared));
        }
    }
    tasks
}

/// The targets a source set named `base` (its name without `Main`/`Test`)
/// covers: `common` all of them, a target's own name that target, and the
/// intermediate sets (`ios`, `native`, `apple`) the targets they group.
pub(crate) fn covered<'a>(base: &str, declared: &'a [Target]) -> Vec<&'a Target> {
    let apple = ["ios", "macos", "tvos", "watchos"];
    declared
        .iter()
        .filter(|t| match base {
            "common" => true,
            "native" => t.kind == Kind::Native,
            "apple" => apple.iter().any(|p| t.name.starts_with(p)) && t.kind == Kind::Native,
            _ => t.name == base || (NATIVE_PREFIXES.contains(&base) && t.kind == Kind::Native && t.name.starts_with(base)),
        })
        .collect()
}

/// The task running the tests of the source set `file` is in: `allTests` for
/// common code, the covered targets' `<target>Test` otherwise. `None` for a
/// file outside a multiplatform module, or a source set no declared target
/// covers.
pub fn file_task(root: &Path, file: &Path) -> Option<ProjectTask> {
    let located = locate(root, file)?;
    let build = located.build(root);
    let Located { module: dir, set } = located;
    let base = set.strip_suffix("Main").or_else(|| set.strip_suffix("Test"))?;
    let declared = targets(&build);
    let names: Vec<String> = if base == "common" {
        vec!["allTests".to_string()]
    } else {
        covered(base, &declared).iter().map(|t| format!("{}Test", t.name)).collect()
    };
    if names.is_empty() {
        return None;
    }
    let relative = dir.strip_prefix(root).ok()?;
    let path: String = relative.iter().filter_map(|p| p.to_str()).map(|p| format!(":{p}")).collect();
    Some(build_task(root, &dir, &path, &names, &declared))
}

#[cfg(test)]
#[path = "tasks_test.rs"]
mod tasks_test;
