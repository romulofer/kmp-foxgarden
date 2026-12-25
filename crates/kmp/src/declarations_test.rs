use super::*;

fn names(source: &str) -> Vec<(Role, String)> {
    declarations(source).into_iter().map(|d| (d.role, d.name)).collect()
}

#[test]
fn reads_the_role_and_name_of_every_kind_of_declaration() {
    let source = "\
expect class Platform
expect fun platformName(): String
expect val cores: Int
expect interface Clock
expect object Registry
expect fun interface Handler
expect annotation class Marker
expect enum class Mode
expect fun <T> List<T>.firstOrDefault(default: T): T
expect fun String?.shout(): String
internal actual suspend inline fun fetch(): Unit = TODO()
@Suppress(\"X\") actual typealias Id = Long
";
    let found: Vec<String> = names(source).into_iter().map(|(_, name)| name).collect();
    assert_eq!(
        found,
        ["Platform", "platformName", "cores", "Clock", "Registry", "Handler", "Marker", "Mode", "firstOrDefault", "shout", "fetch", "Id"]
    );
    assert_eq!(names(source)[10].0, Role::Actual);
    assert_eq!(names(source)[0].0, Role::Expect);
}

#[test]
fn ignores_lines_that_merely_mention_the_words() {
    let source = "val expect = 1\n// expect fun a()\nfun actualValue() {}\nprintln(\"actual fun b()\")\nclass Actual\n";
    assert!(names(source).is_empty());
}

#[test]
fn the_name_offset_points_at_the_name() {
    let source = "package p\n\nexpect fun greet(): String\n";
    let declaration = &declarations(source)[0];
    assert_eq!(&source[declaration.name_byte..declaration.name_byte + 5], "greet");
}

#[test]
fn parameter_types_ignore_names_defaults_and_spacing() {
    assert_eq!(parameter_types("(a: Int, b : List<Map<String, Int>> = emptyList())"), Some(vec!["Int".into(), "List<Map<String,Int>>".into()]));
    assert_eq!(parameter_types("(f: (Int, Int) -> Unit)"), Some(vec!["(Int,Int)->Unit".into()]));
    assert_eq!(parameter_types("()"), Some(vec![]));
    assert_eq!(parameter_types("(a: Int,"), None);
    assert_eq!(parameter_types(": Int"), None);
}

#[test]
fn overloads_pair_by_parameter_types() {
    let expect = line("expect fun show(value: Int)\n").unwrap();
    let same = line("actual fun show(v: Int) {}\n").unwrap();
    let other = line("actual fun show(v: String) {}\n").unwrap();
    let unknown = line("actual fun show(\n").unwrap();
    assert!(expect.pairs_with(&same));
    assert!(!expect.pairs_with(&other));
    assert!(expect.pairs_with(&unknown), "an unreadable list is matched by name alone");
}

fn line(text: &str) -> Option<Declaration> {
    declaration_in(text, 0, text.len(), None, Vec::new())
}

#[test]
fn a_parameter_list_over_several_lines_is_read() {
    let source = "expect fun show(\n    value: Int,\n    label: String = \"\",\n): Unit\n";
    assert_eq!(declarations(source)[0].parameters, Some(vec!["Int".to_string(), "String".to_string()]));
}

#[test]
fn comments_and_strings_hide_what_they_hold() {
    let source = "/*\nexpect fun a()\n*/\nval s = \"\"\"\nactual fun b()\n\"\"\"\nval t = \"${ \"{\" }\"\nexpect fun c()\n";
    assert_eq!(names(source), [(Role::Expect, "c".to_string())]);
}

#[test]
fn members_of_an_expect_class_are_expects_inside_it() {
    let source = "expect class Clock(zone: String) {\n    fun now(): Long\n    val zone: String\n}\nfun helper() {\n    val expect = 1\n}\nexpect fun now(): Long\n";
    let found: Vec<(Role, String, Vec<String>)> = declarations(source).into_iter().map(|d| (d.role, d.name, d.container)).collect();
    let clock = vec!["Clock".to_string()];
    assert_eq!(
        found,
        [
            (Role::Expect, "Clock".to_string(), vec![]),
            (Role::Expect, "now".to_string(), clock.clone()),
            (Role::Expect, "zone".to_string(), clock),
            (Role::Expect, "now".to_string(), vec![]),
        ]
    );
}

#[test]
fn an_actual_class_names_only_its_actual_members_and_a_body_hides_its_locals() {
    let source = "actual class Clock actual constructor(zone: String) : Base(\n    zone,\n) {\n    actual fun now(): Long = 0\n    fun extra() {\n        actual fun not() {}\n    }\n}\n";
    let found: Vec<(String, Vec<String>)> = declarations(source).into_iter().map(|d| (d.name, d.container)).collect();
    assert_eq!(found, [("Clock".to_string(), vec![]), ("now".to_string(), vec!["Clock".to_string()])]);
}

#[test]
fn a_bodyless_class_does_not_adopt_the_next_block() {
    let source = "expect class Marker
fun build() {
    fun inner() {}
}
";
    assert_eq!(names(source), [(Role::Expect, "Marker".to_string())]);
}

#[test]
fn members_pair_only_within_the_same_class() {
    let source = "expect class A {\n    fun f()\n}\nexpect fun f()\n";
    let found = declarations(source);
    assert!(!found[1].pairs_with(&found[2]));
    assert_eq!(found[1].qualified_name(), "A.f");
}

/// Kotlin calls it `Companion`, and its members are the class's to `actual`ize.
#[test]
fn the_members_of_a_companion_without_a_name_are_expects_inside_it() {
    let source = "expect class Clock {\n    companion object {\n        fun create(): Clock\n    }\n    object Zones {\n        val utc: String\n    }\n}\n";
    let found: Vec<String> = declarations(source).iter().map(Declaration::qualified_name).collect();
    assert_eq!(found, ["Clock", "Clock.Companion", "Clock.Companion.create", "Clock.Zones", "Clock.Zones.utc"]);
    let companion = &declarations(source)[1];
    assert_eq!(&source[companion.name_byte..companion.name_byte + companion.name.len()], "companion");

    let actual = "actual class Clock {\n    actual companion object : Factory {\n        actual fun create(): Clock = Clock()\n        fun other() {}\n    }\n}\n";
    let found = declarations(actual);
    assert_eq!(found.iter().map(Declaration::qualified_name).collect::<Vec<_>>(), ["Clock", "Clock.Companion", "Clock.Companion.create"]);
    assert!(found[2].pairs_with(&declarations(source)[2]));

    // One that is no `actual`'s own: nothing in it is.
    let own = "actual class Clock {\n    companion object {\n        fun create() {}\n    }\n}\n";
    assert_eq!(declarations(own).len(), 1);
}
