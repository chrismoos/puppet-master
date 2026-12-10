import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../../../", import.meta.url));
const require = createRequire(resolve(root, "package.json"));
const hljs = require("highlight.js/lib/core");

const LANGUAGES = [
  "bash", "c", "cpp", "csharp", "css", "diff", "dockerfile", "go", "ini", "java", "javascript",
  "json", "kotlin", "lua", "makefile", "markdown", "objectivec", "perl", "php", "protobuf",
  "python", "ruby", "rust", "scss", "shell", "sql", "swift", "typescript", "xml", "yaml",
];
const out = resolve(root, "apps/client/src/ui/code_highlight/grammars.json");

const callback = (fn, language) => {
  if (!fn) return undefined;
  const source = fn.toString();
  if (source.includes("_beginMatch = m[1]")) return "capture";
  if (source.includes("_beginMatch !== m[1]")) return "same";
  if (source.includes("m.index !== 0")) return "shebang";
  if (source.includes("afterMatchIndex")) return "jsx";
  if (source.includes('before === "."')) return "dot";
  throw new Error(`${language}: unknown callback ${source}`);
};

const source = (re) => (re == null ? undefined : typeof re === "string" ? re : re.source);

function exportLanguage(name) {
  hljs.registerLanguage(name, require(`highlight.js/lib/languages/${name}`));
  hljs.highlight("", { language: name, ignoreIllegals: true });
  const language = hljs.getLanguage(name);
  const aliases = language.classNameAliases ?? {};
  const alias = (scope) => (scope && aliases[scope]) || scope;
  const ids = new Map();
  const modes = [];
  const visit = (mode) => {
    if (ids.has(mode)) return ids.get(mode);
    const id = modes.length;
    ids.set(mode, id);
    const entry = {};
    modes.push(entry);
    if (typeof mode.scope === "string" && mode.scope) entry.scope = alias(mode.scope);
    if (mode !== language) entry.begin = source(mode.begin);
    if (mode.end) entry.end = source(mode.end);
    for (const [key, field] of [["beginScope", "beginScope"], ["endScope", "endScope"]]) {
      const value = mode[key];
      if (!value) continue;
      if (value._wrap) entry[field] = { wrap: alias(value._wrap) };
      else if (value._multi) {
        const emit = Object.keys(value._emit).map(Number).sort((a, b) => a - b);
        const scopes = {};
        for (const index of emit) if (value[index]) scopes[index] = alias(value[index]);
        entry[field] = { emit, scopes };
      }
    }
    for (const flag of ["endsWithParent", "endsParent", "returnBegin", "returnEnd", "excludeBegin", "excludeEnd", "skip"]) {
      if (mode[flag]) entry[flag] = true;
    }
    if (mode.keywords) {
      const keywords = {};
      for (const [word, [scope]] of Object.entries(mode.keywords)) {
        if (scope.startsWith("_")) continue;
        (keywords[alias(scope)] ??= []).push(word);
      }
      entry.keywords = keywords;
      const pattern = source(mode.keywordPatternRe);
      if (pattern !== "\\w+") entry.keywordPattern = pattern;
    }
    if (typeof mode.subLanguage === "string") entry.subLanguage = mode.subLanguage;
    else if (mode.subLanguage) entry.subLanguage = "";
    const onBegin = callback(mode["on:begin"], name);
    if (onBegin) entry.onBegin = onBegin;
    const onEnd = callback(mode["on:end"], name);
    if (onEnd) entry.onEnd = onEnd;
    if (callback(mode.__beforeBegin, name)) entry.skipAfterDot = true;
    entry.contains = (mode.contains ?? []).map(visit);
    if (!entry.contains.length) delete entry.contains;
    if (mode.starts) entry.starts = visit(mode.starts);
    return id;
  };
  visit(language);
  return {
    caseInsensitive: Boolean(language.case_insensitive),
    unicode: Boolean(language.unicodeRegex),
    modes,
  };
}

const grammars = {};
for (const name of LANGUAGES) grammars[name] = exportLanguage(name);
writeFileSync(out, `${JSON.stringify(grammars)}\n`);
