//! Finding a Kotlin file's `expect`/`actual` declarations without a parser.
//!
//! Both modifiers are syntactic, so a declaration is read from a line's
//! modifiers and name. A light pass over the text keeps comments and string
//! literals (templates too) from being taken for code, and follows braces so a
//! declaration knows the `expect`/`actual` classes it sits in: a member of an
//! `expect class` is an `expect` without saying so, and pairs only with the
//! `actual` member of the same class. Declarations inside a function body or
//! an ordinary class are never `expect`/`actual`, so nothing is read there.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Expect,
    Actual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Function,
    /// A class, interface or object, whose body may hold members.
    Class,
    Property,
    TypeAlias,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Declaration {
    pub(crate) role: Role,
    pub(crate) kind: Kind,
    pub(crate) name: String,
    /// Byte offset of `name` in the text it was found in.
    pub(crate) name_byte: usize,
    /// The names of the `expect`/`actual` classes around it, outermost first;
    /// empty at the top level.
    pub(crate) container: Vec<String>,
    /// A function's parameter types, whitespace removed, when its parameter
    /// list could be read (it may span lines). `None` for anything else, which
    /// is then matched by name alone.
    pub(crate) parameters: Option<Vec<String>>,
}

impl Declaration {
    /// Whether `self` and `other` can be an `expect`/`actual` pair: the same
    /// name in the same classes, and the same parameter types when both are
    /// known, so overloads are told apart.
    pub(crate) fn pairs_with(&self, other: &Declaration) -> bool {
        self.name == other.name
            && self.container == other.container
            && !matches!((&self.parameters, &other.parameters), (Some(a), Some(b)) if a != b)
    }

    /// The name with its classes, `Clock.now`, as a message shows it.
    pub(crate) fn qualified_name(&self) -> String {
        self.container.iter().chain(std::iter::once(&self.name)).cloned().collect::<Vec<_>>().join(".")
    }
}

const MODIFIERS: [&str; 24] = [
    "public", "private", "internal", "protected", "open", "abstract", "sealed", "data", "inline", "value", "enum",
    "annotation", "companion", "inner", "suspend", "operator", "infix", "tailrec", "external", "const", "lateinit",
    "override", "final", "fun",
];

const KEYWORDS: [&str; 6] = ["fun", "class", "interface", "object", "val", "var"];

/// What the text at a point is: code, or inside a comment or a string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Code,
    /// A block comment, nested this deep (Kotlin's nest).
    Comment(usize),
    Str,
    RawStr,
    /// The code of a `${...}` template, with this many of its own braces open.
    Template(usize),
}

/// Every `expect`/`actual` declaration in `source`, in order.
pub(crate) fn declarations(source: &str) -> Vec<Declaration> {
    let mut found = Vec::new();
    let mut modes = vec![Mode::Code];
    // One entry per open brace of real code: the `expect`/`actual` class whose
    // body it opens, or `None` for any other block.
    let mut frames: Vec<Option<(String, Role)>> = Vec::new();
    let mut parens = 0usize;
    // A class declared, whose body is the next brace opened.
    let mut pending: Option<(String, Role)> = None;
    let mut line_start = 0;
    for line in source.split_inclusive('\n') {
        if modes == [Mode::Code] && parens == 0 {
            let trimmed = line.trim_start();
            let continues = trimmed.is_empty() || [":", ",", ")", "{", "(", "where", "by", "//", "/*", "*", "@"].iter().any(|p| trimmed.starts_with(p));
            if !continues {
                pending = None;
            }
            if frames.iter().all(Option::is_some) {
                let default = match frames.last() {
                    Some(Some((_, Role::Expect))) => Some(Role::Expect),
                    _ => None,
                };
                let container: Vec<String> = frames.iter().flatten().map(|(name, _)| name.clone()).collect();
                if let Some(declaration) = declaration_in(source, line_start, line.len(), default, container) {
                    if declaration.kind == Kind::Class {
                        pending = Some((declaration.name.clone(), declaration.role));
                    }
                    found.push(declaration);
                }
            }
        }
        lex_line(line.as_bytes(), &mut modes, &mut frames, &mut parens, &mut pending);
        line_start += line.len();
    }
    found
}

/// Moves the lexical state across one line.
fn lex_line(
    bytes: &[u8],
    modes: &mut Vec<Mode>,
    frames: &mut Vec<Option<(String, Role)>>,
    parens: &mut usize,
    pending: &mut Option<(String, Role)>,
) {
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        let mode = *modes.last().unwrap_or(&Mode::Code);
        match mode {
            Mode::Code | Mode::Template(_) => match byte {
                b'/' if next == Some(b'/') => return,
                b'/' if next == Some(b'*') => {
                    modes.push(Mode::Comment(1));
                    at += 1;
                }
                b'"' if bytes[at..].starts_with(b"\"\"\"") => {
                    modes.push(Mode::RawStr);
                    at += 2;
                }
                b'"' => modes.push(Mode::Str),
                b'\'' => {
                    // A character literal: skip to its closing quote.
                    let from = at + if next == Some(b'\\') { 3 } else { 2 };
                    at = bytes[from.min(bytes.len())..].iter().position(|&b| b == b'\'').map_or(bytes.len(), |i| from + i);
                }
                b'{' => match mode {
                    Mode::Template(open) => *modes.last_mut().unwrap() = Mode::Template(open + 1),
                    _ => frames.push(if *parens == 0 { pending.take() } else { None }),
                },
                b'}' => match mode {
                    Mode::Template(0) => {
                        modes.pop();
                    }
                    Mode::Template(open) => *modes.last_mut().unwrap() = Mode::Template(open - 1),
                    _ => {
                        frames.pop();
                    }
                },
                b'(' | b'[' if mode == Mode::Code => *parens += 1,
                b')' | b']' if mode == Mode::Code => *parens = parens.saturating_sub(1),
                _ => {}
            },
            Mode::Comment(depth) => {
                if byte == b'/' && next == Some(b'*') {
                    *modes.last_mut().unwrap() = Mode::Comment(depth + 1);
                    at += 1;
                } else if byte == b'*' && next == Some(b'/') {
                    if depth == 1 {
                        modes.pop();
                    } else {
                        *modes.last_mut().unwrap() = Mode::Comment(depth - 1);
                    }
                    at += 1;
                }
            }
            Mode::Str | Mode::RawStr => {
                if byte == b'\\' && mode == Mode::Str {
                    at += 1;
                } else if byte == b'$' && next == Some(b'{') {
                    modes.push(Mode::Template(0));
                    at += 1;
                } else if byte == b'"' && (mode == Mode::Str || bytes[at..].starts_with(b"\"\"\"")) {
                    modes.pop();
                    if mode == Mode::RawStr {
                        at += 2;
                    }
                }
            }
        }
        at += 1;
    }
}

/// The declaration the line at `line_start` (`line_len` bytes long) of
/// `source` starts, if its modifiers include `expect` or `actual`, or, with a
/// `default` role, if it declares anything at all (a member of an `expect`
/// class). `container` names the classes it sits in.
pub(crate) fn declaration_in(
    source: &str,
    line_start: usize,
    line_len: usize,
    default: Option<Role>,
    container: Vec<String>,
) -> Option<Declaration> {
    let line = &source[line_start..line_start + line_len];
    let mut role = None;
    let mut rest = line.trim_start();
    loop {
        let word_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let word = &rest[..word_end];
        let after = rest[word_end..].trim_start();
        let role_now = role.or(default);
        match word {
            "expect" => role = Some(Role::Expect),
            "actual" => role = Some(Role::Actual),
            _ if word.starts_with('@') => {}
            "typealias" => return named(source, line_start, line, role_now?, Kind::TypeAlias, after, container),
            _ if KEYWORDS.contains(&word) && role_now.is_some() => {
                // `fun interface Name`: the keyword is `interface`.
                let interface = if word == "fun" { after.strip_prefix("interface") } else { None };
                let kind = match word {
                    "fun" if interface.is_none() => Kind::Function,
                    "val" | "var" => Kind::Property,
                    _ => Kind::Class,
                };
                return named(source, line_start, line, role_now?, kind, interface.map_or(after, str::trim_start), container);
            }
            _ if MODIFIERS.contains(&word) => {}
            _ => return None,
        }
        if after.is_empty() {
            return None;
        }
        rest = after;
    }
}

/// The declared name at the start of `after` (what follows the keyword),
/// skipping type parameters and a receiver: `<T> List<T>.first` names `first`.
fn named(source: &str, line_start: usize, line: &str, role: Role, kind: Kind, after: &str, container: Vec<String>) -> Option<Declaration> {
    let mut at = line.len() - after.len();
    let bytes = line.as_bytes();
    skip_angles(bytes, &mut at);
    skip_spaces(bytes, &mut at);
    let mut name = None;
    loop {
        let start = at;
        while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
            at += 1;
        }
        if at == start {
            break;
        }
        name = Some((start, at));
        skip_angles(bytes, &mut at);
        if bytes.get(at) == Some(&b'?') {
            at += 1;
        }
        if bytes.get(at) == Some(&b'.') {
            at += 1;
        } else {
            break;
        }
    }
    let Some((start, end)) = name else { return companion(line_start, line, role, kind, container) };
    let parameters = if kind == Kind::Function { parameter_types(&source[line_start + end..]) } else { None };
    Some(Declaration { role, kind, name: line[start..end].to_string(), name_byte: line_start + start, container, parameters })
}

/// A `companion object` without a name of its own, which Kotlin calls
/// `Companion`: declared where the word `companion` is.
fn companion(line_start: usize, line: &str, role: Role, kind: Kind, container: Vec<String>) -> Option<Declaration> {
    let at = line.find("companion").filter(|_| kind == Kind::Class && !container.is_empty())?;
    line[at + "companion".len()..].trim_start().starts_with("object").then(|| Declaration {
        role,
        kind,
        name: "Companion".to_string(),
        name_byte: line_start + at,
        container,
        parameters: None,
    })
}

/// The parameter types of the list `text` starts with (`(a: Int, b: List<String>)`),
/// whitespace removed, or `None` when it is not one or does not close.
pub(crate) fn parameter_types(text: &str) -> Option<Vec<String>> {
    let inner = text.trim_start().strip_prefix('(')?;
    let mut depth = 0usize;
    let mut parts: Vec<&str> = Vec::new();
    let mut part_start = 0;
    let mut previous = ' ';
    for (at, c) in inner.char_indices() {
        match c {
            '(' | '<' | '[' => depth += 1,
            '>' if previous == '-' => {}
            ')' | '>' | ']' if depth > 0 => depth -= 1,
            ')' => {
                parts.push(&inner[part_start..at]);
                return Some(
                    parts
                        .into_iter()
                        .filter(|p| !p.trim().is_empty())
                        .map(|p| {
                            let ty = p.split_once(':').map_or("", |(_, ty)| ty);
                            ty.split_once('=').map_or(ty, |(ty, _)| ty).split_whitespace().collect()
                        })
                        .collect(),
                );
            }
            ',' if depth == 0 => {
                parts.push(&inner[part_start..at]);
                part_start = at + 1;
            }
            // A body or another declaration: the list never closed.
            '{' | '}' if depth == 0 => return None,
            _ => {}
        }
        previous = c;
    }
    None
}

fn skip_spaces(bytes: &[u8], at: &mut usize) {
    while bytes.get(*at).is_some_and(u8::is_ascii_whitespace) {
        *at += 1;
    }
}

/// Moves `at` past a balanced `<...>` starting there, if there is one.
fn skip_angles(bytes: &[u8], at: &mut usize) {
    if bytes.get(*at) != Some(&b'<') {
        return;
    }
    let mut depth = 0;
    while let Some(&byte) = bytes.get(*at) {
        *at += 1;
        match byte {
            b'<' => depth += 1,
            b'>' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "declarations_test.rs"]
mod declarations_test;
