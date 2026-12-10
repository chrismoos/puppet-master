//! A port of the highlight.js 11 parse loop over grammars exported from the
//! dashboard's own highlight.js build by `scripts/hljs-grammars.mjs`.

use super::regex::{is_space, Captures, Exhausted, Regex};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

static SOURCE: &str = include_str!("grammars.json");
/// highlight.js gives up on a grammar that loops this often without advancing.
const MAX_ITERATIONS: usize = 100_000;
const ITERATION_RATIO: usize = 3;
const DEFAULT_KEYWORD_PATTERN: &str = "\\w+";

#[derive(Debug)]
enum ScopeSpec {
    Wrap(&'static str),
    Multi {
        emit: Vec<usize>,
        scopes: Vec<(usize, &'static str)>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Callback {
    Capture,
    Same,
    Shebang,
    Jsx,
}

#[derive(Debug)]
struct Mode {
    scope: Option<&'static str>,
    begin: Option<Regex>,
    end: Option<Regex>,
    begin_scope: Option<ScopeSpec>,
    end_scope: Option<ScopeSpec>,
    ends_with_parent: bool,
    ends_parent: bool,
    return_begin: bool,
    return_end: bool,
    exclude_begin: bool,
    exclude_end: bool,
    skip: bool,
    keywords: Option<HashMap<&'static str, &'static str>>,
    keyword_pattern: Regex,
    sub_language: Option<&'static str>,
    on_begin: Option<Callback>,
    on_end: Option<Callback>,
    skip_after_dot: bool,
    contains: Vec<usize>,
    starts: Option<usize>,
}

#[derive(Debug)]
pub struct Grammar {
    case_insensitive: bool,
    modes: Vec<Mode>,
}

fn document() -> &'static Value {
    static DOCUMENT: OnceLock<Value> = OnceLock::new();
    DOCUMENT.get_or_init(|| serde_json::from_str(SOURCE).unwrap_or(Value::Null))
}

/// The compiled grammar for a highlight.js language name, or `None` when it
/// is not bundled or uses a construct the regex engine does not support.
pub fn grammar(name: &str) -> Option<&'static Grammar> {
    static CACHE: OnceLock<Mutex<HashMap<&'static str, Option<&'static Grammar>>>> =
        OnceLock::new();
    let (key, value) = document().as_object()?.get_key_value(name)?;
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *cache.entry(key.as_str()).or_insert_with(|| {
        build(value)
            .ok()
            .map(|grammar| &*Box::leak(Box::new(grammar)))
    })
}

fn build(value: &'static Value) -> Result<Grammar, String> {
    let case_insensitive = value["caseInsensitive"].as_bool().unwrap_or(false);
    let unicode = value["unicode"].as_bool().unwrap_or(false);
    let modes = value["modes"]
        .as_array()
        .ok_or("grammar without modes")?
        .iter()
        .map(|mode| build_mode(mode, case_insensitive, unicode))
        .collect::<Result<Vec<_>, _>>()?;
    let count = modes.len();
    if modes.is_empty()
        || modes
            .iter()
            .flat_map(|mode| mode.contains.iter().chain(&mode.starts))
            .any(|&index| index >= count)
    {
        return Err("grammar refers to a missing mode".into());
    }
    Ok(Grammar {
        case_insensitive,
        modes,
    })
}

fn scope_spec(value: &'static Value) -> Option<ScopeSpec> {
    if value.is_null() {
        return None;
    }
    if let Some(wrap) = value["wrap"].as_str() {
        return Some(ScopeSpec::Wrap(wrap));
    }
    let emit = value["emit"]
        .as_array()?
        .iter()
        .filter_map(Value::as_u64)
        .map(|index| index as usize)
        .collect();
    let scopes = value["scopes"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(index, scope)| Some((index.parse().ok()?, scope.as_str()?)))
        .collect();
    Some(ScopeSpec::Multi { emit, scopes })
}

fn callback(value: &Value) -> Result<Option<Callback>, String> {
    Ok(match value.as_str() {
        None => None,
        Some("capture") => Some(Callback::Capture),
        Some("same") => Some(Callback::Same),
        Some("shebang") => Some(Callback::Shebang),
        Some("jsx") => Some(Callback::Jsx),
        Some(other) => return Err(format!("unknown callback {other}")),
    })
}

fn indices(value: &Value) -> Vec<usize> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .map(|index| index as usize)
        .collect()
}

fn build_mode(
    value: &'static Value,
    case_insensitive: bool,
    unicode: bool,
) -> Result<Mode, String> {
    let regex = |key: &str| {
        value[key]
            .as_str()
            .map(|source| Regex::new(source, case_insensitive, unicode))
            .transpose()
    };
    let flag = |key: &str| value[key].as_bool().unwrap_or(false);
    let keywords = value["keywords"].as_object().map(|groups| {
        let mut keywords = HashMap::new();
        for (scope, words) in groups {
            for word in words
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                keywords.insert(word, scope.as_str());
            }
        }
        keywords
    });
    Ok(Mode {
        scope: value["scope"].as_str(),
        begin: regex("begin")?,
        end: regex("end")?,
        begin_scope: scope_spec(&value["beginScope"]),
        end_scope: scope_spec(&value["endScope"]),
        ends_with_parent: flag("endsWithParent"),
        ends_parent: flag("endsParent"),
        return_begin: flag("returnBegin"),
        return_end: flag("returnEnd"),
        exclude_begin: flag("excludeBegin"),
        exclude_end: flag("excludeEnd"),
        skip: flag("skip"),
        keywords,
        keyword_pattern: match regex("keywordPattern")? {
            Some(pattern) => pattern,
            None => Regex::new(DEFAULT_KEYWORD_PATTERN, case_insensitive, unicode)?,
        },
        sub_language: value["subLanguage"].as_str(),
        on_begin: callback(&value["onBegin"])?,
        on_end: callback(&value["onEnd"])?,
        skip_after_dot: flag("skipAfterDot"),
        contains: indices(&value["contains"]),
        starts: value["starts"].as_u64().map(|index| index as usize),
    })
}

#[derive(Debug, Clone, Copy)]
struct Frame {
    mode: usize,
    captured: Option<(usize, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    Begin(usize),
    End,
}

#[derive(Debug)]
struct Found {
    rule: Rule,
    start: usize,
    end: usize,
    captures: Captures,
}

#[derive(Debug)]
pub struct Abort;

impl From<Exhausted> for Abort {
    fn from(_: Exhausted) -> Self {
        Abort
    }
}

pub type Emit<'e> = &'e mut dyn FnMut(usize, usize, &[&'static str]);

struct Run<'a, 'e> {
    grammar: &'static Grammar,
    text: &'a str,
    base: usize,
    frames: Vec<Frame>,
    stack: Vec<&'static str>,
    buffer: Option<(usize, usize)>,
    emit: Emit<'e>,
    continuations: HashMap<&'static str, Vec<Frame>>,
    last: Option<(Rule, usize)>,
    resume: Option<usize>,
}

/// Highlights `text` as one contiguous source, calling `emit` with each
/// piece of text in order and the scopes it sits in, outermost first.
pub fn highlight(grammar: &'static Grammar, text: &str, emit: Emit<'_>) -> Result<(), Abort> {
    let mut run = Run::new(grammar, text, 0, Vec::new(), None, emit);
    run.run()
}

/// The JSX `isTrulyOpeningTag` check from the JavaScript grammar.
fn truly_opening_tag(text: &str, start: usize, end: usize) -> bool {
    let rest = &text[end..];
    let next = rest.chars().next();
    if matches!(next, Some('<') | Some(',')) {
        return false;
    }
    if next == Some('>') {
        let closing = format!("</{}", text[start..end].get(1..).unwrap_or_default());
        if !rest.contains(&closing) {
            return false;
        }
    }
    let trimmed = rest.trim_start_matches(is_space);
    if trimmed.starts_with('=') {
        return false;
    }
    const EXTENDS: &str = "extends";
    !(trimmed.len() < rest.len()
        && trimmed
            .strip_prefix(EXTENDS)
            .and_then(|after| after.chars().next())
            .is_some_and(is_space))
}

impl<'a, 'e> Run<'a, 'e> {
    fn new(
        grammar: &'static Grammar,
        text: &'a str,
        base: usize,
        stack: Vec<&'static str>,
        continuation: Option<Vec<Frame>>,
        emit: Emit<'e>,
    ) -> Self {
        let frames = continuation.unwrap_or_else(|| {
            vec![Frame {
                mode: 0,
                captured: None,
            }]
        });
        let mut stack = stack;
        for frame in &frames[1..] {
            if let Some(scope) = grammar.modes[frame.mode].scope {
                stack.push(scope);
            }
        }
        Self {
            grammar,
            text,
            base,
            frames,
            stack,
            buffer: None,
            emit,
            continuations: HashMap::new(),
            last: None,
            resume: None,
        }
    }

    fn mode(&self, index: usize) -> &'static Mode {
        &self.grammar.modes[index]
    }

    fn top(&self) -> &'static Mode {
        self.mode(self.frames[self.frames.len() - 1].mode)
    }

    fn char_len(&self, at: usize) -> Option<usize> {
        self.text.get(at..)?.chars().next().map(char::len_utf8)
    }

    fn run(&mut self) -> Result<(), Abort> {
        let mut index = 0;
        let mut iterations = 0;
        loop {
            iterations += 1;
            if iterations > MAX_ITERATIONS && iterations > index * ITERATION_RATIO {
                return Err(Abort);
            }
            let resume = self.resume.take();
            let Some(found) = self.scan(index, resume)? else {
                break;
            };
            self.push_buffer(index, found.start);
            match self.lexeme(found)? {
                Some(next) => index = next,
                None => return self.finish(self.text.len()),
            }
        }
        self.finish(index)
    }

    fn finish(&mut self, index: usize) -> Result<(), Abort> {
        self.push_buffer(index, self.text.len());
        self.process_buffer()
    }

    fn push_buffer(&mut self, start: usize, end: usize) {
        if start >= end {
            return;
        }
        self.buffer = Some(match self.buffer {
            Some((from, to)) => (from.min(start), to.max(end)),
            None => (start, end),
        });
    }

    fn scan(&self, from: usize, resume: Option<usize>) -> Result<Option<Found>, Abort> {
        let mut at = from;
        if let Some(first) = resume {
            if let Some(found) = self.try_at(at, first)? {
                return Ok(Some(found));
            }
            match self.char_len(at) {
                Some(len) => at += len,
                None => return Ok(None),
            }
        }
        loop {
            if let Some(found) = self.try_at(at, 0)? {
                return Ok(Some(found));
            }
            match self.char_len(at) {
                Some(len) => at += len,
                None => return Ok(None),
            }
        }
    }

    fn try_at(&self, at: usize, first: usize) -> Result<Option<Found>, Abort> {
        let top = self.top();
        for (rule, &child) in top.contains.iter().enumerate().skip(first) {
            let Some(begin) = &self.mode(child).begin else {
                continue;
            };
            if let Some(captures) = begin.match_at(self.text, at)? {
                return Ok(Some(found(Rule::Begin(rule), captures)));
            }
        }
        Ok(self
            .terminator(self.frames.len() - 1, at)?
            .map(|captures| found(Rule::End, captures)))
    }

    fn terminator(&self, frame: usize, at: usize) -> Result<Option<Captures>, Abort> {
        let mode = self.mode(self.frames[frame].mode);
        if let Some(end) = &mode.end {
            if let Some(captures) = end.match_at(self.text, at)? {
                return Ok(Some(captures));
            }
        }
        if mode.ends_with_parent && frame > 0 {
            return self.terminator(frame - 1, at);
        }
        Ok(None)
    }

    /// Handles one match and returns where scanning resumes, or `None` when
    /// the text is used up.
    fn lexeme(&mut self, found: Found) -> Result<Option<usize>, Abort> {
        let empty = found.start == found.end;
        let after_begin_here =
            matches!(self.last, Some((Rule::Begin(_), start)) if start == found.start);
        if empty && found.rule == Rule::End && after_begin_here {
            let Some(len) = self.char_len(found.start) else {
                return Ok(None);
            };
            self.push_buffer(found.start, found.start + len);
            return Ok(Some(found.start + len));
        }
        self.last = Some((found.rule, found.start));
        let advance = match found.rule {
            Rule::Begin(rule) => self.begin(rule, &found)?,
            Rule::End => match self.end(&found)? {
                Some(advance) => advance,
                None => {
                    self.push_buffer(found.start, found.end);
                    found.end - found.start
                }
            },
        };
        Ok(Some(found.start + advance))
    }

    fn ignore(&mut self, rule: usize, found: &Found) -> usize {
        if rule + 1 == self.top().contains.len() {
            let len = self.char_len(found.start).unwrap_or(0);
            self.push_buffer(found.start, found.start + len);
            len
        } else {
            self.resume = Some(rule + 1);
            0
        }
    }

    fn begin(&mut self, rule: usize, found: &Found) -> Result<usize, Abort> {
        let index = self.top().contains[rule];
        let mode = self.mode(index);
        if mode.skip_after_dot && self.text[..found.start].ends_with('.') {
            return Ok(self.ignore(rule, found));
        }
        let mut captured = None;
        match mode.on_begin {
            Some(Callback::Shebang) if found.start != 0 => return Ok(self.ignore(rule, found)),
            Some(Callback::Jsx) if !truly_opening_tag(self.text, found.start, found.end) => {
                return Ok(self.ignore(rule, found));
            }
            Some(Callback::Capture) => captured = found.captures.get(1).copied().flatten(),
            _ => {}
        }
        if mode.skip {
            self.push_buffer(found.start, found.end);
        } else {
            if mode.exclude_begin {
                self.push_buffer(found.start, found.end);
            }
            self.process_buffer()?;
            if !mode.return_begin && !mode.exclude_begin {
                self.buffer = (found.start < found.end).then_some((found.start, found.end));
            }
        }
        self.start_mode(index, found, captured)?;
        Ok(if mode.return_begin {
            0
        } else {
            found.end - found.start
        })
    }

    fn start_mode(
        &mut self,
        index: usize,
        found: &Found,
        captured: Option<(usize, usize)>,
    ) -> Result<(), Abort> {
        let mode = self.mode(index);
        if let Some(scope) = mode.scope {
            self.stack.push(scope);
        }
        match &mode.begin_scope {
            Some(ScopeSpec::Wrap(scope)) => {
                if let Some((start, end)) = self.buffer.take() {
                    self.keyword(start, end, scope);
                }
            }
            Some(ScopeSpec::Multi { emit, scopes }) => {
                self.multi(emit, scopes, &found.captures)?;
                self.buffer = None;
            }
            None => {}
        }
        self.frames.push(Frame {
            mode: index,
            captured,
        });
        Ok(())
    }

    fn end_frame(&self, frame: usize, found: &Found) -> Result<Option<usize>, Abort> {
        let state = self.frames[frame];
        let mode = self.mode(state.mode);
        let remainder = &self.text[found.start..];
        let matched = match &mode.end {
            Some(end) => end.match_at(remainder, 0)?.is_some(),
            None => false,
        };
        if matched {
            let text =
                |range: Option<(usize, usize)>| range.map(|(start, end)| &self.text[start..end]);
            let same = mode.on_end != Some(Callback::Same)
                || text(state.captured) == text(found.captures.get(1).copied().flatten());
            if same {
                let mut target = frame;
                while self.mode(self.frames[target].mode).ends_parent && target > 0 {
                    target -= 1;
                }
                return Ok(Some(target));
            }
        }
        if mode.ends_with_parent && frame > 0 {
            return self.end_frame(frame - 1, found);
        }
        Ok(None)
    }

    fn end(&mut self, found: &Found) -> Result<Option<usize>, Abort> {
        let Some(target) = self.end_frame(self.frames.len() - 1, found)? else {
            return Ok(None);
        };
        let origin = self.top();
        match &origin.end_scope {
            Some(ScopeSpec::Wrap(scope)) => {
                self.process_buffer()?;
                self.keyword(found.start, found.end, scope);
            }
            Some(ScopeSpec::Multi { emit, scopes }) => {
                self.process_buffer()?;
                self.multi(emit, scopes, &found.captures)?;
            }
            None if origin.skip => self.push_buffer(found.start, found.end),
            None => {
                if !(origin.return_end || origin.exclude_end) {
                    self.push_buffer(found.start, found.end);
                }
                self.process_buffer()?;
                if origin.exclude_end {
                    self.buffer = (found.start < found.end).then_some((found.start, found.end));
                }
            }
        }
        let ended = self.frames[target].mode;
        while let Some(frame) = self.frames.pop() {
            if self.mode(frame.mode).scope.is_some() {
                self.stack.pop();
            }
            if self.frames.len() <= target {
                break;
            }
        }
        if self.frames.is_empty() {
            return Err(Abort);
        }
        if let Some(starts) = self.mode(ended).starts {
            self.start_mode(starts, found, None)?;
        }
        Ok(Some(if origin.return_end {
            0
        } else {
            found.end - found.start
        }))
    }

    fn emit_text(&mut self, start: usize, end: usize) {
        if start < end {
            (self.emit)(self.base + start, self.base + end, &self.stack);
        }
    }

    fn keyword(&mut self, start: usize, end: usize, scope: &'static str) {
        if start == end {
            return;
        }
        self.stack.push(scope);
        self.emit_text(start, end);
        self.stack.pop();
    }

    fn multi(
        &mut self,
        emit: &[usize],
        scopes: &[(usize, &'static str)],
        captures: &Captures,
    ) -> Result<(), Abort> {
        for &group in emit {
            let Some(Some((start, end))) = captures.get(group).copied() else {
                continue;
            };
            match scopes.iter().find(|(index, _)| *index == group) {
                Some((_, scope)) => self.keyword(start, end, scope),
                None => self.keywords(start, end)?,
            }
        }
        Ok(())
    }

    fn process_buffer(&mut self) -> Result<(), Abort> {
        let Some((start, end)) = self.buffer.take() else {
            return Ok(());
        };
        match self.top().sub_language {
            Some(language) => self.sub_language(language, start, end),
            None => self.keywords(start, end),
        }
    }

    /// Keywords are matched in the buffer on its own, so a pattern's `\b`
    /// cannot see the text before the buffer.
    fn keywords(&mut self, start: usize, end: usize) -> Result<(), Abort> {
        let mode = self.top();
        let Some(keywords) = &mode.keywords else {
            self.emit_text(start, end);
            return Ok(());
        };
        let text = self.text;
        let buffer = &text[start..end];
        let mut plain = 0;
        let mut at = 0;
        while at <= buffer.len() {
            let Some(captures) = mode.keyword_pattern.find(buffer, at)? else {
                break;
            };
            let Some((from, to)) = captures[0] else {
                break;
            };
            let word = &buffer[from..to];
            let scope = if self.grammar.case_insensitive {
                keywords.get(word.to_lowercase().as_str()).copied()
            } else {
                keywords.get(word).copied()
            };
            if let Some(scope) = scope {
                self.emit_text(start + plain, start + from);
                self.keyword(start + from, start + to, scope);
                plain = to;
            }
            at = if to > from {
                to
            } else {
                match buffer[to..].chars().next() {
                    Some(c) => to + c.len_utf8(),
                    None => break,
                }
            };
        }
        self.emit_text(start + plain, end);
        Ok(())
    }

    fn sub_language(
        &mut self,
        language: &'static str,
        start: usize,
        end: usize,
    ) -> Result<(), Abort> {
        let Some(grammar) = (!language.is_empty()).then(|| grammar(language)).flatten() else {
            self.emit_text(start, end);
            return Ok(());
        };
        let continuation = self.continuations.remove(language);
        let text = self.text;
        let mut nested = Run::new(
            grammar,
            &text[start..end],
            self.base + start,
            self.stack.clone(),
            continuation,
            &mut *self.emit,
        );
        nested.run()?;
        let frames = nested.frames;
        self.continuations.insert(language, frames);
        Ok(())
    }
}

fn found(rule: Rule, captures: Captures) -> Found {
    let (start, end) = captures[0].unwrap_or_default();
    Found {
        rule,
        start,
        end,
        captures,
    }
}
