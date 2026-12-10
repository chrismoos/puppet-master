//! Syntax highlighting for review diffs that colors the same tokens the
//! dashboard's highlight.js does.

mod engine;
pub(in crate::ui) mod regex;

use super::code_surface::Role;
use super::review_diff::{Kind, Row};
use std::ops::Range;

/// The grammars the dashboard registers, under highlight.js's names.
const LANGUAGES: &[&str] = &[
    "bash",
    "c",
    "cpp",
    "csharp",
    "css",
    "diff",
    "dockerfile",
    "go",
    "ini",
    "java",
    "javascript",
    "json",
    "kotlin",
    "lua",
    "makefile",
    "markdown",
    "objectivec",
    "perl",
    "php",
    "protobuf",
    "python",
    "ruby",
    "rust",
    "scss",
    "shell",
    "sql",
    "swift",
    "typescript",
    "xml",
    "yaml",
];

const BY_EXTENSION: &[(&str, &str)] = &[
    ("ts", "typescript"),
    ("tsx", "typescript"),
    ("mts", "typescript"),
    ("cts", "typescript"),
    ("js", "javascript"),
    ("jsx", "javascript"),
    ("mjs", "javascript"),
    ("cjs", "javascript"),
    ("rs", "rust"),
    ("py", "python"),
    ("rb", "ruby"),
    ("kt", "kotlin"),
    ("kts", "kotlin"),
    ("h", "c"),
    ("hpp", "cpp"),
    ("cc", "cpp"),
    ("cxx", "cpp"),
    ("m", "objectivec"),
    ("mm", "objectivec"),
    ("cs", "csharp"),
    ("pl", "perl"),
    ("sh", "bash"),
    ("zsh", "bash"),
    ("bash", "bash"),
    ("html", "xml"),
    ("htm", "xml"),
    ("svg", "xml"),
    ("vue", "xml"),
    ("yml", "yaml"),
    ("toml", "ini"),
    ("cfg", "ini"),
    ("conf", "ini"),
    ("md", "markdown"),
    ("markdown", "markdown"),
    ("proto", "protobuf"),
    ("patch", "diff"),
    ("mk", "makefile"),
];

const BY_FILENAME: &[(&str, &str)] = &[
    ("dockerfile", "dockerfile"),
    ("makefile", "makefile"),
    ("cargo.lock", "ini"),
    ("gemfile", "ruby"),
    ("rakefile", "ruby"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub role: Option<Role>,
    pub italic: bool,
    pub bold: bool,
}

/// A run of one line's text, as a byte range into that line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: Style,
}

/// One line's spans, covering the whole line in order.
pub type Line = Vec<Span>;

/// The grammar to highlight a path with, or `None` to leave it plain.
/// Only known mappings count, since a guessed grammar colors the wrong
/// words confidently.
pub fn language_for_path(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or_default().to_lowercase();
    if let Some((_, language)) = BY_FILENAME.iter().find(|(file, _)| *file == name) {
        return Some(*language);
    }
    let dot = name.rfind('.').filter(|&dot| dot > 0)?;
    let extension = &name[dot + 1..];
    let mapped = BY_EXTENSION
        .iter()
        .find(|(known, _)| *known == extension)
        .map_or(extension, |(_, language)| *language);
    LANGUAGES
        .iter()
        .copied()
        .find(|language| *language == mapped)
}

fn head(scope: &str) -> &str {
    scope.split('.').next().unwrap_or_default()
}

/// The stylesheet rule that colors one element, as (specificity, source
/// order, role), following the dashboard's `.review-code .hljs-*` rules.
fn rule(stack: &[&str], index: usize) -> Option<(u8, u8, Role)> {
    const CLASS: u8 = 2;
    const NESTED: u8 = 3;
    let scope = stack[index];
    let name = head(scope);
    let second = scope.split('.').nth(1);
    let inside = |ancestor: &str| stack[..index].iter().any(|outer| head(outer) == ancestor);
    let base = match name {
        "comment" | "quote" => Some((CLASS, 1, Role::Comment)),
        "keyword" | "selector-tag" | "literal" | "section" | "doctag" | "name" => {
            Some((CLASS, 2, Role::Keyword))
        }
        "string" | "regexp" | "addition" | "attribute" => Some((CLASS, 3, Role::String)),
        "number" | "symbol" | "bullet" | "link" | "selector-attr" | "selector-pseudo"
        | "template-variable" | "variable" => Some((CLASS, 4, Role::Number)),
        "title" | "built_in" | "selector-id" | "selector-class" => Some((CLASS, 5, Role::Title)),
        "type" | "params" | "attr" => Some((CLASS, 6, Role::Type)),
        "meta" | "deletion" => Some((CLASS, 7, Role::Meta)),
        _ => None,
    };
    let nested = [
        (name == "string" && inside("meta")).then_some((NESTED, 3, Role::String)),
        (name == "title" && second == Some("function")).then_some((NESTED, 5, Role::Title)),
        (name == "title" && (inside("class") || second == Some("class"))).then_some((
            NESTED,
            6,
            Role::Type,
        )),
        (name == "doctag" && inside("comment")).then_some((NESTED, 7, Role::Meta)),
    ];
    base.into_iter()
        .chain(nested.into_iter().flatten())
        .max_by_key(|&(specificity, order, _)| (specificity, order))
}

/// How text inside these highlight.js scopes, outermost first, is drawn:
/// the nearest scope with a color rule sets the color, as CSS inheritance
/// does.
pub fn style(stack: &[&str]) -> Style {
    let role = (0..stack.len())
        .rev()
        .find_map(|index| rule(stack, index))
        .map(|(_, _, role)| role);
    Style {
        role,
        italic: stack
            .iter()
            .any(|scope| matches!(head(scope), "comment" | "quote" | "emphasis")),
        bold: stack.iter().any(|scope| head(scope) == "strong"),
    }
}

/// Highlights contiguous source and returns one line of spans per line of
/// `code`, or `None` when the language is not bundled or its grammar
/// failed, in which case the text stays plain.
pub fn highlight(language: &str, code: &str) -> Option<Vec<Line>> {
    let grammar = engine::grammar(language)?;
    let mut pieces: Vec<(usize, usize, Style)> = Vec::new();
    engine::highlight(grammar, code, &mut |start, end, stack| {
        let style = style(stack);
        if style != Style::default() {
            pieces.push((start, end, style));
        }
    })
    .ok()?;
    let push = |line: &mut Line, range: Range<usize>, style: Style| {
        if range.is_empty() {
            return;
        }
        match line.last_mut() {
            Some(last) if last.style == style && last.range.end == range.start => {
                last.range.end = range.end;
            }
            _ => line.push(Span { range, style }),
        }
    };
    let mut lines = Vec::new();
    let mut pieces = pieces.into_iter().peekable();
    let mut line_start = 0;
    for text in code.split('\n') {
        let line_end = line_start + text.len();
        let mut line: Line = Vec::new();
        let mut cursor = line_start;
        while let Some(&(start, end, style)) = pieces.peek() {
            if start >= line_end {
                break;
            }
            let from = start.max(cursor);
            let to = end.min(line_end);
            if from < to {
                push(
                    &mut line,
                    cursor - line_start..from - line_start,
                    Style::default(),
                );
                push(&mut line, from - line_start..to - line_start, style);
                cursor = to;
            }
            if end <= line_end {
                pieces.next();
            } else {
                break;
            }
        }
        push(&mut line, cursor - line_start..text.len(), Style::default());
        lines.push(line);
        line_start = line_end + 1;
    }
    Some(lines)
}

/// Highlighted spans for each row of one file, or `None` where a row stays
/// plain.
///
/// Each side is reassembled and highlighted as contiguous source, because a
/// line on its own cannot tell that it sits inside a block comment or a
/// multi-line string. Context rows take the new side.
pub fn file_rows(path: &str, rows: &[Row]) -> Vec<Option<Line>> {
    let mut out = vec![None; rows.len()];
    let Some(language) = language_for_path(path) else {
        return out;
    };
    for side in [Kind::Delete, Kind::Add] {
        let (indices, source): (Vec<usize>, Vec<&str>) = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.kind == Kind::Context || row.kind == side)
            .map(|(index, row)| (index, row.text.as_str()))
            .unzip();
        if let Some(lines) = highlight(language, &source.join("\n")) {
            for (index, line) in indices.into_iter().zip(lines) {
                out[index] = Some(line);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs of text under the same innermost scope, leaving out plain text,
    /// the form the expectations below were taken from highlight.js in.
    fn scopes(language: &str, code: &str) -> Vec<(String, &'static str)> {
        let grammar = engine::grammar(language).expect("bundled grammar compiles");
        let mut runs: Vec<(usize, usize, &'static str)> = Vec::new();
        engine::highlight(grammar, code, &mut |start, end, stack| {
            let scope = stack.last().copied().unwrap_or_default();
            match runs.last_mut() {
                Some(last) if last.2 == scope && last.1 == start => last.1 = end,
                _ => runs.push((start, end, scope)),
            }
        })
        .expect("highlighting finishes");
        runs.into_iter()
            .filter(|(_, _, scope)| !scope.is_empty())
            .map(|(start, end, scope)| (code[start..end].to_owned(), scope))
            .collect()
    }

    fn expect(language: &str, code: &str, expected: &[(&str, &str)]) {
        let actual = scopes(language, code);
        let actual: Vec<(&str, &str)> = actual
            .iter()
            .map(|(text, scope)| (text.as_str(), *scope))
            .collect();
        assert_eq!(actual, expected, "{language}: {code}");
    }

    include!("expectations.rs");

    #[test]
    fn every_bundled_priority_grammar_compiles() {
        for language in [
            "rust",
            "typescript",
            "javascript",
            "markdown",
            "json",
            "bash",
            "shell",
            "python",
            "go",
            "yaml",
            "ini",
            "css",
            "xml",
            "diff",
        ] {
            assert!(engine::grammar(language).is_some(), "{language}");
        }
    }

    #[test]
    fn paths_choose_the_grammar_the_dashboard_does() {
        assert_eq!(language_for_path("src/parser.rs"), Some("rust"));
        assert_eq!(language_for_path("web/App.tsx"), Some("typescript"));
        assert_eq!(language_for_path("docs/format.md"), Some("markdown"));
        assert_eq!(language_for_path("Cargo.toml"), Some("ini"));
        assert_eq!(language_for_path("app/Dockerfile"), Some("dockerfile"));
        assert_eq!(language_for_path("conf/site.yml"), Some("yaml"));
        assert_eq!(language_for_path(".gitignore"), None);
        assert_eq!(language_for_path("notes.txt"), None);
    }

    #[test]
    fn stylesheet_rules_resolve_nested_scopes_like_the_dashboard() {
        let role = |stack: &[&str]| style(stack).role;
        assert_eq!(role(&["title.function"]), Some(Role::Title));
        assert_eq!(role(&["title.function.invoke"]), Some(Role::Title));
        assert_eq!(role(&["title.class"]), Some(Role::Type));
        assert_eq!(role(&["class", "title"]), Some(Role::Type));
        assert_eq!(role(&["doctag"]), Some(Role::Keyword));
        assert_eq!(role(&["comment", "doctag"]), Some(Role::Meta));
        assert_eq!(role(&["meta", "string"]), Some(Role::String));
        assert_eq!(role(&["meta", "keyword"]), Some(Role::Keyword));
        assert_eq!(role(&["string", "subst"]), Some(Role::String));
        assert_eq!(role(&["code"]), None);
        assert_eq!(role(&["punctuation"]), None);
        assert_eq!(role(&["link"]), Some(Role::Number));
        assert_eq!(role(&["section"]), Some(Role::Keyword));
        let comment = style(&["comment", "doctag"]);
        assert!(comment.italic && !comment.bold);
        let strong = style(&["strong", "emphasis"]);
        assert_eq!(strong.role, None);
        assert!(strong.bold && strong.italic);
    }

    #[test]
    fn lines_cover_their_text_and_carry_state_across_newlines() {
        let lines = highlight("rust", "let a = 1; /* one\ntwo */ b").unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[1],
            vec![
                Span {
                    range: 0..6,
                    style: Style {
                        role: Some(Role::Comment),
                        italic: true,
                        bold: false,
                    },
                },
                Span {
                    range: 6..8,
                    style: Style::default(),
                },
            ]
        );
        let covered: usize = lines[0].iter().map(|span| span.range.len()).sum();
        assert_eq!(covered, "let a = 1; /* one".len());
        assert!(highlight("nonexistent", "x").is_none());
    }

    #[test]
    fn rows_are_highlighted_per_side_so_each_reads_as_contiguous_source() {
        let row = |kind, text: &str| Row {
            kind,
            old: None,
            new: None,
            text: text.to_owned(),
        };
        let rows = [
            row(Kind::Hunk, "@@ -1,2 +1,2 @@"),
            row(Kind::Delete, "/* old"),
            row(Kind::Add, "let x = 1;"),
            row(Kind::Context, "still */ let"),
        ];
        let lines = file_rows("a.rs", &rows);
        assert!(lines[0].is_none());
        let first = |index: usize| lines[index].as_ref().unwrap()[0].style.role;
        assert_eq!(first(1), Some(Role::Comment));
        assert_eq!(first(2), Some(Role::Keyword));
        assert_eq!(first(3), None);
        assert!(file_rows("notes.txt", &rows).iter().all(Option::is_none));
    }
}
