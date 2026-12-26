//! `expect`/`actual` navigation (`PLAN.md` Track 30 Phase 2).
//!
//! A multiplatform module declares an API once with `expect` in common code
//! and fulfils it with an `actual` in each platform's source set. Declarations
//! are found syntactically ([`crate::declarations`]) rather than by running a
//! compiler, and matched by name within the same classes (and a function's
//! parameter types when its list can be read, so overloads are told apart); a
//! name left with several matches lists them all and the picker lets the user
//! choose. The scan reads every source file of the module, which is why it
//! answers a command and never a frame.

use std::path::{Path, PathBuf};

use fg_extension::{Counterpart, FileDiagnostic, ProblemSeverity};
use foxgarden_gradle_logic::targets;

use crate::declarations::{Declaration, Kind, Role, declarations};
use crate::source_set::{Located, SOURCE_DIRS, locate};
use crate::tasks::covered;

/// The declarations facing the one on the line containing `byte` in `file`:
/// every `actual` of an `expect` and every `expect` of an `actual`, across the
/// module's source sets. Empty for a file outside a multiplatform module and
/// for a line that declares neither.
pub fn counterparts(project_root: &Path, file: &Path, source: &str, byte: usize) -> Vec<Counterpart> {
    let Some(Located { module, .. }) = locate(project_root, file) else {
        return Vec::new();
    };
    let at = byte.min(source.len());
    let line_start = source[..at].rfind('\n').map_or(0, |i| i + 1);
    let line_end = source[at..].find('\n').map_or(source.len(), |i| at + i + 1);
    let Some(here) = declarations(source).into_iter().find(|d| (line_start..line_end).contains(&d.name_byte)) else {
        return Vec::new();
    };
    let wanted = match here.role {
        Role::Expect => Role::Actual,
        Role::Actual => Role::Expect,
    };

    let mut found: Vec<Counterpart> = module_declarations(&module)
        .into_iter()
        .filter(|(_, _, declaration)| declaration.role == wanted && declaration.pairs_with(&here))
        .map(|(label, path, declaration)| Counterpart { path, byte_offset: declaration.name_byte, label })
        .collect();
    found.sort_by(|a, b| (&a.label, &a.path, a.byte_offset).cmp(&(&b.label, &b.path, b.byte_offset)));
    found
}

/// The 0-based lines of `source` that declare an `expect` or an `actual`
/// (members of an `expect` class too) — where the gutter marks a jump. Text
/// only, no project scan.
pub fn declaration_lines(source: &str) -> Vec<usize> {
    if !source.contains("expect") && !source.contains("actual") {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let (mut line, mut counted) = (0, 0);
    for declaration in declarations(source) {
        line += source.as_bytes()[counted..declaration.name_byte].iter().filter(|&&b| b == b'\n').count();
        counted = declaration.name_byte;
        if lines.last() != Some(&line) {
            lines.push(line);
        }
    }
    lines
}

/// The `expect` declarations the identifier at `byte` may refer to, for a call
/// site a language server could not resolve (it analyzes every source set as
/// one module and answers nothing for a call to an `expect`). Matched by name,
/// like [`counterparts`]; empty outside a multiplatform module or when the
/// identifier names no `expect`. The declaration under the caret itself is
/// left out, so a jump never lands where it started.
pub fn expect_definitions(project_root: &Path, file: &Path, source: &str, byte: usize) -> Vec<Counterpart> {
    let Some(Located { module, .. }) = locate(project_root, file) else {
        return Vec::new();
    };
    let Some(name) = identifier_at(source, byte) else {
        return Vec::new();
    };
    let mut found: Vec<Counterpart> = module_declarations(&module)
        .into_iter()
        .filter(|(_, path, d)| {
            d.role == Role::Expect && d.name == name && !(path == file && (d.name_byte..d.name_byte + name.len()).contains(&byte))
        })
        .map(|(label, path, d)| Counterpart { path, byte_offset: d.name_byte, label })
        .collect();
    found.sort_by(|a, b| (&a.label, &a.path, a.byte_offset).cmp(&(&b.label, &b.path, b.byte_offset)));
    found
}

/// The identifier (letters, digits, underscore) containing or ending at `byte`.
fn identifier_at(source: &str, byte: usize) -> Option<&str> {
    let bytes = source.as_bytes();
    let at = byte.min(bytes.len());
    let is_word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
    let start = bytes[..at].iter().rposition(|b| !is_word(b)).map_or(0, |i| i + 1);
    let end = at + bytes[at..].iter().position(|b| !is_word(b)).unwrap_or(bytes.len() - at);
    (start < end).then(|| &source[start..end])
}

/// Every `expect`/`actual` declaration in the module's sources, with the
/// source set and file each sits in.
fn module_declarations(module: &Path) -> Vec<(String, PathBuf, Declaration)> {
    let mut all = Vec::new();
    for set_dir in source_set_dirs(module) {
        let set = set_dir.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
        for dir in SOURCE_DIRS.iter().filter(|d| **d != "resources") {
            for path in kotlin_files(&set_dir.join(dir)) {
                let Ok(text) = std::fs::read_to_string(&path) else { continue };
                all.extend(declarations(&text).into_iter().map(|d| (set.clone(), path.clone(), d)));
            }
        }
    }
    all
}

/// The source set's name without its `Main`/`Test` suffix (`jvm` for
/// `jvmMain`), and which of the two it was.
fn split_set(set: &str) -> Option<(&str, &str)> {
    ["Main", "Test"].iter().find_map(|suffix| set.strip_suffix(suffix).map(|base| (base, *suffix)))
}

/// A warning on every `expect` in `source` that some declared target gets no
/// `actual` for. Matched like [`counterparts`]: by name within the same classes
/// and, for a function whose parameters can be read, by parameter types, so an
/// `actual` for another overload does not count. A member of an `expect` class
/// is only asked of the targets whose `actual` class exists (one that lacks
/// the class is flagged on the class), and an `actual typealias` of the class
/// fulfils all of its members. A target is served by an
/// `actual` in its own source set or in an intermediate one that covers it
/// (`iosMain` for `iosArm64`). A file with no `expect` costs one pass over its
/// own text; the module is only read when it has one.
///
/// Sets this does not understand (`androidMain` with no `androidTarget`
/// declared, say) are taken to serve every target rather than guessed at, and
/// a build file whose targets cannot be read falls back to "no `actual`
/// anywhere".
pub fn missing_actuals(project_root: &Path, file: &Path, source: &str) -> Vec<FileDiagnostic> {
    let expects: Vec<Declaration> = declarations(source).into_iter().filter(|d| d.role == Role::Expect).collect();
    if expects.is_empty() {
        return Vec::new();
    }
    let Some(located) = locate(project_root, file) else {
        return Vec::new();
    };
    let build = located.build(project_root);
    let Located { module, set: own_set } = located;
    let declared = targets(&build);
    let actuals: Vec<(String, Declaration)> = module_declarations(&module)
        .into_iter()
        .filter(|(_, _, d)| d.role == Role::Actual)
        .map(|(set, _, d)| (set, d))
        .collect();
    let (own_base, own_suffix) = split_set(&own_set).unwrap_or(("common", "Main"));
    let needed = covered(own_base, &declared);
    // Whether some set among `sets` serves `target`: its own platform's set or
    // an intermediate one grouping it. A set this cannot place serves every
    // target rather than being second-guessed.
    let served = |target: &str, sets: &[&str]| {
        sets.iter().any(|set| match split_set(set) {
            Some((base, suffix)) if suffix == own_suffix && base != "common" => {
                let covers = covered(base, &declared);
                covers.is_empty() || covers.iter().any(|t| t.name == target)
            }
            _ => true,
        })
    };
    // An `actual typealias` fulfils a class and every member it declares.
    let sets_where = |pred: &dyn Fn(&Declaration) -> bool| -> Vec<&str> {
        actuals.iter().filter(|(_, a)| pred(a)).map(|(set, _)| set.as_str()).collect()
    };

    let aliases = |class: &str| sets_where(&|a| a.kind == Kind::TypeAlias && a.container.is_empty() && a.name == class);

    expects
        .into_iter()
        .filter_map(|d| {
            let mut named = sets_where(&|a| d.pairs_with(a));
            let mut needed: Vec<&str> = needed.iter().map(|t| t.name.as_str()).collect();
            if let Some(class) = d.container.first() {
                named.extend(aliases(class));
                // Only the targets that have the class: one that lacks it is
                // flagged on the class, not on each member.
                let (outer, name) = (d.container[..d.container.len() - 1].to_vec(), d.container.last().unwrap());
                let mut classes = sets_where(&|a| a.kind == Kind::Class && a.name == *name && a.container == outer);
                classes.extend(aliases(class));
                if classes.is_empty() {
                    return None;
                }
                needed.retain(|target| served(target, &classes));
            }
            let message = if named.is_empty() {
                format!("expect '{}' has no actual declaration", d.qualified_name())
            } else {
                let unserved: Vec<&str> = needed.into_iter().filter(|target| !served(target, &named)).collect();
                if unserved.is_empty() {
                    return None;
                }
                format!("expect '{}' has no actual for {}", d.qualified_name(), unserved.join(", "))
            };
            Some(FileDiagnostic {
                range: d.name_byte..d.name_byte + d.name.len(),
                severity: ProblemSeverity::Warning,
                message,
            })
        })
        .collect()
}

/// The folder of each of `module`'s source sets.
pub(crate) fn source_set_dirs(module: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(module.join("src")) else {
        return Vec::new();
    };
    entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
}

/// Every Kotlin file below `dir`.
pub(crate) fn kotlin_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for path in entries.flatten().map(|e| e.path()) {
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|e| e == "kt") {
                files.push(path);
            }
        }
    }
    files
}

#[cfg(test)]
#[path = "expect_actual_test.rs"]
mod expect_actual_test;
