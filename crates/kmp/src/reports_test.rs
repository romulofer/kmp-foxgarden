use super::*;

const REPORT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuite name="app.GreeterTest" tests="3" skipped="1" failures="1" errors="0">
  <testcase name="greets()" classname="app.GreeterTest" time="0.01"/>
  <testcase name="shouts" classname="app.GreeterTest" time="0.00">
    <failure message="expected:&lt;HI&gt; but was:&lt;hi&gt;" type="AssertionFailedError">AssertionFailedError: expected
	at org.junit.Assert.fail(Assert.java:1)
	at app.GreeterTest.shouts(GreeterTest.kt:14)
</failure>
  </testcase>
  <testcase name="later" classname="app.GreeterTest"><skipped/></testcase>
</testsuite>
"#;

fn module() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let reports = dir.path().join("build/test-results/jvmTest");
    std::fs::create_dir_all(&reports).unwrap();
    std::fs::write(reports.join("TEST-app.GreeterTest.xml"), REPORT).unwrap();
    std::fs::write(reports.join("binary.bin"), "not a report").unwrap();
    let source = dir.path().join("src/jvmTest/kotlin/app/GreeterTest.kt");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(source, "class GreeterTest\n").unwrap();
    (dir, reports)
}

#[test]
fn reads_every_case_with_its_outcome() {
    let (_dir, reports) = module();
    let results = task_test_results(&[reports]);
    let outcomes: Vec<(&str, &TestOutcome)> = results.iter().map(|r| (r.case.name.as_str(), &r.case.outcome)).collect();
    assert_eq!(
        outcomes,
        [("greets", &TestOutcome::Passed), ("shouts", &TestOutcome::Failed), ("later", &TestOutcome::Skipped)]
    );
    assert!(results[1].case.detail.as_deref().unwrap().starts_with("expected:<HI> but was:<hi>"));
}

#[test]
fn a_failure_points_at_the_line_its_trace_blames_in_the_tests_source_set() {
    let (dir, reports) = module();
    let results = task_test_results(&[reports]);
    let at = results[1].at.as_ref().expect("the failing case is located");
    assert_eq!(at.path, dir.path().join("src/jvmTest/kotlin/app/GreeterTest.kt"));
    assert_eq!(at.line, 14);
    assert!(results[0].at.is_none(), "passing cases need no location");
}

#[test]
fn a_missing_directory_or_a_broken_report_gives_nothing_rather_than_failing() {
    let dir = tempfile::tempdir().unwrap();
    assert!(task_test_results(&[dir.path().join("build/test-results/none")]).is_empty());
    let reports = dir.path().join("build/test-results/jsTest");
    std::fs::create_dir_all(&reports).unwrap();
    std::fs::write(reports.join("TEST-x.xml"), "<testsuite><testcase").unwrap();
    assert!(task_test_results(&[reports]).is_empty());
}

#[test]
fn a_failure_whose_source_cannot_be_found_is_still_reported() {
    let (dir, reports) = module();
    std::fs::remove_file(dir.path().join("src/jvmTest/kotlin/app/GreeterTest.kt")).unwrap();
    let results = task_test_results(&[reports]);
    assert_eq!(results[1].case.outcome, TestOutcome::Failed);
    assert!(results[1].at.is_none());
}

/// What Kotlin 2.4.0 reports for the same tests on each platform, the traces
/// shortened.
#[test]
fn a_failure_is_located_on_every_platform_whatever_its_file_is_called() {
    let dir = tempfile::tempdir().unwrap();
    let tests = "\
package app.clock

/** Of the class ClockTest. */
class ClockTest {
    @Test
    fun tells() {
        assertEquals(2, Clock.create().now())
    }

    class Inner {
        @Test
        fun tells() = check(false)

        @Test
        fun `has spaces`() = check(false)
    }
}
";
    let write = |path: &str, text: &str| {
        let file = dir.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        file
    };
    let file = write("src/commonTest/kotlin/deep/AllTests.kt", tests);
    write("src/commonMain/kotlin/Clock.kt", "package app.clock\n\nclass ClockTester\n");
    write("src/commonTest/kotlin/Other.kt", "package app.other\n\nclass ClockTest\n");
    let line_of = |task: &str, class: &str, test: &str, frame: &str| {
        let report = format!(
            "<testsuite><testcase name=\"{test}\" classname=\"{class}\"><failure message=\"no\">Error: no\n\tat {frame}\n</failure></testcase></testsuite>"
        );
        let report = write(&format!("build/test-results/{task}/TEST-a.xml"), &report);
        let results = task_test_results(&[report.parent().unwrap().to_path_buf()]);
        assert!(results[0].case.classname.starts_with("app.clock.ClockTest"), "{}", results[0].case.classname);
        let at = results[0].at.clone().expect("located");
        assert_eq!(at.path, file);
        at.line
    };
    assert_eq!(line_of("jvmTest", "app.clock.ClockTest", "tells[jvm]", "app.clock.ClockTest.tells(AllTests.kt:7)"), 7);
    assert_eq!(line_of("jvmTest", "app.clock.ClockTest$Inner", "tells[jvm]", "app.clock.ClockTest$Inner.tells(AllTests.kt:12)"), 12);
    let frame = format!("ClockTest.protoOf.tells_r7uini({}:7)", file.display());
    assert_eq!(line_of("jsNodeTest", "jsNodeTest.app.clock.ClockTest", "tells[js, node]", &frame), 7);
    // Without a frame of its own, the line of the function.
    let native = |class: &str, test: &str| line_of("linuxX64Test", class, test, "app.clock.ClockTest#tells(Unknown Source)");
    assert_eq!(native("linuxX64Test.app.clock.ClockTest", "tells[linuxX64]"), 6);
    assert_eq!(native("linuxX64Test.app.clock.ClockTest.Inner", "tells[linuxX64]"), 12);
    assert_eq!(native("linuxX64Test.app.clock.ClockTest.Inner", "has spaces[linuxX64]"), 15);
}
