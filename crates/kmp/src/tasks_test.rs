use super::*;

#[test]
fn native_targets_also_offer_to_link_a_debug_executable() {
    let found = targets("kotlin { jvm(); iosArm64(); js() }");
    assert_eq!(
        task_names(&found),
        ["allTests", "jvmTest", "linkDebugExecutableIosArm64", "jsTest"]
    );
}

fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| {
        let file = dir.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    write("build.gradle.kts", "plugins { kotlin(\"jvm\") }\n");
    write("shared/build.gradle.kts", "plugins { kotlin(\"multiplatform\") }\nkotlin { jvm(); iosArm64() }\n");
    write("androidApp/build.gradle.kts", "plugins { kotlin(\"android\") }\n");
    write("build/shared/build.gradle.kts", "plugins { kotlin(\"multiplatform\") }\nkotlin { jvm() }\n");
    dir
}

#[test]
fn every_multiplatform_module_lists_its_tasks_with_its_gradle_path() {
    let dir = project();
    let labels: Vec<String> = project_tasks(dir.path()).into_iter().map(|t| t.label).collect();
    assert_eq!(
        labels,
        [
            "Gradle: :shared:allTests",
            "Gradle: :shared:jvmTest",
            "Gradle: :shared:linkDebugExecutableIosArm64",
        ]
    );
}

#[test]
fn the_root_module_needs_no_project_path_and_tasks_run_from_the_root() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("build.gradle.kts"), "plugins { kotlin(\"multiplatform\") }\nkotlin { jvm() }\n").unwrap();
    let tasks = project_tasks(dir.path());
    assert_eq!(tasks[1].label, "Gradle: jvmTest");
    assert_eq!(tasks[1].command.args, ["--console=plain", "jvmTest"]);
    assert_eq!(tasks[1].command.cwd, dir.path());
}

#[test]
fn the_projects_wrapper_is_used_when_it_has_one() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("build.gradle.kts"), "plugins { kotlin(\"multiplatform\") }\n").unwrap();
    let wrapper = dir.path().join(if cfg!(windows) { "gradlew.bat" } else { "gradlew" });
    assert_ne!(gradle_program(dir.path()), wrapper, "no wrapper yet");
    std::fs::write(&wrapper, "").unwrap();
    assert_eq!(gradle_program(dir.path()), wrapper);
}

#[test]
fn a_project_with_no_multiplatform_module_has_no_tasks() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("build.gradle.kts"), "plugins { kotlin(\"jvm\") }\n").unwrap();
    assert!(project_tasks(dir.path()).is_empty());
}

#[test]
fn test_tasks_name_the_directories_they_report_into() {
    let dir = project();
    let tasks = project_tasks(dir.path());
    let reports = dir.path().join("shared/build/test-results");
    let by_label = |label: &str| tasks.iter().find(|t| t.label == label).unwrap();

    assert_eq!(by_label("Gradle: :shared:jvmTest").report_dirs, [reports.join("jvmTest")]);
    assert_eq!(by_label("Gradle: :shared:allTests").report_dirs, [reports.join("jvmTest")]);
    assert!(by_label("Gradle: :shared:linkDebugExecutableIosArm64").report_dirs.is_empty());
}

fn module_with(targets: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("build.gradle.kts"),
        format!("plugins {{ kotlin(\"multiplatform\") }}\nkotlin {{ {targets} }}\n"),
    )
    .unwrap();
    dir
}

fn file_task_args(dir: &tempfile::TempDir, relative: &str) -> Option<Vec<String>> {
    file_task(dir.path(), &dir.path().join(relative)).map(|t| t.command.args[1..].to_vec())
}

#[test]
fn common_code_runs_every_targets_tests() {
    let dir = module_with("jvm(); iosArm64()");
    assert_eq!(file_task_args(&dir, "src/commonMain/kotlin/A.kt").unwrap(), ["allTests"]);
    assert_eq!(file_task_args(&dir, "src/commonTest/kotlin/A.kt").unwrap(), ["allTests"]);
}

#[test]
fn a_platform_file_runs_that_platforms_tests() {
    let dir = module_with("jvm(); iosArm64(); iosX64()");
    assert_eq!(file_task_args(&dir, "src/jvmMain/kotlin/A.kt").unwrap(), ["jvmTest"]);
    assert_eq!(file_task_args(&dir, "src/jvmTest/kotlin/A.kt").unwrap(), ["jvmTest"]);
}

#[test]
fn an_intermediate_source_set_runs_the_tests_of_the_targets_it_groups() {
    let dir = module_with("jvm(); iosArm64(); iosX64(); linuxX64()");
    assert_eq!(file_task_args(&dir, "src/iosMain/kotlin/A.kt").unwrap(), ["iosX64Test"]);
    assert_eq!(file_task_args(&dir, "src/nativeMain/kotlin/A.kt").unwrap(), ["iosX64Test", "linuxX64Test"]);
    assert_eq!(file_task_args(&dir, "src/appleMain/kotlin/A.kt").unwrap(), ["iosX64Test"]);
}

#[test]
fn no_task_for_a_source_set_no_target_covers_or_a_file_outside_a_module() {
    let dir = module_with("jvm()");
    assert_eq!(file_task_args(&dir, "src/iosMain/kotlin/A.kt"), None);
    assert_eq!(file_task_args(&dir, "src/jvmMain/resources/a.txt").unwrap(), ["jvmTest"]);
    assert_eq!(file_task_args(&dir, "README.md"), None);
}

#[test]
fn a_submodule_file_gets_a_task_with_its_project_path() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("shared")).unwrap();
    std::fs::write(
        dir.path().join("shared/build.gradle.kts"),
        "plugins { kotlin(\"multiplatform\") }\nkotlin { jvm() }\n",
    )
    .unwrap();
    let task = file_task(dir.path(), &dir.path().join("shared/src/jvmTest/kotlin/A.kt")).unwrap();
    assert_eq!(task.label, "Gradle: :shared:jvmTest");
    assert_eq!(task.report_dirs, [dir.path().join("shared/build/test-results/jvmTest")]);
}

#[test]
fn a_js_target_with_a_browser_offers_its_development_server() {
    let found = targets("kotlin {\n    js(IR) {\n        browser {\n        }\n    }\n    wasmJs { nodejs() }\n    jvm()\n}\n");
    assert_eq!(
        task_names(&found),
        ["allTests", "jsTest", "jsBrowserDevelopmentRun", "wasmJsTest", "jvmTest"]
    );
}

#[test]
fn a_browser_call_outside_a_js_target_is_not_attributed_to_it() {
    let found = targets("kotlin {\n    js()\n    jvm()\n    browser()\n}\n");
    assert_eq!(task_names(&found), ["allTests", "jsTest", "jvmTest"]);
}

#[test]
fn android_native_targets_are_native_ones_unlike_the_android_target() {
    let found = targets("kotlin { androidTarget(); androidNativeArm64(); androidNativeX64() }");
    assert_eq!(
        task_names(&found),
        [
            "allTests",
            "testDebugUnitTest",
            "linkDebugExecutableAndroidNativeArm64",
            "linkDebugExecutableAndroidNativeX64",
        ]
    );
    assert_eq!(covered("androidNative", &found).len(), 2);
}

/// Checked against Kotlin 2.4.0: `jsTest` itself writes no report.
#[test]
fn a_js_targets_tests_are_reported_by_its_environments() {
    let dir = module_with("jvm(); js { nodejs(); browser() }");
    let reports = |label: &str| {
        let task = project_tasks(dir.path()).into_iter().find(|t| t.label == label).unwrap();
        task.report_dirs.iter().map(|d| d.file_name().unwrap().to_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    assert_eq!(reports("Gradle: jsTest"), ["jsNodeTest", "jsBrowserTest"]);
    assert_eq!(reports("Gradle: allTests"), ["jvmTest", "jsNodeTest", "jsBrowserTest"]);
}

/// The build that registers a plugin names it, and what the plugin applies.
#[test]
fn the_build_that_makes_the_plugins_offers_no_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| {
        let file = dir.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    write("settings.gradle.kts", "pluginManagement { includeBuild(\"build-logic\") }\ninclude(\":shared\")\n");
    write(
        "build-logic/build.gradle.kts",
        "plugins { `kotlin-dsl` }\ngradlePlugin.plugins.register(\"library\") {\n    id = \"app.library\"\n    implementationClass = \"LibraryPlugin\"\n}\n",
    );
    write(
        "build-logic/src/main/kotlin/LibraryPlugin.kt",
        "class LibraryPlugin : Plugin<Project> {\n    // applies \"org.jetbrains.kotlin.multiplatform\"\n    val id = \"org.jetbrains.kotlin.multiplatform\"\n    fun targets() { jvm() }\n}\n",
    );
    write("shared/build.gradle.kts", "plugins { id(\"app.library\") }\n");
    let labels: Vec<String> = project_tasks(dir.path()).into_iter().map(|task| task.label).collect();
    assert_eq!(labels, ["Gradle: :shared:allTests", "Gradle: :shared:jvmTest"]);
}

#[test]
fn an_android_source_set_runs_the_tests_that_need_no_device() {
    let dir = module_with("androidTarget(); jvm(\"desktop\")");
    for set in ["androidMain", "androidUnitTest"] {
        assert_eq!(file_task_args(&dir, &format!("src/{set}/kotlin/A.kt")).unwrap(), ["testDebugUnitTest"], "{set}");
    }
    assert_eq!(file_task_args(&dir, "src/androidInstrumentedTest/kotlin/A.kt"), None);
    let library = module_with("android { withHostTest { } }");
    assert_eq!(file_task_args(&library, "src/androidHostTest/kotlin/A.kt").unwrap(), ["testAndroidHostTest"]);
}

#[test]
fn a_build_file_marks_the_lines_that_run_tests() {
    let build = "plugins { kotlin(\"multiplatform\") }\nkotlin {\n    jvm()\n    iosArm64()\n}\n";
    let marked: Vec<(usize, String)> =
        task_targets(Path::new("/p/shared/build.gradle.kts"), build).into_iter().map(|target| (target.line, target.label)).collect();
    assert_eq!(marked, [(1, "allTests".to_string()), (2, "jvmTest".to_string())]);
    assert!(task_targets(Path::new("/p/shared/src/jvmMain/kotlin/Build.kt"), build).is_empty());
}

fn marked(kind: RunKind, entry_point: &str) -> RunTarget {
    RunTarget { line: 0, kind, entry_point: entry_point.to_string(), label: String::new() }
}

#[test]
fn a_marked_line_runs_its_task_in_the_module_of_the_file() {
    let dir = project();
    let task = target_task(dir.path(), &dir.path().join("shared/build.gradle.kts"), &marked(RunKind::Task, "allTests")).unwrap();
    assert_eq!(task.command.args, ["--console=plain", ":shared:allTests"]);
    assert_eq!(task.report_dirs, [dir.path().join("shared/build/test-results/jvmTest")]);
}

/// The JVM extension runs its own; the tests of the other targets are not in the
/// task it runs, which then passed with none run.
#[test]
fn a_test_the_jvm_does_not_run_goes_to_the_task_of_its_target() {
    let run = |targets: &str, set: &str, filter: &str| {
        let dir = module_with(targets);
        let file = dir.path().join(format!("src/{set}/kotlin/ATest.kt"));
        let task = target_task(dir.path(), &file, &marked(RunKind::SingleTest, filter))?;
        assert!(!task.report_dirs.is_empty());
        Some(task.command.args[1..].join(" "))
    };
    let all = "jvm(); js { nodejs() }; iosX64(); iosArm64(); androidTarget()";
    assert_eq!(run(all, "jvmTest", "a.ATest#b"), None);
    assert_eq!(run(all, "commonTest", "a.ATest#b"), None);
    assert_eq!(run(all, "jsTest", "a.ATest#b").unwrap(), "jsNodeTest --tests a.ATest.b");
    assert_eq!(run(all, "iosTest", "a.ATest$In#b,a.C").unwrap(), "iosX64Test --tests a.ATest.In.b --tests a.C");
    assert_eq!(run(all, "androidUnitTest", "a.ATest").unwrap(), "testDebugUnitTest --tests a.ATest");
    assert_eq!(run("iosArm64()", "iosTest", "a.ATest"), None, "it runs on a device only");
    assert_eq!(run("androidTarget(); iosX64()", "commonTest", "a.ATest").unwrap(), "testDebugUnitTest --tests a.ATest");
    assert_eq!(run("js { nodejs() }; linuxX64()", "commonTest", "a.A").unwrap(), "jsNodeTest --tests a.A linuxX64Test --tests a.A");
    let ordinary = tempfile::tempdir().unwrap();
    assert!(target_task(ordinary.path(), &ordinary.path().join("src/test/kotlin/A.kt"), &marked(RunKind::Test, "A")).is_none());
}
