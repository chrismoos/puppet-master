//! The subset of ECMAScript regular expressions the bundled highlight.js
//! grammars use, matched with the same leftmost, ordered-alternation,
//! backtracking semantics and the `m` flag always on.

const ASCII: usize = 128;
const BITS: usize = 64;
/// A match attempt that runs this many steps is abandoned, so one
/// pathological pattern costs the colors rather than freezing the view.
const STEP_LIMIT: usize = 2_000_000;
const HEX: u32 = 16;
const CONTROL_MASK: u32 = 0x1f;

#[derive(Debug)]
pub struct Exhausted;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Digit,
    Word,
    Space,
    Letter,
    IdentifierStart,
    IdentifierContinue,
}

#[derive(Clone, Debug)]
enum Item {
    Range(char, char),
    Class(Class, bool),
}

#[derive(Clone, Debug)]
struct Set {
    items: Vec<Item>,
    negated: bool,
}

#[derive(Clone, Debug)]
enum Node {
    Empty,
    Literal(char),
    Any,
    Set(Set),
    LineStart,
    LineEnd,
    WordBoundary(bool),
    Group(Box<Node>, Option<usize>),
    Concat(Vec<Node>),
    Alternation(Vec<(Node, Option<Filter>)>),
    Repeat {
        node: Box<Node>,
        min: u32,
        max: Option<u32>,
        greedy: bool,
    },
    Lookahead(Box<Node>, bool),
    Backreference(usize),
}

/// The characters a match can begin with: ASCII as a bitmap, and whether
/// any other character can.
#[derive(Clone, Copy, Debug, Default)]
struct Filter {
    ascii: [u64; ASCII / BITS],
    other: bool,
}

impl Filter {
    fn insert(&mut self, c: char) {
        let code = c as usize;
        if code < ASCII {
            self.ascii[code / BITS] |= 1 << (code % BITS);
        } else {
            self.other = true;
        }
    }
    fn union(&mut self, other: &Filter) {
        for (mine, theirs) in self.ascii.iter_mut().zip(other.ascii) {
            *mine |= theirs;
        }
        self.other |= other.other;
    }
    fn admits(&self, c: char) -> bool {
        let code = c as usize;
        if code < ASCII {
            self.ascii[code / BITS] & (1 << (code % BITS)) != 0
        } else {
            self.other
        }
    }
}

#[derive(Clone, Debug)]
pub struct Regex {
    node: Node,
    groups: usize,
    case_insensitive: bool,
    first: Option<Filter>,
}

pub type Captures = Vec<Option<(usize, usize)>>;

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

pub(super) fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0b}' | '\u{0c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

impl Class {
    fn contains(self, c: char) -> bool {
        match self {
            Class::Digit => c.is_ascii_digit(),
            Class::Word => is_word(c),
            Class::Space => is_space(c),
            Class::Letter | Class::IdentifierStart => c.is_alphabetic(),
            Class::IdentifierContinue => c.is_alphanumeric() || c == '_',
        }
    }
}

fn case_variants(c: char) -> [char; 3] {
    fn single(mut mapped: impl Iterator<Item = char>, c: char) -> char {
        match (mapped.next(), mapped.next()) {
            (Some(only), None) => only,
            _ => c,
        }
    }
    [c, single(c.to_lowercase(), c), single(c.to_uppercase(), c)]
}

impl Set {
    fn contains_exact(&self, c: char) -> bool {
        self.items.iter().any(|item| match *item {
            Item::Range(low, high) => (low..=high).contains(&c),
            Item::Class(class, negated) => class.contains(c) != negated,
        })
    }
    fn contains(&self, c: char, case_insensitive: bool) -> bool {
        let found = if case_insensitive {
            case_variants(c)
                .into_iter()
                .any(|variant| self.contains_exact(variant))
        } else {
            self.contains_exact(c)
        };
        found != self.negated
    }
}

struct Parser<'a> {
    chars: Vec<char>,
    at: usize,
    groups: usize,
    unicode: bool,
    source: &'a str,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }
    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.at + offset).copied()
    }
    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.at += 1;
            true
        } else {
            false
        }
    }
    fn error(&self, message: &str) -> String {
        format!("{message} at {} in /{}/", self.at, self.source)
    }

    fn alternation(&mut self) -> Result<Node, String> {
        let mut branches = vec![self.concat()?];
        while self.eat('|') {
            branches.push(self.concat()?);
        }
        Ok(if branches.len() == 1 {
            branches.pop().unwrap_or(Node::Empty)
        } else {
            Node::Alternation(branches.into_iter().map(|branch| (branch, None)).collect())
        })
    }

    fn concat(&mut self) -> Result<Node, String> {
        let mut nodes = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let atom = self.atom()?;
            nodes.push(self.quantified(atom)?);
        }
        Ok(match nodes.len() {
            0 => Node::Empty,
            1 => nodes.pop().unwrap_or(Node::Empty),
            _ => Node::Concat(nodes),
        })
    }

    fn number(&mut self) -> Option<u32> {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        if start == self.at {
            return None;
        }
        self.chars[start..self.at]
            .iter()
            .collect::<String>()
            .parse()
            .ok()
    }

    fn braces(&mut self) -> Option<(u32, Option<u32>)> {
        let start = self.at;
        if !self.eat('{') {
            return None;
        }
        let bounds = (|| {
            let min = self.number()?;
            let max = if self.eat(',') {
                if self.peek() == Some('}') {
                    None
                } else {
                    Some(self.number()?)
                }
            } else {
                Some(min)
            };
            self.eat('}').then_some((min, max))
        })();
        if bounds.is_none() {
            self.at = start;
        }
        bounds
    }

    fn quantified(&mut self, atom: Node) -> Result<Node, String> {
        let (min, max) = match self.peek() {
            Some('*') => {
                self.at += 1;
                (0, None)
            }
            Some('+') => {
                self.at += 1;
                (1, None)
            }
            Some('?') => {
                self.at += 1;
                (0, Some(1))
            }
            Some('{') => match self.braces() {
                Some(bounds) => bounds,
                None => return Ok(atom),
            },
            _ => return Ok(atom),
        };
        let greedy = !self.eat('?');
        if matches!(
            atom,
            Node::LineStart | Node::LineEnd | Node::WordBoundary(_)
        ) {
            return Err(self.error("quantified assertion"));
        }
        Ok(Node::Repeat {
            node: Box::new(atom),
            min,
            max,
            greedy,
        })
    }

    fn atom(&mut self) -> Result<Node, String> {
        let Some(c) = self.peek() else {
            return Err(self.error("unexpected end"));
        };
        self.at += 1;
        match c {
            '(' => self.group(),
            '[' => self.set().map(Node::Set),
            '.' => Ok(Node::Any),
            '^' => Ok(Node::LineStart),
            '$' => Ok(Node::LineEnd),
            '\\' => self.escape(),
            '*' | '+' | '?' => Err(self.error("nothing to repeat")),
            '{' => {
                self.at -= 1;
                if self.braces().is_some() {
                    return Err(self.error("nothing to repeat"));
                }
                self.at += 1;
                Ok(Node::Literal('{'))
            }
            other => Ok(Node::Literal(other)),
        }
    }

    fn group(&mut self) -> Result<Node, String> {
        let node = if self.eat('?') {
            match self.peek() {
                Some(':') => {
                    self.at += 1;
                    Node::Group(Box::new(self.alternation()?), None)
                }
                Some('=') | Some('!') => {
                    let negated = self.peek() == Some('!');
                    self.at += 1;
                    Node::Lookahead(Box::new(self.alternation()?), negated)
                }
                Some('<') if !matches!(self.peek_at(1), Some('=') | Some('!')) => {
                    while self.peek().is_some_and(|c| c != '>') {
                        self.at += 1;
                    }
                    if !self.eat('>') {
                        return Err(self.error("unterminated group name"));
                    }
                    self.groups += 1;
                    let index = self.groups;
                    Node::Group(Box::new(self.alternation()?), Some(index))
                }
                _ => return Err(self.error("unsupported group")),
            }
        } else {
            self.groups += 1;
            let index = self.groups;
            Node::Group(Box::new(self.alternation()?), Some(index))
        };
        if !self.eat(')') {
            return Err(self.error("unterminated group"));
        }
        Ok(node)
    }

    fn hex(&mut self, digits: usize) -> Option<char> {
        let text: String = self.chars.get(self.at..self.at + digits)?.iter().collect();
        let value = u32::from_str_radix(&text, HEX).ok()?;
        self.at += digits;
        char::from_u32(value)
    }

    fn property(&mut self) -> Result<Class, String> {
        if !self.eat('{') {
            return Err(self.error("property without braces"));
        }
        let start = self.at;
        while self.peek().is_some_and(|c| c != '}') {
            self.at += 1;
        }
        let name: String = self.chars[start..self.at].iter().collect();
        if !self.eat('}') {
            return Err(self.error("unterminated property"));
        }
        match name.as_str() {
            "L" | "Letter" | "Alphabetic" => Ok(Class::Letter),
            "XID_Start" | "ID_Start" => Ok(Class::IdentifierStart),
            "XID_Continue" | "ID_Continue" => Ok(Class::IdentifierContinue),
            _ => Err(self.error("unsupported property")),
        }
    }

    /// The character an escape stands for, for the escapes that mean the
    /// same inside and outside a class.
    fn character_escape(&mut self, c: char) -> Result<char, String> {
        Ok(match c {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'v' => '\u{0b}',
            'f' => '\u{0c}',
            '0' => '\0',
            'x' => self.hex(2).unwrap_or('x'),
            'u' => {
                if self.unicode && self.peek() == Some('{') {
                    self.at += 1;
                    let start = self.at;
                    while self.peek().is_some_and(|c| c != '}') {
                        self.at += 1;
                    }
                    let text: String = self.chars[start..self.at].iter().collect();
                    self.eat('}');
                    u32::from_str_radix(&text, HEX)
                        .ok()
                        .and_then(char::from_u32)
                        .ok_or_else(|| self.error("bad code point"))?
                } else {
                    self.hex(4).unwrap_or('u')
                }
            }
            'c' => match self.peek() {
                Some(letter) if letter.is_ascii_alphabetic() => {
                    self.at += 1;
                    char::from_u32(letter as u32 & CONTROL_MASK).unwrap_or('c')
                }
                _ => '\\',
            },
            other => other,
        })
    }

    fn class_escape(c: char) -> Option<Item> {
        match c {
            'd' => Some(Item::Class(Class::Digit, false)),
            'D' => Some(Item::Class(Class::Digit, true)),
            'w' => Some(Item::Class(Class::Word, false)),
            'W' => Some(Item::Class(Class::Word, true)),
            's' => Some(Item::Class(Class::Space, false)),
            'S' => Some(Item::Class(Class::Space, true)),
            _ => None,
        }
    }

    fn escape(&mut self) -> Result<Node, String> {
        let Some(c) = self.peek() else {
            return Err(self.error("trailing backslash"));
        };
        self.at += 1;
        if let Some(item) = Self::class_escape(c) {
            return Ok(Node::Set(Set {
                items: vec![item],
                negated: false,
            }));
        }
        match c {
            'b' => return Ok(Node::WordBoundary(true)),
            'B' => return Ok(Node::WordBoundary(false)),
            '1'..='9' => {
                self.at -= 1;
                let index = self.number().unwrap_or_default();
                return Ok(Node::Backreference(index as usize));
            }
            'p' | 'P' if self.unicode => {
                let class = self.property()?;
                return Ok(Node::Set(Set {
                    items: vec![Item::Class(class, c == 'P')],
                    negated: false,
                }));
            }
            _ => {}
        }
        self.character_escape(c).map(Node::Literal)
    }

    fn set_atom(&mut self) -> Result<Item, String> {
        let Some(c) = self.peek() else {
            return Err(self.error("unterminated class"));
        };
        self.at += 1;
        if c != '\\' {
            return Ok(Item::Range(c, c));
        }
        let Some(escaped) = self.peek() else {
            return Err(self.error("unterminated class"));
        };
        self.at += 1;
        if let Some(item) = Self::class_escape(escaped) {
            return Ok(item);
        }
        if matches!(escaped, 'p' | 'P') && self.unicode {
            return Ok(Item::Class(self.property()?, escaped == 'P'));
        }
        let value = if escaped == 'b' {
            '\u{08}'
        } else {
            self.character_escape(escaped)?
        };
        Ok(Item::Range(value, value))
    }

    fn set(&mut self) -> Result<Set, String> {
        let negated = self.eat('^');
        let mut items = Vec::new();
        loop {
            match self.peek() {
                None => return Err(self.error("unterminated class")),
                Some(']') => {
                    self.at += 1;
                    break;
                }
                _ => {}
            }
            let low = self.set_atom()?;
            if self.peek() == Some('-') && self.peek_at(1).is_some_and(|c| c != ']') {
                self.at += 1;
                let high = self.set_atom()?;
                match (&low, &high) {
                    (Item::Range(start, _), Item::Range(end, _)) => {
                        items.push(Item::Range(*start, *end));
                    }
                    _ => {
                        items.push(low);
                        items.push(Item::Range('-', '-'));
                        items.push(high);
                    }
                }
            } else {
                items.push(low);
            }
        }
        Ok(Set { items, negated })
    }
}

/// What a node can start with, and whether it can match without consuming.
fn filter_of(node: &Node, case_insensitive: bool) -> (Filter, bool) {
    let mut filter = Filter::default();
    let single = |filter: &mut Filter, test: &dyn Fn(char) -> bool| {
        for code in 0..ASCII as u32 {
            if let Some(c) = char::from_u32(code) {
                if test(c) {
                    filter.insert(c);
                }
            }
        }
        filter.other = true;
    };
    match node {
        Node::Literal(c) => {
            if case_insensitive {
                for variant in case_variants(*c) {
                    filter.insert(variant);
                }
            } else {
                filter.insert(*c);
            }
            (filter, false)
        }
        Node::Any => {
            single(&mut filter, &|c| !is_line_terminator(c));
            (filter, false)
        }
        Node::Set(set) => {
            single(&mut filter, &|c| set.contains(c, case_insensitive));
            (filter, false)
        }
        Node::Empty
        | Node::LineStart
        | Node::LineEnd
        | Node::WordBoundary(_)
        | Node::Lookahead(..) => (filter, true),
        Node::Backreference(_) => {
            single(&mut filter, &|_| true);
            (filter, true)
        }
        Node::Group(inner, _) => filter_of(inner, case_insensitive),
        Node::Concat(nodes) => {
            for node in nodes {
                let (next, nullable) = filter_of(node, case_insensitive);
                filter.union(&next);
                if !nullable {
                    return (filter, false);
                }
            }
            (filter, true)
        }
        Node::Alternation(branches) => {
            let mut nullable = false;
            for (branch, _) in branches {
                let (next, empty) = filter_of(branch, case_insensitive);
                filter.union(&next);
                nullable |= empty;
            }
            (filter, nullable)
        }
        Node::Repeat { node, min, .. } => {
            let (next, nullable) = filter_of(node, case_insensitive);
            (next, nullable || *min == 0)
        }
    }
}

fn refilter(node: &mut Node, case_insensitive: bool) {
    match node {
        Node::Group(inner, _) | Node::Lookahead(inner, _) => refilter(inner, case_insensitive),
        Node::Repeat { node, .. } => refilter(node, case_insensitive),
        Node::Concat(nodes) => {
            for node in nodes {
                refilter(node, case_insensitive);
            }
        }
        Node::Alternation(branches) => {
            for (branch, filter) in branches {
                refilter(branch, case_insensitive);
                let (next, nullable) = filter_of(branch, case_insensitive);
                *filter = (!nullable).then_some(next);
            }
        }
        _ => {}
    }
}

struct Context<'t> {
    text: &'t str,
    case_insensitive: bool,
    captures: Captures,
    steps: usize,
}

impl Context<'_> {
    fn next(&self, at: usize) -> Option<char> {
        self.text.get(at..)?.chars().next()
    }
    fn previous(&self, at: usize) -> Option<char> {
        self.text.get(..at)?.chars().next_back()
    }
    fn same(&self, a: char, b: char) -> bool {
        a == b
            || (self.case_insensitive && {
                let [_, lower_a, upper_a] = case_variants(a);
                let [_, lower_b, upper_b] = case_variants(b);
                lower_a == lower_b || upper_a == upper_b
            })
    }
}

type Next<'k, 't> = &'k mut dyn FnMut(usize, &mut Context<'t>) -> bool;

/// A node that always consumes exactly one character, and the test for it.
fn single_char(node: &Node) -> Option<&Node> {
    match node {
        Node::Literal(_) | Node::Any | Node::Set(_) => Some(node),
        Node::Group(inner, _) => single_char(inner).map(|_| node),
        Node::Alternation(branches) => branches
            .iter()
            .all(|(branch, _)| single_char(branch).is_some())
            .then_some(node),
        _ => None,
    }
}

fn accepts(node: &Node, c: char, cx: &Context) -> bool {
    match node {
        Node::Literal(expected) => cx.same(*expected, c),
        Node::Any => !is_line_terminator(c),
        Node::Set(set) => set.contains(c, cx.case_insensitive),
        Node::Group(inner, _) => accepts(inner, c, cx),
        Node::Alternation(branches) => branches.iter().any(|(branch, _)| accepts(branch, c, cx)),
        _ => false,
    }
}

fn run<'t>(node: &Node, at: usize, cx: &mut Context<'t>, next: Next<'_, 't>) -> bool {
    cx.steps += 1;
    if cx.steps > STEP_LIMIT {
        return false;
    }
    match node {
        Node::Empty => next(at, cx),
        Node::Literal(_) | Node::Any | Node::Set(_) => match cx.next(at) {
            Some(c) if accepts(node, c, cx) => next(at + c.len_utf8(), cx),
            _ => false,
        },
        Node::LineStart => {
            let ok = at == 0 || cx.previous(at).is_some_and(is_line_terminator);
            ok && next(at, cx)
        }
        Node::LineEnd => {
            let ok = cx.next(at).is_none_or(is_line_terminator);
            ok && next(at, cx)
        }
        Node::WordBoundary(wanted) => {
            let before = cx.previous(at).is_some_and(is_word);
            let after = cx.next(at).is_some_and(is_word);
            ((before != after) == *wanted) && next(at, cx)
        }
        Node::Group(inner, None) => run(inner, at, cx, next),
        Node::Group(inner, Some(index)) => {
            let index = *index;
            run(inner, at, cx, &mut |end, cx| {
                let previous = cx.captures[index];
                cx.captures[index] = Some((at, end));
                if next(end, cx) {
                    return true;
                }
                cx.captures[index] = previous;
                false
            })
        }
        Node::Concat(nodes) => sequence(nodes, at, cx, next),
        Node::Alternation(branches) => {
            let upcoming = cx.next(at);
            for (branch, filter) in branches {
                if let Some(filter) = filter {
                    if !upcoming.is_some_and(|c| filter.admits(c)) {
                        continue;
                    }
                }
                if run(branch, at, cx, next) {
                    return true;
                }
            }
            false
        }
        Node::Repeat {
            node,
            min,
            max,
            greedy,
        } => {
            if single_char(node).is_some() {
                repeat_single(node, *min, *max, *greedy, at, cx, next)
            } else {
                repeat(node, *min, *max, *greedy, 0, at, cx, next)
            }
        }
        Node::Lookahead(inner, negated) => {
            let saved = cx.captures.clone();
            let found = run(inner, at, cx, &mut |_, _| true);
            if *negated {
                cx.captures = saved;
                !found && next(at, cx)
            } else if found {
                if next(at, cx) {
                    true
                } else {
                    cx.captures = saved;
                    false
                }
            } else {
                cx.captures = saved;
                false
            }
        }
        Node::Backreference(index) => {
            let Some(Some((start, end))) = cx.captures.get(*index).copied() else {
                return next(at, cx);
            };
            let text = cx.text;
            let mut position = at;
            for expected in text[start..end].chars() {
                match cx.next(position) {
                    Some(c) if cx.same(expected, c) => position += c.len_utf8(),
                    _ => return false,
                }
            }
            next(position, cx)
        }
    }
}

fn sequence<'t>(nodes: &[Node], at: usize, cx: &mut Context<'t>, next: Next<'_, 't>) -> bool {
    match nodes.split_first() {
        None => next(at, cx),
        Some((first, rest)) => run(first, at, cx, &mut |end, cx| sequence(rest, end, cx, next)),
    }
}

fn repeat_single<'t>(
    node: &Node,
    min: u32,
    max: Option<u32>,
    greedy: bool,
    at: usize,
    cx: &mut Context<'t>,
    next: Next<'_, 't>,
) -> bool {
    let within = |count: usize| max.is_none_or(|max| count < max as usize);
    if greedy {
        let mut ends = vec![at];
        let mut position = at;
        while within(ends.len() - 1) {
            match cx.next(position) {
                Some(c) if accepts(node, c, cx) => {
                    position += c.len_utf8();
                    ends.push(position);
                }
                _ => break,
            }
        }
        let count = ends.len() - 1;
        if count < min as usize {
            return false;
        }
        for &end in ends[min as usize..].iter().rev() {
            cx.steps += 1;
            if cx.steps > STEP_LIMIT {
                return false;
            }
            if next(end, cx) {
                return true;
            }
        }
        false
    } else {
        let mut count = 0;
        let mut position = at;
        loop {
            if count >= min as usize {
                cx.steps += 1;
                if cx.steps > STEP_LIMIT {
                    return false;
                }
                if next(position, cx) {
                    return true;
                }
            }
            if !within(count) {
                return false;
            }
            match cx.next(position) {
                Some(c) if accepts(node, c, cx) => {
                    position += c.len_utf8();
                    count += 1;
                }
                _ => return false,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn repeat<'t>(
    node: &Node,
    min: u32,
    max: Option<u32>,
    greedy: bool,
    count: u32,
    at: usize,
    cx: &mut Context<'t>,
    next: Next<'_, 't>,
) -> bool {
    if count < min {
        return repeat_again(node, min, max, greedy, count, at, cx, next);
    }
    // The order of the two alternatives is what makes a repeat greedy or lazy.
    #[allow(clippy::if_same_then_else)]
    if greedy {
        repeat_again(node, min, max, greedy, count, at, cx, next) || next(at, cx)
    } else {
        next(at, cx) || repeat_again(node, min, max, greedy, count, at, cx, next)
    }
}

#[allow(clippy::too_many_arguments)]
fn repeat_again<'t>(
    node: &Node,
    min: u32,
    max: Option<u32>,
    greedy: bool,
    count: u32,
    at: usize,
    cx: &mut Context<'t>,
    next: Next<'_, 't>,
) -> bool {
    max.is_none_or(|max| count < max)
        && run(node, at, cx, &mut |end, cx| {
            // An iteration past the minimum that consumes nothing ends the loop.
            if end == at && count >= min {
                return false;
            }
            repeat(node, min, max, greedy, count + 1, end, cx, next)
        })
}

impl Regex {
    pub fn new(source: &str, case_insensitive: bool, unicode: bool) -> Result<Self, String> {
        let mut parser = Parser {
            chars: source.chars().collect(),
            at: 0,
            groups: 0,
            unicode,
            source,
        };
        let mut node = parser.alternation()?;
        if parser.at != parser.chars.len() {
            return Err(parser.error("unbalanced parenthesis"));
        }
        refilter(&mut node, case_insensitive);
        let (filter, nullable) = filter_of(&node, case_insensitive);
        Ok(Self {
            node,
            groups: parser.groups,
            case_insensitive,
            first: (!nullable).then_some(filter),
        })
    }

    /// The match that starts exactly at `at`, with group 0 the whole match.
    pub fn match_at(&self, text: &str, at: usize) -> Result<Option<Captures>, Exhausted> {
        if let Some(filter) = &self.first {
            match text.get(at..).and_then(|rest| rest.chars().next()) {
                Some(c) if filter.admits(c) => {}
                _ => return Ok(None),
            }
        }
        let mut cx = Context {
            text,
            case_insensitive: self.case_insensitive,
            captures: vec![None; self.groups + 1],
            steps: 0,
        };
        let mut end = None;
        let found = run(&self.node, at, &mut cx, &mut |position, _| {
            end = Some(position);
            true
        });
        if cx.steps > STEP_LIMIT {
            return Err(Exhausted);
        }
        Ok(match (found, end) {
            (true, Some(end)) => {
                cx.captures[0] = Some((at, end));
                Some(cx.captures)
            }
            _ => None,
        })
    }

    /// The leftmost match at or after `from`.
    pub fn find(&self, text: &str, from: usize) -> Result<Option<Captures>, Exhausted> {
        let mut at = from;
        loop {
            if let Some(found) = self.match_at(text, at)? {
                return Ok(Some(found));
            }
            match text.get(at..).and_then(|rest| rest.chars().next()) {
                Some(c) => at += c.len_utf8(),
                None => return Ok(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(pattern: &str, text: &str) -> Option<String> {
        let regex = Regex::new(pattern, false, false).unwrap();
        regex
            .find(text, 0)
            .unwrap()
            .and_then(|captures| captures[0])
            .map(|(start, end)| text[start..end].to_owned())
    }

    #[test]
    fn ordered_alternation_takes_the_first_branch_that_matches() {
        assert_eq!(whole("a|ab", "ab").as_deref(), Some("a"));
        assert_eq!(whole("(?:ab|a)c", "ac").as_deref(), Some("ac"));
    }

    #[test]
    fn lazy_and_greedy_repeats_backtrack_like_javascript() {
        assert_eq!(whole("`.+?`", "`a` `b`").as_deref(), Some("`a`"));
        assert_eq!(whole("`.+`", "`a` `b`").as_deref(), Some("`a` `b`"));
        assert_eq!(whole("a{2,3}", "aaaa").as_deref(), Some("aaa"));
        assert_eq!(whole("x{,2}", "x{,2}").as_deref(), Some("x{,2}"));
    }

    #[test]
    fn backreferences_lookaheads_and_anchors_follow_the_m_flag() {
        assert_eq!(
            whole("(`{3,})[^`](.|\\n)*?\\1`*", "```rs\nfn\n```\nx").as_deref(),
            Some("```rs\nfn\n```")
        );
        assert_eq!(whole("'[a-z]+(?!')", "'ab'").as_deref(), Some("'a"));
        assert_eq!(whole("^b$", "a\nb\nc").as_deref(), Some("b"));
        assert_eq!(whole("\\bfn\\b", "afn fn").as_deref(), Some("fn"));
    }

    #[test]
    fn case_insensitive_matching_folds_literals_and_classes() {
        let regex = Regex::new("<style(?=\\s|>)", true, false).unwrap();
        assert!(regex.match_at("<STYLE>", 0).unwrap().is_some());
        let class = Regex::new("[a-f]+", true, false).unwrap();
        assert_eq!(class.match_at("BEEF", 0).unwrap().unwrap()[0], Some((0, 4)));
    }

    #[test]
    fn an_unsupported_construct_is_an_error_rather_than_a_wrong_match() {
        assert!(Regex::new("(?<=a)b", false, false).is_err());
        assert!(Regex::new("(a", false, false).is_err());
    }
}
