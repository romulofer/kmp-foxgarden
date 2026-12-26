use super::*;




fn module() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("build.gradle.kts"), "plugins { kotlin(\"multiplatform\") }").unwrap();
    for (path, text) in [
        ("src/commonMain/kotlin/Platform.kt", "expect fun platformName(): String\nexpect class Clock\n"),
        ("src/jvmMain/kotlin/Platform.jvm.kt", "actual fun platformName(): String = \"jvm\"\nactual class Clock\n"),
        ("src/iosMain/kotlin/p/Platform.ios.kt", "actual fun platformName(): String = \"ios\"\n"),
        ("src/jvmMain/kotlin/Other.kt", "actual fun somethingElse() {}\n"),
    ] {
        let file = dir.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    dir
}

fn counterparts_at(dir: &tempfile::TempDir, relative: &str, needle: &str) -> Vec<Counterpart> {
    let file = dir.path().join(relative);
    let source = std::fs::read_to_string(&file).unwrap();
    let byte = source.find(needle).unwrap();
    counterparts(dir.path(), &file, &source, byte)
}

#[test]
fn an_expect_lists_every_actual_with_its_source_set() {
    let dir = module();
    let found = counterparts_at(&dir, "src/commonMain/kotlin/Platform.kt", "platformName");
    let labels: Vec<&str> = found.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["iosMain", "jvmMain"]);
    assert!(found[1].path.ends_with("src/jvmMain/kotlin/Platform.jvm.kt"));
    assert_eq!(found[1].byte_offset, "actual fun ".len());
}

#[test]
fn an_actual_leads_back_to_its_expect() {
    let dir = module();
    let found = counterparts_at(&dir, "src/jvmMain/kotlin/Platform.jvm.kt", "Clock");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].label, "commonMain");
    assert_eq!(found[0].byte_offset, "expect fun platformName(): String\nexpect class ".len());
}

#[test]
fn a_caret_anywhere_on_the_line_counts() {
    let dir = module();
    let found = counterparts_at(&dir, "src/commonMain/kotlin/Platform.kt", "String");
    assert_eq!(found.len(), 2);
}

#[test]
fn nothing_for_a_line_without_one_or_a_declaration_with_no_counterpart() {
    let dir = module();
    assert!(counterparts_at(&dir, "src/jvmMain/kotlin/Other.kt", "somethingElse").is_empty());
    let file = dir.path().join("src/commonMain/kotlin/Platform.kt");
    assert!(counterparts(dir.path(), &file, "val x = 1\n", 3).is_empty());
}

#[test]
fn files_outside_a_multiplatform_module_have_none() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("build.gradle.kts"), "plugins { kotlin(\"jvm\") }").unwrap();
    let file = dir.path().join("src/main/kotlin/A.kt");
    assert!(counterparts(dir.path(), &file, "expect fun a()\n", 0).is_empty());
}

#[test]
fn an_expect_nothing_fulfils_is_flagged_on_its_name() {
    let dir = module();
    let file = dir.path().join("src/commonMain/kotlin/Extra.kt");
    let source = "expect fun platformName(): String\nexpect class Lonely\n";
    let found = missing_actuals(dir.path(), &file, source);
    assert_eq!(found.len(), 1, "platformName has actuals, Lonely has none");
    assert_eq!(&source[found[0].range.clone()], "Lonely");
    assert_eq!(found[0].severity, ProblemSeverity::Warning);
    assert_eq!(found[0].message, "expect 'Lonely' has no actual declaration");
}

#[test]
fn files_without_an_expect_or_outside_a_module_are_not_flagged() {
    let dir = module();
    let file = dir.path().join("src/jvmMain/kotlin/Platform.jvm.kt");
    assert!(missing_actuals(dir.path(), &file, "actual fun a() {}\n").is_empty());
    let plain = tempfile::tempdir().unwrap();
    std::fs::write(plain.path().join("build.gradle.kts"), "plugins { kotlin(\"jvm\") }").unwrap();
    let file = plain.path().join("src/main/kotlin/A.kt");
    assert!(missing_actuals(plain.path(), &file, "expect fun a()\n").is_empty());
}

#[test]
fn declaration_lines_are_the_expect_and_actual_ones() {
    let source = "package p\n\nexpect fun a(): Int\nfun plain() {}\nprivate actual class B\nval expected = 1\n";
    assert_eq!(declaration_lines(source), vec![2, 4]);
    assert!(declaration_lines("fun main() {}\n").is_empty());
}

fn targeted_module(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("build.gradle.kts"),
        "plugins { kotlin(\"multiplatform\") }\nkotlin {\n    jvm()\n    iosArm64()\n    iosX64()\n    linuxX64()\n}\n",
    )
    .unwrap();
    for (path, text) in files {
        let file = dir.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    dir
}

fn messages(dir: &tempfile::TempDir) -> Vec<String> {
    let file = dir.path().join("src/commonMain/kotlin/Platform.kt");
    let source = std::fs::read_to_string(&file).unwrap();
    missing_actuals(dir.path(), &file, &source).into_iter().map(|d| d.message).collect()
}

#[test]
fn an_expect_names_the_targets_that_lack_an_actual() {
    let dir = targeted_module(&[
        ("src/commonMain/kotlin/Platform.kt", "expect fun name(): String\n"),
        ("src/jvmMain/kotlin/Platform.jvm.kt", "actual fun name(): String = \"jvm\"\n"),
        ("src/iosArm64Main/kotlin/Platform.ios.kt", "actual fun name(): String = \"ios\"\n"),
    ]);
    assert_eq!(messages(&dir), vec!["expect 'name' has no actual for iosX64, linuxX64"]);
}

#[test]
fn an_actual_in_an_intermediate_set_serves_the_targets_it_groups() {
    let dir = targeted_module(&[
        ("src/commonMain/kotlin/Platform.kt", "expect fun name(): String\n"),
        ("src/jvmMain/kotlin/Platform.jvm.kt", "actual fun name(): String = \"jvm\"\n"),
        ("src/iosMain/kotlin/Platform.ios.kt", "actual fun name(): String = \"ios\"\n"),
        ("src/linuxX64Main/kotlin/Platform.linux.kt", "actual fun name(): String = \"linux\"\n"),
    ]);
    assert!(messages(&dir).is_empty());
}

#[test]
fn a_native_set_serves_every_native_target_but_not_the_jvm() {
    let dir = targeted_module(&[
        ("src/commonMain/kotlin/Platform.kt", "expect fun name(): String\n"),
        ("src/nativeMain/kotlin/Platform.native.kt", "actual fun name(): String = \"native\"\n"),
    ]);
    assert_eq!(messages(&dir), vec!["expect 'name' has no actual for jvm"]);
}

#[test]
fn an_actual_in_a_set_no_declared_target_matches_is_not_second_guessed() {
    let dir = targeted_module(&[
        ("src/commonMain/kotlin/Platform.kt", "expect fun name(): String\n"),
        ("src/androidMain/kotlin/Platform.android.kt", "actual fun name(): String = \"android\"\n"),
    ]);
    assert!(messages(&dir).is_empty());
}

#[test]
fn an_android_target_needs_an_actual_too() {
    let dir = targeted_module(&[
        ("src/commonMain/kotlin/Platform.kt", "expect fun name(): String\n"),
        ("src/desktopMain/kotlin/Platform.jvm.kt", "actual fun name(): String = \"jvm\"\n"),
    ]);
    let build = |plugin: &str| std::fs::write(dir.path().join("build.gradle.kts"), format!("plugins {{ {plugin} }}\nkotlin {{ androidTarget(); jvm(\"desktop\") }}\n")).unwrap();
    build("kotlin(\"multiplatform\")");
    assert_eq!(messages(&dir), vec!["expect 'name' has no actual for android"]);
    // A set of the project's own that both use.
    std::fs::create_dir_all(dir.path().join("src/jvmCommon/kotlin")).unwrap();
    std::fs::write(dir.path().join("src/jvmCommon/kotlin/Platform.kt"), "actual fun name(): String = \"both\"\n").unwrap();
    assert!(messages(&dir).is_empty());
}

fn definitions_at(dir: &tempfile::TempDir, relative: &str, needle: &str) -> Vec<Counterpart> {
    let file = dir.path().join(relative);
    let source = std::fs::read_to_string(&file).unwrap();
    expect_definitions(dir.path(), &file, &source, source.find(needle).unwrap() + 1)
}

#[test]
fn a_call_to_an_expect_resolves_to_its_declaration() {
    let dir = module();
    std::fs::write(
        dir.path().join("src/jvmMain/kotlin/Use.kt"),
        "fun use() = platformName().length\n",
    )
    .unwrap();
    let found = definitions_at(&dir, "src/jvmMain/kotlin/Use.kt", "platformName");
    assert_eq!(found.len(), 1);
    assert!(found[0].path.ends_with("src/commonMain/kotlin/Platform.kt"));
    assert_eq!(found[0].label, "commonMain");
}

#[test]
fn the_declaration_under_the_caret_is_not_its_own_definition() {
    let dir = module();
    assert!(definitions_at(&dir, "src/commonMain/kotlin/Platform.kt", "platformName").is_empty());
}

#[test]
fn an_identifier_naming_no_expect_has_no_definition_here() {
    let dir = module();
    std::fs::write(dir.path().join("src/jvmMain/kotlin/Use.kt"), "fun use() = somethingElse()\n").unwrap();
    assert!(definitions_at(&dir, "src/jvmMain/kotlin/Use.kt", "somethingElse").is_empty());
}

#[test]
fn identifier_at_finds_the_word_around_a_byte() {
    assert_eq!(identifier_at("a = foo_1(x)", 6), Some("foo_1"));
    assert_eq!(identifier_at("a = foo_1(x)", 9), Some("foo_1"), "just past the end still names it");
    assert_eq!(identifier_at("  ", 1), None);
}



#[test]
fn an_overload_jumps_only_to_the_actual_with_its_parameter_types() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("build.gradle.kts"), "plugins { kotlin(\"multiplatform\") }\nkotlin { jvm() }").unwrap();
    for (path, text) in [
        ("src/commonMain/kotlin/Platform.kt", "expect fun show(value: Int)\nexpect fun show(value: String)\n"),
        ("src/jvmMain/kotlin/Platform.jvm.kt", "actual fun show(v: Int) {}\n"),
    ] {
        let file = dir.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    assert_eq!(counterparts_at(&dir, "src/commonMain/kotlin/Platform.kt", "show(value: Int)").len(), 1);
    assert!(counterparts_at(&dir, "src/commonMain/kotlin/Platform.kt", "show(value: String)").is_empty());
    assert_eq!(messages(&dir), ["expect 'show' has no actual declaration"]);
}

const CLOCK: &str = "expect class Clock {\n    fun now(): Long\n    fun zone(): String\n}\nexpect fun now(): Long\n";

#[test]
fn a_member_of_an_actual_class_leads_to_the_member_of_its_expect_class() {
    let dir = targeted_module(&[
        ("src/commonMain/kotlin/Platform.kt", CLOCK),
        ("src/jvmMain/kotlin/Platform.jvm.kt", "actual class Clock {\n    actual fun now(): Long = 0\n    actual fun zone(): String = \"\"\n}\nactual fun now(): Long = 1\n"),
    ]);
    let found = counterparts_at(&dir, "src/jvmMain/kotlin/Platform.jvm.kt", "now(): Long = 0");
    assert_eq!(found.len(), 1, "the member, not the top-level now: {found:?}");
    assert_eq!(found[0].byte_offset, CLOCK.find("now").unwrap());
    let back = counterparts_at(&dir, "src/commonMain/kotlin/Platform.kt", "fun zone");
    assert_eq!(back.len(), 1);
    assert_eq!(declaration_lines(CLOCK), vec![0, 1, 2, 4], "the members are marked too");
}

#[test]
fn a_member_missing_from_an_actual_class_is_flagged_only_where_the_class_exists() {
    let dir = targeted_module(&[
        ("src/commonMain/kotlin/Platform.kt", CLOCK),
        ("src/jvmMain/kotlin/Platform.jvm.kt", "actual class Clock {\n    actual fun now(): Long = 0\n}\nactual fun now(): Long = 1\n"),
        ("src/nativeMain/kotlin/Platform.native.kt", "actual fun now(): Long = 2\n"),
    ]);
    assert_eq!(messages(&dir), ["expect 'Clock' has no actual for iosArm64, iosX64, linuxX64", "expect 'Clock.zone' has no actual declaration"]);
}

#[test]
fn an_actual_typealias_fulfils_the_class_and_its_members() {
    let dir = targeted_module(&[
        ("src/commonMain/kotlin/Platform.kt", CLOCK),
        ("src/jvmMain/kotlin/Platform.jvm.kt", "actual typealias Clock = java.time.Clock\nactual fun now(): Long = 1\n"),
        ("src/nativeMain/kotlin/Platform.native.kt", "actual typealias Clock = NativeClock\nactual fun now(): Long = 2\n"),
    ]);
    assert!(messages(&dir).is_empty(), "{:?}", messages(&dir));
}

#[test]
fn a_companions_members_are_asked_of_the_targets_whose_class_has_one() {
    let expect = "expect class Clock {\n    companion object {\n        fun create(): Clock\n        val zone: String\n    }\n}\n";
    let full = "actual class Clock {\n    actual companion object {\n        actual fun create() = Clock()\n        actual val zone = \"\"\n    }\n}\n";
    let dir = targeted_module(&[
        ("src/commonMain/kotlin/Platform.kt", expect),
        ("src/jvmMain/kotlin/Clock.jvm.kt", full),
        ("src/iosMain/kotlin/Clock.ios.kt", &full.replace("        actual val zone = \"\"\n", "")),
        ("src/linuxX64Main/kotlin/Clock.linux.kt", "actual class Clock\n"),
    ]);
    assert_eq!(
        messages(&dir),
        ["expect 'Clock.Companion' has no actual for linuxX64", "expect 'Clock.Companion.zone' has no actual for iosArm64, iosX64"]
    );
    let found = counterparts_at(&dir, "src/commonMain/kotlin/Platform.kt", "create");
    assert_eq!(found.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["iosMain", "jvmMain"]);
}
