#[test]
fn highlight_js_tokens_for_rust_signature_and_calls() {
    expect(
        "rust",
        "pub fn old_split(line: &str) -> Vec<String> {\n    line.split(',').map(str::to_owned).collect()\n}",
        &[
            ("pub", "keyword"),
            ("fn", "keyword"),
            ("old_split", "title.function"),
            ("str", "type"),
            ("->", "punctuation"),
            ("Vec", "type"),
            ("String", "type"),
            ("split", "title.function.invoke"),
            ("','", "string"),
            ("map", "title.function.invoke"),
            ("str", "type"),
            ("collect", "title.function.invoke"),
        ],
    );
}

#[test]
fn highlight_js_tokens_for_rust_items_and_literals() {
    expect(
        "rust",
        "use std::collections::HashMap;\n/// Parses `key=value` lines into a map.\n#[derive(Debug, Clone)]\nstruct Entry<'a> { key: &'a str }\nimpl Entry<'_> {\n    fn new() -> Self { let mut n = 0x1Fu8; vec![r#\"raw\"#, \"s\\n\"]; Some('c') }\n}\n/* outer /* inner */ still */ for i in 0..3 {}",
        &[
            ("use", "keyword"),
            ("/// Parses `key=value` lines into a map.", "comment"),
            ("#[derive(Debug, Clone)]", "meta"),
            ("struct", "keyword"),
            ("Entry", "title.class"),
            ("'a", "symbol"),
            ("'a", "symbol"),
            ("str", "type"),
            ("impl", "keyword"),
            ("Entry", "title.class"),
            ("'_", "symbol"),
            ("fn", "keyword"),
            ("new", "title.function"),
            ("->", "punctuation"),
            ("Self", "keyword"),
            ("let", "keyword"),
            ("mut ", "keyword"),
            ("n", "variable"),
            ("0x1Fu8", "number"),
            ("vec!", "built_in"),
            ("r#\"raw\"#", "string"),
            ("\"s\\n\"", "string"),
            ("Some", "title.function.invoke"),
            ("'c'", "string"),
            ("/* outer /* inner */ still */", "comment"),
            ("for", "keyword"),
            ("i", "variable"),
            ("in", "keyword"),
            ("0", "number"),
            ("3", "number"),
        ],
    );
}

#[test]
fn highlight_js_tokens_for_typescript_module() {
    expect(
        "typescript",
        "import { codeSurface } from \"./codeSurface\";\nexport interface Theme extends Base { name?: string }\n/** @param theme the palette */\nexport function apply(theme: Theme): void {\n  const count = 0x10, label = `n=${count + 1}`;\n  document.body.style.setProperty(\"--x\", label);\n  class Foo extends Bar {}\n}",
        &[
            ("import", "keyword"),
            ("from", "keyword"),
            ("\"./codeSurface\"", "string"),
            ("export", "keyword"),
            ("interface", "keyword"),
            ("Theme", "title.class"),
            ("extends", "keyword"),
            ("Base", "title.class"),
            ("name", "attr"),
            ("string", "built_in"),
            ("/** ", "comment"),
            ("@param", "doctag"),
            (" theme the palette */", "comment"),
            ("export", "keyword"),
            ("function", "keyword"),
            ("apply", "title.function"),
            ("theme", "attr"),
            (": ", "params"),
            ("Theme", "title.class"),
            ("void", "built_in"),
            ("const", "keyword"),
            ("0x10", "number"),
            ("`n=", "string"),
            ("${count + ", "subst"),
            ("1", "number"),
            ("}", "subst"),
            ("`", "string"),
            ("document", "variable.language"),
            ("body", "property"),
            ("style", "property"),
            ("setProperty", "title.function"),
            ("\"--x\"", "string"),
            ("class", "keyword"),
            ("Foo", "title.class"),
            ("extends", "keyword"),
            ("Bar", "title.class.inherited"),
        ],
    );
}

#[test]
fn highlight_js_tokens_for_javascript_arrow_and_regex() {
    expect(
        "javascript",
        "const f = (a, b) => a + b;\nlet re = /ab+c/gi; // trailing\nif (x === null) { return new Map(); }",
        &[
            ("const", "keyword"),
            ("f", "title.function"),
            ("a, b", "params"),
            ("let", "keyword"),
            ("/ab+c/gi", "regexp"),
            ("// trailing", "comment"),
            ("if", "keyword"),
            ("null", "literal"),
            ("return", "keyword"),
            ("new", "keyword"),
            ("Map", "title.class"),
        ],
    );
}

#[test]
fn highlight_js_tokens_for_markdown_document() {
    expect(
        "markdown",
        "# Config\n\nThe parser reads `key=value` lines. See [the format](docs/format.md).\n\n- Blank lines are **ignored**.\n- Lines starting with _hash_ are comments.\n\n```rust\nfn main() {}\n```\n> quoted\n[ref]: https://example.com",
        &[
            ("# Config", "section"),
            ("`key=value`", "code"),
            ("the format", "string"),
            ("docs/format.md", "link"),
            ("-", "bullet"),
            ("**ignored**", "strong"),
            ("-", "bullet"),
            ("_hash_", "emphasis"),
            ("```rust\nfn main() {}\n```", "code"),
            ("> quoted", "quote"),
            ("ref", "symbol"),
            ("https://example.com", "link"),
        ],
    );
}

#[test]
fn highlight_js_tokens_for_json_object() {
    expect(
        "json",
        "{\n  \"name\": \"pm\",\n  \"count\": 12.5e3,\n  \"ok\": true,\n  \"none\": null\n}",
        &[
            ("{", "punctuation"),
            ("\"name\"", "attr"),
            (":", "punctuation"),
            ("\"pm\"", "string"),
            (",", "punctuation"),
            ("\"count\"", "attr"),
            (":", "punctuation"),
            ("12.5e3", "number"),
            (",", "punctuation"),
            ("\"ok\"", "attr"),
            (":", "punctuation"),
            ("true", "keyword"),
            (",", "punctuation"),
            ("\"none\"", "attr"),
            (":", "punctuation"),
            ("null", "keyword"),
            ("}", "punctuation"),
        ],
    );
}

#[test]
fn highlight_js_tokens_for_bash_script() {
    expect(
        "bash",
        "#!/bin/bash\n# build it\nset -euo pipefail\nfor f in *.rs; do\n  echo \"file: ${f} $(basename \"$f\")\" > /dev/null\ndone\ncat <<EOF\nhello $USER\nEOF\nmain() { local x=1; }",
        &[
            ("#!/bin/bash", "meta"),
            ("# build it", "comment"),
            ("set", "built_in"),
            ("for", "keyword"),
            ("in", "keyword"),
            ("do", "keyword"),
            ("echo", "built_in"),
            ("\"file: ", "string"),
            ("${f}", "variable"),
            (" ", "string"),
            ("$(basename ", "subst"),
            ("\"", "string"),
            ("$f", "variable"),
            ("\"", "string"),
            (")", "subst"),
            ("\"", "string"),
            ("done", "keyword"),
            ("cat", "built_in"),
            ("EOF\nhello $USER\nEOF", "string"),
            ("main", "title"),
            ("local", "built_in"),
        ],
    );
}

#[test]
fn highlight_js_tokens_for_python_module() {
    expect(
        "python",
        "@dataclass\nclass Entry(Base):\n    \"\"\"Doc\n    string.\"\"\"\n    def parse(self, text: str = 'x') -> None:\n        return f\"{text!r} {1 + 2}\"  # note\nprint(True, 0x1F, 1.5j)",
        &[
            ("@dataclass", "meta"),
            ("class", "keyword"),
            ("Entry", "title.class"),
            ("Base", "title.class.inherited"),
            ("\"\"\"Doc\n    string.\"\"\"", "string"),
            ("def", "keyword"),
            ("parse", "title.function"),
            ("self, text: ", "params"),
            ("str", "built_in"),
            (" = ", "params"),
            ("'x'", "string"),
            ("None", "literal"),
            ("return", "keyword"),
            ("f\"", "string"),
            ("{text!r}", "subst"),
            (" ", "string"),
            ("{", "subst"),
            ("1", "number"),
            (" + ", "subst"),
            ("2", "number"),
            ("}", "subst"),
            ("\"", "string"),
            ("# note", "comment"),
            ("print", "built_in"),
            ("True", "literal"),
            ("0x1F", "number"),
            ("1.5j", "number"),
        ],
    );
}

#[test]
fn highlight_js_tokens_for_go_function() {
    expect(
        "go",
        "package main\n\nimport \"fmt\"\n\n// Split splits.\nfunc Split(line string) ([]string, error) {\n\tx := 42\n\treturn nil, fmt.Errorf(`raw %d`, x)\n}",
        &[
            ("package", "keyword"),
            ("import", "keyword"),
            ("\"fmt\"", "string"),
            ("// Split splits.", "comment"),
            ("func", "keyword"),
            (" ", "function"),
            ("Split", "title"),
            ("(line ", "params"),
            ("string", "type"),
            (")", "params"),
            ("string", "type"),
            ("error", "type"),
            ("42", "number"),
            ("return", "keyword"),
            ("nil", "literal"),
            ("`raw %d`", "string"),
        ],
    );
}

#[test]
fn highlight_js_tokens_for_yaml_config() {
    expect(
        "yaml",
        "---\nname: build\non: [push, pull_request]\njobs:\n  test:\n    runs-on: ubuntu-latest # host\n    steps:\n      - run: |\n          make test\n          make check\n      - enabled: true\n        count: 3\n        anchor: &base\n        ref: *base",
        &[
            ("---", "meta"),
            ("name:", "attr"),
            ("build", "string"),
            ("on:", "attr"),
            ("push", "string"),
            ("pull_request", "string"),
            ("jobs:", "attr"),
            ("test:", "attr"),
            ("runs-on:", "attr"),
            ("ubuntu-latest", "string"),
            ("# host", "comment"),
            ("steps:", "attr"),
            ("-", "bullet"),
            ("run:", "attr"),
            ("|\n          make test\n          make check\n", "string"),
            ("-", "bullet"),
            ("enabled:", "attr"),
            ("true", "literal"),
            ("count:", "attr"),
            ("3", "number"),
            ("anchor:", "attr"),
            ("&base", "meta"),
            ("ref:", "attr"),
            ("*base", "meta"),
        ],
    );
}

#[test]
fn highlight_js_tokens_for_toml_manifest() {
    expect(
        "ini",
        "[package]\nname = \"pm-client\"\nversion = \"0.1.0\"\nedition = 2021\n# comment\n[dependencies]\niced = { version = \"0.14\", features = [\"wgpu\"] }\nflag = true",
        &[
            ("[package]", "section"),
            ("name", "attr"),
            ("\"pm-client\"", "string"),
            ("version", "attr"),
            ("\"0.1.0\"", "string"),
            ("edition", "attr"),
            ("2021", "number"),
            ("# comment", "comment"),
            ("[dependencies]", "section"),
            ("iced", "attr"),
            ("\"0.14\"", "string"),
            ("\"wgpu\"", "string"),
            ("flag", "attr"),
            ("true", "literal"),
        ],
    );
}

#[test]
fn highlight_js_tokens_for_css_rules() {
    expect(
        "css",
        "/* code */\n.review-code .hljs-comment, #id > a:hover {\n  color: var(--code-comment, #6c6f6e);\n  font-style: italic !important;\n  padding: 0 14px;\n}\n@media (max-width: 600px) { div { margin: 0 } }",
        &[
            ("/* code */", "comment"),
            (".review-code", "selector-class"),
            (".hljs-comment", "selector-class"),
            ("#id", "selector-id"),
            ("a", "selector-tag"),
            (":hover", "selector-pseudo"),
            ("color", "attribute"),
            ("var", "built_in"),
            ("#6c6f6e", "number"),
            ("font-style", "attribute"),
            ("!important", "meta"),
            ("padding", "attribute"),
            ("0", "number"),
            ("14px", "number"),
            ("@media", "keyword"),
            ("max-width", "attribute"),
            ("600px", "number"),
            ("div", "selector-tag"),
            ("margin", "attribute"),
            ("0", "number"),
        ],
    );
}

#[test]
fn highlight_js_tokens_for_xml_markup() {
    expect(
        "xml",
        "<!DOCTYPE html>\n<html lang=\"en\">\n<!-- note -->\n<body class='a'>&amp; text<br/>\n<style>p { color: red; }</style>\n<script>let x = 1;</script>\n</body>\n</html>",
        &[
            ("<!DOCTYPE ", "meta"),
            ("html", "keyword"),
            (">", "meta"),
            ("<", "tag"),
            ("html", "name"),
            (" ", "tag"),
            ("lang", "attr"),
            ("=", "tag"),
            ("\"en\"", "string"),
            (">", "tag"),
            ("<!-- note -->", "comment"),
            ("<", "tag"),
            ("body", "name"),
            (" ", "tag"),
            ("class", "attr"),
            ("=", "tag"),
            ("'a'", "string"),
            (">", "tag"),
            ("&amp;", "symbol"),
            ("<", "tag"),
            ("br", "name"),
            ("/>", "tag"),
            ("<", "tag"),
            ("style", "name"),
            (">", "tag"),
            ("p", "selector-tag"),
            ("color", "attribute"),
            ("</", "tag"),
            ("style", "name"),
            (">", "tag"),
            ("<", "tag"),
            ("script", "name"),
            (">", "tag"),
            ("let", "keyword"),
            ("1", "number"),
            ("</", "tag"),
            ("script", "name"),
            (">", "tag"),
            ("</", "tag"),
            ("body", "name"),
            (">", "tag"),
            ("</", "tag"),
            ("html", "name"),
            (">", "tag"),
        ],
    );
}

#[test]
fn highlight_js_tokens_for_diff_patch() {
    expect(
        "diff",
        "diff --git a/x b/x\nindex 1..2 100644\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n context\n-old\n+new",
        &[
            ("diff --git a/x b/x", "comment"),
            ("index 1..2 100644", "comment"),
            ("--- a/x", "comment"),
            ("+++ b/x", "comment"),
            ("@@ -1,2 +1,2 @@", "meta"),
            ("-old", "deletion"),
            ("+new", "addition"),
        ],
    );
}

#[test]
fn highlight_js_tokens_for_shell_session() {
    expect(
        "shell",
        "$ echo \"hi\" | grep h\nhi\n$ ls -la /tmp",
        &[
            ("$ ", "meta.prompt"),
            ("echo", "built_in"),
            ("\"hi\"", "string"),
            ("$ ", "meta.prompt"),
            ("ls", "built_in"),
        ],
    );
}

