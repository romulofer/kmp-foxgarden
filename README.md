# kmp-foxgarden

Kotlin Multiplatform support for [FoxGarden](../foxgarden), as an extension
rather than as part of the editor.

It reaches the editor only through `fg-extension`, like
[`spring-foxgarden`](../spring-foxgarden), and builds on that extension for
everything Kotlin itself; the reader of Gradle's build files is a crate of that
repository. Both checkouts must sit beside `foxgarden`.

## What it contributes today

- **Source sets**: for a file in a module applying the Gradle `multiplatform`
  plugin, the source set it belongs to (`commonMain`, `jvmTest`, ...), shown in
  the status bar. Read from the path and the module's build file; no Gradle
  run.
- **`expect`/`actual` navigation**: from the declaration on a line, the
  matching `actual`s of an `expect` (or the `expect` of an `actual`) across the
  module's source sets, matched by name; members of an `expect class` too, those of
  its `companion object` included. Offered by the command palette's
  "Go to expect/actual".

- **Missing `actual`**: a warning on an `expect` that no `actual` of the same
  name in the module fulfils, refreshed when a file opens, reloads or is saved.

- **Per-target Gradle tasks**: the command palette lists `allTests` and each
  declared target's `<target>Test` (plus `linkDebugExecutable<Target>` for
  native ones), read from the build file and run through the project's Gradle
  wrapper, with the project's Java settings. A target whose tests only a device can run
  (`iosArm64`) has no such task. One of these tasks can be made a run configuration. A test task ends with a pass/fail summary read from its JUnit
  reports, each failure linking to the test in its source set, whatever the file
  is called.

- **Tests of a source set**: from a file, "Run tests for this source set" runs
  `allTests` for common code and the covered targets' tests for a platform
  or a group such as `iosMain`.

- **▶ in the build file**: on `kotlin { }` for the tests of all targets, and on each
  target that has some. (Tasks the file declares get one from the JVM extension.)

- **▶ on a test the JVM does not run** (`jsTest`, `iosTest`, `androidUnitTest`): runs it
  with the task of its target.

- **New project template**: "Kotlin Multiplatform" in the new-project wizard for
  Gradle + Kotlin: a `jvm()` target, an `expect`/`actual` pair, a `main` and a
  common test. It names the JVM extension's Gradle and Kotlin, so it is left out
  when that extension is disabled.

Targets are read from the build file's text and from the build logic it uses: script
plugins, plugin classes and functions in `buildSrc` or in a build taken in with
`includeBuild`, by id or by the version catalog's name. An Android target
(`androidTarget()`, or `android { }` of the library plugin) has the tests that run on the
computer, `testDebugUnitTest` or `testAndroidHostTest`; none with product flavors, whose
tasks have other names.

The language server knows one classpath for all source sets: kotlin-language-server
cannot take one for each.

## Build

```bash
cargo test --workspace
```

## License

MIT, see [LICENSE](LICENSE).
