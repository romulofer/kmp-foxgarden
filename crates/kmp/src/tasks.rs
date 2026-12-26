//! Per-target Gradle tasks (`PLAN.md` Track 30 Phase 3).
//!
//! A multiplatform module declares its targets in the build file
//! (`jvm()`, `js(IR)`, `iosArm64()`), and Gradle derives a task set from each:
//! `jvmTest`, `linkDebugExecutableIosArm64`, plus the module-wide `allTests`.
//! The tasks are read from the build file's text, not from a Gradle run, so
//! listing them is cheap enough to do when the command palette opens. They
//! run through the project's own Gradle wrapper.

use std::path::{Path, PathBuf};

use fg_extension::{CommandSpec, ProjectTask, RunKind, RunTarget};
use foxgarden_gradle_logic::{BuildLogic, Kind, NATIVE_PREFIXES, Target, capitalized, is_build_file, targets, test_task_lines};

use crate::source_set::{Located, locate};

/// Directories a module is not looked for in.
const SKIPPED: [&str; 7] = [".git", ".gradle", ".idea", "build", "node_modules", "out", "target"];

/// How far below the project root a module is looked for: the root itself
/// and one level of subprojects (`shared`, `composeApp`), then one more for
/// `libs/core`-style layouts.
const MAX_DEPTH: usize = 2;

/// The task names a module with `targets` offers, `allTests` first.
fn task_names(targets: &[Target]) -> Vec<String> {
    let mut names = vec!["allTests".to_string()];
    for target in targets {
        names.extend(target.test_task().map(str::to_string));
        if target.kind == Kind::Native {
            names.push(format!("linkDebugExecutable{}", capitalized(&target.name)));
        }
        if target.has_browser() {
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

/// The task `name` of the module at `path`. The root's needs no path.
fn in_module(path: &str, name: &str) -> String {
    if path.is_empty() { name.to_string() } else { format!("{path}:{name}") }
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
        let task = in_module(path, name);
        if name == "allTests" {
            report_dirs.extend(declared.iter().flat_map(Target::reporting_tasks).map(|task| results.join(task)));
        } else if let Some(target) = declared.iter().find(|t| t.test_task() == Some(name)) {
            report_dirs.extend(target.reporting_tasks().into_iter().map(|task| results.join(task)));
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
            // Its test source sets are called by where they run.
            "android" | "androidUnit" | "androidHost" => t.kind == Kind::Android,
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
        covered(base, &declared).iter().filter_map(|t| t.test_task().map(str::to_string)).collect()
    };
    if names.is_empty() {
        return None;
    }
    let path = BuildLogic::new(root).project_path(&dir)?;
    Some(build_task(root, &dir, &path, &names, &declared))
}

/// The lines of a module's build file that a ▶ runs tests from: `kotlin { }` and
/// each target that has any.
pub fn task_targets(file: &Path, source: &str) -> Vec<RunTarget> {
    if !is_build_file(file) {
        return Vec::new();
    }
    let lines = test_task_lines(source).into_iter();
    lines.map(|(line, task)| RunTarget { line, kind: RunKind::Task, entry_point: task.clone(), label: task }).collect()
}

/// The task that a ▶ on `target` in `file` runs: one of [`task_targets`], or some
/// tests in a source set that the JVM does not run.
pub fn target_task(root: &Path, file: &Path, target: &RunTarget) -> Option<ProjectTask> {
    if target.kind == RunKind::Task {
        let dir = file.parent()?;
        let logic = BuildLogic::new(root);
        let declared = targets(&logic.multiplatform_build(dir)?);
        return Some(build_task(root, dir, &logic.project_path(dir)?, std::slice::from_ref(&target.entry_point), &declared));
    }
    let located = locate(root, file)?;
    let declared = targets(&located.build(root));
    let base = located.set.strip_suffix("Main").or_else(|| located.set.strip_suffix("Test"))?;
    let covered = covered(base, &declared);
    if covered.iter().any(|target| target.kind == Kind::Jvm) {
        return None;
    }
    // Common tests are run once, where that is quickest.
    let android = covered.iter().find(|target| base == "common" && target.kind == Kind::Android);
    let tasks: Vec<String> = match android {
        Some(android) => android.filtered_test_task().into_iter().collect(),
        None => covered.iter().filter_map(|target| target.filtered_test_task()).collect(),
    };
    let path = BuildLogic::new(root).project_path(&located.module)?;
    (!tasks.is_empty()).then(|| filtered_task(root, &located.module, &path, &tasks, &target.entry_point))
}

/// The task running those tests of `tasks` that `filter` names, as the JVM
/// extension writes it: `app.ClockTest#ticks,app.OtherTest`.
fn filtered_task(root: &Path, dir: &Path, path: &str, tasks: &[String], filter: &str) -> ProjectTask {
    let results = dir.join("build").join("test-results");
    let mut command = CommandSpec::new(gradle_program(root), root).arg("--console=plain");
    for task in tasks {
        command = command.arg(in_module(path, task));
        for test in filter.split(',') {
            // A nested class is written with a dot outside of the JVM.
            command = command.arg("--tests").arg(test.replace(['#', '$'], "."));
        }
    }
    let label = format!("Gradle: {}", command.args[1..].join(" "));
    ProjectTask { label, command, report_dirs: tasks.iter().map(|task| results.join(task)).collect() }
}

#[cfg(test)]
#[path = "tasks_test.rs"]
mod tasks_test;
