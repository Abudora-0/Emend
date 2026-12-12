//! Changes a script makes indirectly: through a label that runs straight
//! through and returns, such as `call AffectionChange(mika)`, or a method that only
//! sets its object's own attributes, such as `mika.add_love(2)`. The
//! walkthrough script follows the same two rules while the game runs.

use std::collections::HashMap;

/// A parameter's name and, if it has one, its default.
pub type Param = (String, Option<String>);

/// A label that runs a few lines of Python, if any, and returns.
#[derive(Clone, Debug, Default)]
pub struct Helper {
    pub params: Vec<Param>,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Method {
    pub params: Vec<Param>,
    /// `(attribute, "+=" | "-=" | "=", value)` for each line of the body.
    pub changes: Vec<(String, &'static str, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct Library {
    pub helpers: HashMap<String, Helper>,
    /// `None` for a name that classes define differently, so nothing is said.
    methods: HashMap<String, Option<Method>>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn leading_word(s: &str) -> &str {
    &s[..s.find(|c| !is_word(c)).unwrap_or(s.len())]
}

/// Splits at commas that are not inside brackets or a string.
fn split_top(text: &str) -> Vec<&str> {
    let (mut out, mut start, mut depth, mut quote, mut escaped) = (Vec::new(), 0, 0i32, None, false);
    for (i, c) in text.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else {
            match c {
                '"' | '\'' => quote = Some(c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => {
                    out.push(&text[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
        }
    }
    out.push(&text[start..]);
    out.into_iter().map(str::trim).filter(|s| !s.is_empty()).collect()
}

/// `name=value` split in two; `None` when `part` is just a value.
fn keyword(part: &str) -> Option<(&str, &str)> {
    let (name, value) = part.split_once('=')?;
    let name = name.trim();
    (!value.starts_with('=') && !name.is_empty() && name.chars().all(is_word)).then(|| (name, value.trim()))
}

/// The parameters written between the brackets of a `label` or `def`.
pub fn params(inside: &str) -> Vec<Param> {
    split_top(inside)
        .into_iter()
        .map(|p| keyword(p).map_or((p.to_string(), None), |(n, v)| (n.to_string(), Some(v.to_string()))))
        .collect()
}

/// What each parameter stands for when called with `args`.
fn bind(params: &[Param], args: &str) -> HashMap<String, String> {
    let mut out: HashMap<String, String> =
        params.iter().filter_map(|(n, d)| Some((n.clone(), d.clone()?))).collect();
    let mut position = params.iter();
    for part in split_top(args) {
        match keyword(part) {
            Some((n, v)) => {
                out.insert(n.to_string(), v.to_string());
            }
            None => {
                if let Some((n, _)) = position.next() {
                    out.insert(n.clone(), part.to_string());
                }
            }
        }
    }
    out
}

/// Puts what each parameter stands for in its place, leaving strings and
/// attribute names alone.
fn substitute(line: &str, env: &HashMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = line;
    let mut quote = None;
    while let Some(c) = rest.chars().next() {
        if quote.is_none() && is_word(c) {
            let word = leading_word(rest);
            match env.get(word).filter(|_| !out.ends_with('.')) {
                Some(value) => out.push_str(value),
                None => out.push_str(word),
            }
            rest = &rest[word.len()..];
            continue;
        }
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            _ => {}
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// `object.method(args)` when that is the whole statement.
pub fn method_call(line: &str) -> Option<(&str, &str, &str)> {
    let (head, args) = line.trim().strip_suffix(')')?.split_once('(')?;
    let (object, method) = head.rsplit_once('.')?;
    let plain = target(object).is_some();
    let engine = ["renpy", "persistent", "config", "gui", "preferences"].contains(&object.split('.').next()?);
    (plain && !engine && !method.is_empty() && method.chars().all(is_word)).then_some((object, method, args))
}

/// What a method is called on: `mika`, or `spells[Spell.FIRE]`, which a player
/// knows by its key.
fn target(object: &str) -> Option<String> {
    let name = |s: &str| !s.is_empty() && s.chars().all(|c| is_word(c) || c == '.');
    let Some((dict, key)) = object.split_once('[') else { return name(object).then(|| object.to_string()) };
    let key = key.strip_suffix(']')?.trim_matches(['"', '\'']);
    (name(dict) && name(key)).then(|| key.rsplit('.').next().unwrap_or(key).to_lowercase())
}

/// A value a method or helper can pass on: a name, number, constant or string.
fn simple(value: &str) -> bool {
    let quoted = value.len() >= 2 && value.starts_with(['"', '\'']) && value.ends_with(&value[..1]);
    quoted || !value.is_empty() && value.trim_start_matches('-').chars().all(|c| is_word(c) || c == '.')
}

/// `self.x += value` and the like, as `(x, "+=", value)`.
fn change(line: &str) -> Option<(String, &'static str, String)> {
    let rest = line.strip_prefix("self.")?;
    let attr = leading_word(rest);
    let rest = rest[attr.len()..].trim_start();
    let (sym, value) = ["+=", "-=", "="].into_iter().find_map(|s| Some((s, rest.strip_prefix(s)?.trim())))?;
    (!attr.is_empty() && simple(value)).then(|| (attr.to_string(), sym, value.to_string()))
}

impl Library {
    pub fn add_method(&mut self, name: &str, method: Option<Method>) {
        self.methods
            .entry(name.to_string())
            .and_modify(|old| {
                if *old != method {
                    *old = None;
                }
            })
            .or_insert(method);
    }

    pub fn merge(&mut self, other: &Library) {
        self.helpers.extend(other.helpers.clone());
        for (name, method) in &other.methods {
            self.add_method(name, method.clone());
        }
    }

    /// Every method of the classes in a script or `init python` block.
    pub fn scan_methods(&mut self, text: &str) {
        type Open = (String, usize, Vec<Param>, Vec<(String, &'static str, String)>, bool);
        let mut class = None;
        let mut def: Option<Open> = None;
        // A blank last line closes a method that ends the text.
        for line in text.lines().chain(["end"]) {
            let t = line.split('#').next().unwrap_or("").trim();
            if t.is_empty() {
                continue;
            }
            let indent = line.len() - line.trim_start().len();
            if let Some((_, at, _, changes, pure)) = &mut def {
                if indent > *at {
                    match change(t) {
                        Some(c) => changes.push(c),
                        None => *pure &= t == "pass",
                    }
                    continue;
                }
            }
            if let Some((name, _, params, changes, pure)) = def.take() {
                let method = (pure && !changes.is_empty()).then_some(Method { params, changes });
                self.add_method(&name, method);
            }
            if class.is_some_and(|at| indent <= at) {
                class = None;
            }
            if t.starts_with("class ") {
                class = Some(indent);
            } else if let Some(rest) = t.strip_prefix("def ").filter(|_| class.is_some()) {
                let name = leading_word(rest);
                let inside = rest[name.len()..].trim_end_matches(':').trim().strip_prefix('(').and_then(|r| r.strip_suffix(')'));
                if let Some(inside) = inside {
                    let mut all = params(inside);
                    if !all.is_empty() {
                        all.remove(0);
                    }
                    def = Some((name.to_string(), indent, all, Vec::new(), true));
                }
            }
        }
    }

    /// The assignments `line` stands for when it calls a setter method.
    pub fn method_lines(&self, line: &str) -> Vec<String> {
        let Some((object, name, args)) = method_call(line) else { return Vec::new() };
        let Some(Some(method)) = self.methods.get(name) else { return Vec::new() };
        let env = bind(&method.params, args);
        let Some(object) = target(object) else { return Vec::new() };
        method
            .changes
            .iter()
            .map(|(attr, sym, value)| {
                format!("{object}.{} {sym} {}", attr.trim_start_matches('_'), substitute(value, &env))
            })
            .collect()
    }

    /// The lines a call of `label` runs, with its arguments in place; `None`
    /// when the label is not a helper.
    pub fn helper_lines(&self, label: &str, args: &str) -> Option<Vec<String>> {
        let helper = self.helpers.get(label)?;
        let env = bind(&helper.params, args);
        Some(helper.lines.iter().map(|l| substitute(l, &env)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_helpers_and_setter_methods() {
        let mut lib = Library::default();
        lib.scan_methods(concat!(
            "init python:\n",
            "    class Friend:\n",
            "        def aff_chg(self, value):\n",
            "            self._affection += value\n",
            "        def meet(self, where='here'):\n",
            "            self.seen = True\n",
            "            self.place = where\n",
            "        def poke(self, value):\n",
            "            renpy.notify(value)\n",
            "            self.pokes += 1\n",
        ));
        lib.helpers.insert("Change".into(), Helper { params: params("who, value=1"), lines: vec!["who.aff_chg(value)".into()] });
        assert_eq!(lib.method_lines("mika.aff_chg(2)"), ["mika.affection += 2"]);
        assert_eq!(lib.method_lines("friends[Who.ANN].aff_chg(1)"), ["ann.affection += 1"]);
        assert_eq!(lib.method_lines("mika.meet()"), ["mika.seen = True", "mika.place = 'here'"]);
        // A method that does anything else says nothing.
        assert!(lib.method_lines("mika.poke(1)").is_empty());
        assert_eq!(lib.helper_lines("Change", "ann").unwrap(), ["ann.aff_chg(1)"]);
        assert_eq!(lib.helper_lines("Change", "bob, value=-3").unwrap(), ["bob.aff_chg(-3)"]);
        assert!(lib.helper_lines("Story", "").is_none());
    }
}
