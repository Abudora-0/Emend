//! Files each variable into a lens and says why. Four layers vote, strongest
//! first: names the game provides, name tokens, value shape and grouping.
//! A guess only decides where a variable is shown; it never edits anything.

use emend_tree::{last_segment, Kind, Node, Tree, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Lens {
    Money,
    Hearts,
    RouteFlag,
    Progress,
    Stats,
    Items,
    Noise,
    Unsorted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layer {
    Profile,
    GameNames,
    NameTokens,
    ValueShape,
    Grouping,
}

#[derive(Clone, Debug, Serialize)]
pub struct Reason {
    pub layer: Layer,
    pub lens: Lens,
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Guess {
    pub lens: Lens,
    /// Share of the evidence behind `lens`, 0 to 100.
    pub confidence: u8,
    /// The best lens even when confidence was too low to file it there.
    pub leaning: Lens,
    /// Character or prefix the variable is grouped under.
    pub group: Option<String>,
    pub reasons: Vec<Reason>,
}

pub struct Options {
    /// Below this a variable goes to Unsorted.
    pub threshold: u8,
    /// Labels the user confirmed, by path. They override every heuristic.
    pub confirmed: HashMap<String, Lens>,
    /// Name patterns from the game's profile.
    pub rules: Vec<Rule>,
}

impl Default for Options {
    fn default() -> Self {
        Options { threshold: 50, confirmed: HashMap::new(), rules: Vec::new() }
    }
}

/// A profile rule: variables whose name matches any of the space separated
/// patterns go to `lens`. `*` matches any run of characters. A pattern with a
/// `/` is matched against the whole path instead of the name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub pattern: String,
    pub lens: Lens,
    #[serde(default = "yes")]
    pub on: bool,
}

fn yes() -> bool {
    true
}

impl Rule {
    pub fn matches(&self, name: &str, path: &str) -> bool {
        self.pattern.split_whitespace().any(|p| glob(p, if p.contains('/') { path } else { name }))
    }
}

/// Case-insensitive match where `*` stands for any run of characters.
pub fn glob(pattern: &str, text: &str) -> bool {
    let (p, t) = (pattern.to_lowercase(), text.to_lowercase());
    let mut parts = p.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = t.strip_prefix(first) else { return false };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else { return rest.is_empty() };
    for m in middle {
        match rest.find(m) {
            Some(i) => rest = &rest[i + m.len()..],
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

/// The name rules match against: the game's label, else the last named segment.
pub fn rule_name(n: &Node) -> String {
    display_name(n)
}

const PRIOR: f32 = 0.35;
const W_GAME: f32 = 3.0;
const W_NAME: f32 = 2.0;

const MONEY: &[&str] = &[
    "gold", "money", "cash", "coin", "coins", "yen", "gil", "zeny", "credit", "credits", "dollar", "dollars",
    "funds", "wallet", "currency", "gems", "silver", "savings", "debt", "bank", "wealth", "bucks",
];
const HEARTS: &[&str] = &[
    "aff", "affection", "love", "trust", "respect", "rel", "relation", "relationship", "friendship", "bond", "romance",
    "heart", "hearts", "lust", "intimacy", "approval", "favor", "favour", "attraction", "desire", "like",
    "likes", "lp", "rp", "corruption", "submission", "obedience",
];
const ROUTE: &[&str] = &[
    "route", "path", "end", "ending", "met", "seen", "unlocked", "unlock", "done", "finished", "complete",
    "completed", "cleared", "flag", "chose", "choice", "visited", "kissed", "dated", "date", "event", "saw",
    "talked", "accepted", "refused", "confessed", "fair", "cafe", "good", "bad", "true", "secret", "scene",
];
const PROGRESS: &[&str] = &[
    "day", "days", "chapter", "chap", "act", "stage", "week", "month", "year", "hour", "progress", "episode",
    "ep", "part", "quest", "step", "phase", "turn", "playtime", "runtime", "time", "frames",
];
const STATS: &[&str] = &[
    "hp", "mp", "sp", "str", "strength", "int", "intelligence", "dex", "agi", "agility", "def", "defense",
    "atk", "attack", "level", "lvl", "exp", "xp", "stat", "stats", "stamina", "energy", "health", "mana",
    "charm", "charisma", "wisdom", "luck", "skill", "mood", "fatigue", "hunger", "stress", "karma",
    "reputation", "rep", "fame", "morality", "mhp", "mmp", "tp",
];
const ITEMS: &[&str] = &[
    "item", "items", "inventory", "inv", "qty", "quantity", "owned", "potion", "potions", "key", "keys",
    "ticket", "tickets", "tk", "count", "cnt", "bag", "gift", "gifts", "weapons", "armors", "armor", "weapon", "ammo",
];
const NOISE: &[&str] = &[
    "rng", "random", "seed", "timestamp", "cache", "tmp", "temp", "version", "screen", "config", "prefs",
    "preferences", "volume", "music", "sfx", "voice", "subtitle", "window", "direction", "x", "y",
];

fn lens_words(lens: Lens) -> &'static [&'static str] {
    match lens {
        Lens::Money => MONEY,
        Lens::Hearts => HEARTS,
        Lens::RouteFlag => ROUTE,
        Lens::Progress => PROGRESS,
        Lens::Stats => STATS,
        Lens::Items => ITEMS,
        Lens::Noise => NOISE,
        Lens::Unsorted => &[],
    }
}

const SCORED: [Lens; 7] =
    [Lens::Money, Lens::Hearts, Lens::RouteFlag, Lens::Progress, Lens::Stats, Lens::Items, Lens::Noise];

fn is_keyword(t: &str) -> bool {
    SCORED.iter().any(|&l| lens_words(l).contains(&t))
}

/// Splits snake_case, camelCase and digit runs into lowercase tokens.
pub fn tokens(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev: Option<char> = None;
    for c in name.chars() {
        let boundary = match prev {
            _ if !c.is_alphanumeric() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                prev = None;
                continue;
            }
            Some(p) => (p.is_lowercase() && c.is_uppercase()) || (p.is_alphabetic() != c.is_alphabetic()),
            None => false,
        };
        if boundary && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        cur.extend(c.to_lowercase());
        prev = Some(c);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

struct Votes {
    score: BTreeMap<Lens, f32>,
    reasons: Vec<Reason>,
}

impl Votes {
    fn add(&mut self, layer: Layer, lens: Lens, weight: f32, text: impl Into<String>) {
        *self.score.entry(lens).or_default() += weight;
        self.reasons.push(Reason { layer, lens, text: text.into() });
    }
}

/// The name a variable is known by: its label, or the last path segment. List
/// items borrow their parent's name, so `inventory/2` reads as inventory.
fn display_name(n: &Node) -> String {
    if let Some(l) = &n.label {
        return l.clone();
    }
    let segs: Vec<String> = n.path.split('/').map(|s| s.replace("~1", "/").replace("~0", "~")).collect();
    segs.iter()
        .rev()
        .find(|s| !s.chars().all(|c| c.is_ascii_digit()) && *s != "@a" && *s != "_data" && *s != "__args__")
        .cloned()
        .unwrap_or_else(|| last_segment(&n.path))
}

struct Context {
    rpg: bool,
    characters: HashMap<String, usize>,
    /// Paths of nodes that sit directly inside a Character object.
    character_attrs: HashSet<String>,
}

fn find_characters(tree: &Tree, vars: &[&Node]) -> (HashMap<String, usize>, HashSet<String>) {
    let mut named = HashSet::new();
    let mut attrs = HashSet::new();
    tree.root.walk(&mut |n| {
        if n.kind == Kind::Object && n.summary.as_deref().is_some_and(|s| s.ends_with("Character")) {
            for c in &n.children {
                attrs.insert(c.path.clone());
                if c.name() == "name" {
                    if let Some(Value::Str(s)) = &c.value {
                        named.extend(tokens(s));
                    }
                }
            }
        }
    });
    // A token shared by several variables next to a keyword reads as a character.
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut keyed: HashSet<String> = HashSet::new();
    for v in vars {
        let toks = tokens(&display_name(v));
        let has_kw = toks.iter().any(|t| is_keyword(t));
        for t in toks.iter().collect::<HashSet<_>>() {
            if t.len() >= 3 && t.chars().all(char::is_alphabetic) && !is_keyword(t) {
                *counts.entry(t.clone()).or_default() += 1;
                if has_kw {
                    keyed.insert(t.clone());
                }
            }
        }
    }
    let chars = counts
        .into_iter()
        .filter(|(t, c)| named.contains(t) || (*c >= 2 && keyed.contains(t)))
        .collect();
    (chars, attrs)
}

fn vote(n: &Node, ctx: &Context, v: &mut Votes) -> Option<String> {
    let name = display_name(n);
    let toks = tokens(&name);
    let segs: Vec<&str> = n.path.split('/').collect();
    let last = last_segment(&n.path);

    // Game-provided names
    if ctx.rpg {
        match segs.as_slice() {
            ["party", "_gold"] => v.add(Layer::GameNames, Lens::Money, 6.0, "RPG Maker party gold"),
            ["party", "_items" | "_weapons" | "_armors", ..] => {
                v.add(Layer::GameNames, Lens::Items, 4.0, "RPG Maker party inventory")
            }
            ["switches", "_data", ..] => v.add(Layer::GameNames, Lens::RouteFlag, 2.5, "RPG Maker switch"),
            ["actors", ..] if toks.iter().any(|t| STATS.contains(&t.as_str())) => {
                v.add(Layer::GameNames, Lens::Stats, 2.0, "RPG Maker actor parameter")
            }
            ["system" | "screen" | "timer" | "map" | "player" | "selfSwitches", ..] => {
                v.add(Layer::GameNames, Lens::Noise, 4.0, format!("RPG Maker {} data", segs[0]))
            }
            _ => {}
        }
        // Switch and variable ids start at 1; slot 0 is always null.
        if matches!(segs.first(), Some(&("switches" | "variables"))) && last == "0" {
            v.add(Layer::GameNames, Lens::Noise, 6.0, "RPG Maker unused slot 0");
        }
        if last.starts_with('@') {
            v.add(Layer::GameNames, Lens::Noise, 6.0, "JsonEx bookkeeping");
        }
    }
    if segs.first() == Some(&"store") && segs.get(1).is_some_and(|s| s.starts_with('_')) {
        v.add(Layer::GameNames, Lens::Noise, 4.0, "Ren'Py internal variable");
    }
    if ctx.character_attrs.contains(&n.path) {
        v.add(Layer::GameNames, Lens::Noise, 3.0, "Character display setting");
    }

    // Name tokens, weighted higher when the name comes from the game itself
    let (layer, weight) = if n.label.is_some() { (Layer::GameNames, W_GAME) } else { (Layer::NameTokens, W_NAME) };
    for lens in SCORED {
        if let Some(t) = toks.iter().find(|t| lens_words(lens).contains(&t.as_str())) {
            v.add(layer, lens, weight, format!("name matches {t}"));
        }
    }

    // Value shape
    match &n.value {
        Some(Value::Bool(_)) => v.add(Layer::ValueShape, Lens::RouteFlag, 0.6, "boolean"),
        Some(Value::Int(i)) => {
            let i = *i;
            // Nameless items in a big list (random state, tables) are not money.
            if i.abs() >= 1000 {
                if !name.chars().all(|c| c.is_ascii_digit()) {
                    v.add(Layer::ValueShape, Lens::Money, 0.8, "large integer");
                }
            } else if (0..=1).contains(&i) {
                v.add(Layer::ValueShape, Lens::RouteFlag, 0.4, "0 or 1");
                v.add(Layer::ValueShape, Lens::Items, 0.2, "small count");
            } else if (0..=100).contains(&i) {
                v.add(Layer::ValueShape, Lens::Hearts, 0.4, "within 0 to 100");
                v.add(Layer::ValueShape, Lens::Stats, 0.4, "within 0 to 100");
                v.add(Layer::ValueShape, Lens::Progress, 0.2, "small counter");
            }
        }
        Some(Value::Float(f)) if (0.0..=1.0).contains(f) => {
            v.add(Layer::ValueShape, Lens::Progress, 0.5, "fraction from 0 to 1")
        }
        _ => {}
    }

    // Grouping under a character
    let group = toks.iter().find(|t| ctx.characters.contains_key(*t)).cloned();
    if let Some(g) = &group {
        let others = ctx.characters[g].saturating_sub(1);
        match &n.value {
            Some(Value::Int(i)) if (0..=100).contains(i) => {
                v.add(Layer::Grouping, Lens::Hearts, 0.8, format!("{g} shared with {others} others, 0 to 100"))
            }
            Some(Value::Bool(_)) => {
                v.add(Layer::Grouping, Lens::RouteFlag, 0.8, format!("{g} flag, shared with {others} others"))
            }
            _ => {}
        }
    }
    group
}

pub fn classify(tree: &Tree, engine: &str, opts: &Options) -> HashMap<String, Guess> {
    let vars = tree.variables();
    let (characters, character_attrs) = find_characters(tree, &vars);
    let ctx = Context { rpg: engine.starts_with("RPG Maker"), characters, character_attrs };
    let mut out = HashMap::with_capacity(vars.len());
    for n in vars {
        let mut v = Votes { score: BTreeMap::new(), reasons: Vec::new() };
        if let Some(&lens) = opts.confirmed.get(&n.path) {
            v.add(Layer::Profile, lens, 100.0, "you confirmed this");
        } else if !opts.rules.is_empty() {
            let name = display_name(n);
            if let Some(r) = opts.rules.iter().find(|r| r.on && r.matches(&name, &n.path)) {
                v.add(Layer::Profile, r.lens, 50.0, format!("profile rule {}", r.pattern));
            }
        }
        let group = vote(n, &ctx, &mut v);
        let total: f32 = v.score.values().sum();
        let (leaning, top) = v
            .score
            .iter()
            .max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(a.0)))
            .map(|(l, s)| (*l, *s))
            .unwrap_or((Lens::Unsorted, 0.0));
        let confidence = ((top / (total + PRIOR)) * 100.0).round().min(100.0) as u8;
        let lens = if confidence >= opts.threshold || leaning == Lens::Noise && confidence >= 40 {
            leaning
        } else {
            Lens::Unsorted
        };
        if v.reasons.is_empty() {
            v.reasons.push(Reason { layer: Layer::NameTokens, lens: Lens::Unsorted, text: "no name signal".into() });
        }
        v.reasons.sort_by_key(|r| r.lens != leaning);
        out.insert(n.path.clone(), Guess { lens, confidence, leaning, group, reasons: v.reasons });
    }
    out
}

/// Short forms games use in variable names, spelled out.
const SPELLED: &[(&str, &str)] = &[
    ("aff", "affection"), ("affect", "affection"), ("rel", "relationship"), ("rship", "relationship"), ("pts", "points"),
    ("pt", "points"), ("lp", "love points"), ("rp", "relationship points"), ("corr", "corruption"), ("sub", "submission"),
    ("dom", "dominance"), ("rep", "reputation"), ("str", "strength"), ("int", "intelligence"), ("cha", "charisma"),
];

/// Words that only group a character's values.
const CONTAINERS: &[&str] = &["values", "value", "stats", "stat", "data", "info", "vars"];
/// Words that make `mik_crushed` about someone's route.
const ROUTES: &[&str] = &["romance", "route", "crushed", "rejected", "dumped", "confessed"];
/// Words that mark a variable as choosing a picture.
const ART: &[&str] = &["img", "pose", "sprite", "anim", "variant"];
/// Keys a game uses to look its own text and pictures up.
const INTERNAL: &[&str] = &["data_key", "text_key", "image_key"];
/// Words for a gallery entry.
const SCENES: &[&str] = &["scene", "gallery", "replay", "cg", "memory", "event"];
/// Words that start a sentence-like flag, as in `told_mika`.
const ACTIONS: &[&str] = &["told", "met", "saw", "got", "gave", "took", "kept", "left", "has", "is", "did", "was", "knows", "kiss", "ask", "tell"];

/// Endings glued to a name that count how things stand with them, as in `lisast`.
const POINTS: &[&str] = &["st", "pts", "pt", "points", "rel", "aff", "love", "lp", "rp", "score"];
/// Short words that may be left on either side of a name pulled out of a word.
const JOINERS: &[&str] = &["to", "at", "in", "on", "of", "my", "no", "is"];

/// Splits the names in `cast` out of a word, so `miraexit` reads as two words.
fn unglue(word: &str, cast: &[&str]) -> Vec<String> {
    for &name in cast {
        if let Some(end) = word.strip_prefix(name).filter(|end| POINTS.contains(end)) {
            let end = if matches!(end, "st" | "score") { "points" } else { end };
            return vec![name.to_string(), end.to_string()];
        }
    }
    let fits = |part: &str| part.is_empty() || part.len() >= 3 || JOINERS.contains(&part);
    // Short names turn up inside other words too often to be trusted.
    for &name in cast.iter().filter(|n| n.len() >= 4) {
        let Some(at) = word.find(name) else { continue };
        let (before, after) = (&word[..at], &word[at + name.len()..]);
        if (before.is_empty() && after.is_empty()) || !fits(before) || !fits(after) {
            continue;
        }
        let mut out = if before.is_empty() { Vec::new() } else { unglue(before, cast) };
        out.push(name.to_string());
        if !after.is_empty() {
            out.extend(unglue(after, cast));
        }
        return out;
    }
    vec![word.to_string()]
}

/// A variable name as a player would say it, such as "Mika affection" for
/// `aff_mika`. `characters` are the game's `(variable, shown name)` pairs.
/// Empty when a profile rule marks the variable as noise.
pub fn readable_name(var: &str, characters: &[(String, String)], rules: &[Rule]) -> String {
    let var = var.strip_prefix("store.").unwrap_or(var);
    let last = var.rsplit('.').next().unwrap_or(var);
    let lens = rules.iter().find(|r| r.on && r.matches(last, var)).map(|r| r.lens);
    if lens == Some(Lens::Noise) {
        return String::new();
    }
    // A player cannot act on which picture or pose was picked, and a gallery
    // unlock is told as the scene it opens.
    let unlock = matches!(last, "locked" | "unlocked")
        && tokens(&var.replace('.', "_")).iter().any(|w| SCENES.contains(&w.as_str()));
    let internal = INTERNAL.iter().any(|end| last.ends_with(end));
    if unlock || internal || tokens(last).iter().any(|w| ART.contains(&w.as_str())) {
        return String::new();
    }
    // A name with `[...]` in it is filled in while playing.
    // (first name, the game's variable for them, name as shown).
    let cast: Vec<(String, String, &str)> = characters
        .iter()
        .filter_map(|(key, name)| {
            let first = name.split_whitespace().next()?.to_lowercase();
            (first.len() >= 2 && !name.contains('[')).then(|| (first, key.to_lowercase(), name.as_str()))
        })
        .collect();
    let named = |w: &str| cast.iter().find(|(first, key, _)| w == first || w == key).map(|c| c.2);
    // The first name of the one character a short form can stand for.
    let only_match = |short: &str| {
        let mut matches: Vec<&str> = cast.iter().filter(|c| c.0.starts_with(short)).map(|c| c.0.as_str()).collect();
        matches.dedup();
        match matches.as_slice() {
            [only] => Some(only.to_string()),
            _ => None,
        }
    };
    // `mika.love` needs its owner to make sense.
    let mut words = tokens(&var.replace('.', "_"));
    if let Some((owner, attr)) = var.rsplit_once('.') {
        let mut who: Vec<String> = tokens(&owner.replace('.', "_"));
        // `mik_stats.love` is Mika's, however the game shortens the name.
        who.retain(|w| !CONTAINERS.contains(&w.as_str()));
        if let [short] = who.as_slice() {
            if short.len() >= 2 && named(short).is_none() {
                if let Some(first) = only_match(short) {
                    who = vec![first];
                }
            }
        }
        if !who.is_empty() {
            words = who;
            words.extend(tokens(attr));
        }
    }
    // `mik_crushed` is Mika's too.
    if let [short, state] = words.as_slice() {
        if short.len() >= 3 && named(short).is_none() && ROUTES.contains(&state.as_str()) {
            if let Some(first) = only_match(short) {
                words[0] = first;
            }
        }
    }
    let firsts: Vec<&str> = cast.iter().map(|c| c.0.as_str()).collect();
    words = words.iter().flat_map(|w| unglue(w, &firsts)).collect();
    // `aff_mika` reads as "Mika affection", but `told_mika` must keep its order.
    let action = words.first().is_some_and(|w| w.ends_with("ed") || ACTIONS.contains(&w.as_str()));
    let lead = words.iter().position(|w| named(w).is_some()).filter(|&i| i == 0 || (words.len() <= 3 && !action));
    let who = lead.and_then(|i| named(&words.remove(i)));
    let rest = words
        .iter()
        .map(|w| named(w).unwrap_or_else(|| SPELLED.iter().find(|(short, _)| short == w).map_or(w.as_str(), |(_, long)| long)))
        .collect::<Vec<_>>()
        .join(" ");
    let rest = match (rest.is_empty(), lens) {
        (true, Some(Lens::Hearts)) => "affection".to_string(),
        (true, Some(Lens::Money)) => "money".to_string(),
        _ => rest,
    };
    match who {
        Some(who) if rest.is_empty() => who.to_string(),
        Some(who) => format!("{who} {rest}"),
        None => {
            let mut c = rest.chars();
            c.next().map_or_else(|| var.to_string(), |first| first.to_uppercase().chain(c).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use emend_tree::Node;

    fn store(vars: &[(&str, Value)]) -> Tree {
        let mut store = Node::new("store".into(), Kind::Map);
        for (name, v) in vars {
            store.children.push(Node::leaf(format!("store/{name}"), v.clone()));
        }
        let mut root = Node::new(String::new(), Kind::Map);
        root.children.push(store);
        Tree::new(root)
    }

    #[test]
    fn tokenizes() {
        assert_eq!(tokens("aff_mika"), ["aff", "mika"]);
        assert_eq!(tokens("routeSoraDone2"), ["route", "sora", "done", "2"]);
        assert_eq!(tokens("_rng"), ["rng"]);
    }

    #[test]
    fn readable_names() {
        let t = store(&[
            ("gold", Value::Int(12400)),
            ("aff_mika", Value::Int(62)),
            ("aff_ren", Value::Int(35)),
            ("mika_met", Value::Bool(true)),
            ("mika_fair", Value::Bool(false)),
            ("ren_met", Value::Bool(true)),
            ("day", Value::Int(12)),
            ("tk_count", Value::Int(3)),
            ("v_204", Value::Int(0)),
            ("_window_subtitle", Value::Str(String::new())),
        ]);
        let g = classify(&t, "Ren'Py 8", &Options::default());
        let lens = |p: &str| g[&format!("store/{p}")].lens;
        assert_eq!(lens("gold"), Lens::Money);
        assert_eq!(lens("aff_mika"), Lens::Hearts);
        assert_eq!(lens("mika_fair"), Lens::RouteFlag);
        assert_eq!(lens("day"), Lens::Progress);
        assert_eq!(lens("tk_count"), Lens::Items);
        assert_eq!(lens("v_204"), Lens::Unsorted);
        assert_eq!(lens("_window_subtitle"), Lens::Noise);
        assert_eq!(g["store/aff_mika"].group.as_deref(), Some("mika"));
        assert!(g["store/gold"].confidence >= 80);
    }

    #[test]
    fn names_glued_into_words_come_apart() {
        let cast: Vec<(String, String)> =
            ["Lisa", "Mira", "Mark", "Tom"].iter().map(|n| (n.to_lowercase(), n.to_string())).collect();
        let name = |v: &str| readable_name(v, &cast, &[]);
        assert_eq!(name("lisast"), "Lisa points");
        assert_eq!(name("miraexit"), "Mira exit");
        assert_eq!(name("honesttolisaaboutmira"), "Honestto Lisa about Mira");
        assert_eq!(name("market"), "Market");
        assert_eq!(name("tomorrow"), "Tomorrow");
    }

    #[test]
    fn internal_state_is_noise() {
        let mut state = Node::new("store/_rng".into(), Kind::List);
        let mut words = Node::new("store/_rng/1".into(), Kind::List);
        words.children.push(Node::leaf("store/_rng/1/0".into(), Value::Int(2_147_483_648)));
        state.children.push(words);
        let mut store = Node::new("store".into(), Kind::Map);
        store.children.push(state);
        let mut root = Node::new(String::new(), Kind::Map);
        root.children.push(store);
        let t = Tree::new(root);
        let g = classify(&t, "Ren'Py 8", &Options::default());
        assert_eq!(g["store/_rng/1/0"].lens, Lens::Noise);
    }

    #[test]
    fn glob_matches_stars() {
        assert!(glob("aff_*", "aff_Mika"));
        assert!(glob("*_met", "mika_met"));
        assert!(glob("gold", "Gold"));
        assert!(glob("a*b*c", "axxbyyc"));
        assert!(!glob("gold", "golden"));
        assert!(!glob("*_met", "met"));
        assert!(!glob("a*b*c", "axxc"));
    }

    #[test]
    fn profile_rule_sorts_unknown_names() {
        let t = store(&[("v_204", Value::Int(17)), ("tk_lamp", Value::Int(2))]);
        let mut opts = Options::default();
        opts.rules.push(Rule { pattern: "v_204".into(), lens: Lens::Money, on: true });
        opts.rules.push(Rule { pattern: "tk_*".into(), lens: Lens::Items, on: false });
        let g = classify(&t, "Ren'Py 8", &opts);
        assert_eq!(g["store/v_204"].lens, Lens::Money);
        assert_eq!(g["store/v_204"].reasons[0].text, "profile rule v_204");
        assert_ne!(g["store/tk_lamp"].reasons[0].layer, Layer::Profile);
    }

    #[test]
    fn confirmed_label_wins() {
        let t = store(&[("v_204", Value::Int(0))]);
        let mut opts = Options::default();
        opts.confirmed.insert("store/v_204".into(), Lens::Money);
        let g = classify(&t, "Ren'Py 8", &opts);
        assert_eq!(g["store/v_204"].lens, Lens::Money);
        assert_eq!(g["store/v_204"].reasons[0].layer, Layer::Profile);
    }

    #[test]
    fn variables_read_as_names() {
        let cast = [("mk".to_string(), "Mika".to_string()), ("mc".to_string(), "[player]".to_string())];
        let rules = [Rule { pattern: "v_*".into(), lens: Lens::Noise, on: true }, Rule { pattern: "mika".into(), lens: Lens::Hearts, on: true }];
        let name = |v: &str| readable_name(v, &cast, &rules);
        assert_eq!(name("aff_mika"), "Mika affection");
        assert_eq!(name("mikaRel"), "Mika relationship");
        assert_eq!(name("mk_lp"), "Mika love points");
        assert_eq!(name("mika"), "Mika affection");
        assert_eq!(name("store.gold"), "Gold");
        assert_eq!(name("mika.love"), "Mika love");
        assert_eq!(name("mc_courage"), "Mc courage");
        assert_eq!(name("v_204"), "");
        assert_eq!(name("mik_values.trust"), "Mika trust");
        assert_eq!(name("told_mika_about_rent"), "Told Mika about rent");
        assert_eq!(name("asked_mika"), "Asked Mika");
        assert_eq!(name("mika_rom_img_variant"), "");
        assert_eq!(name("mik_crushed"), "Mika crushed");
        assert_eq!(name("beach_scene.locked"), "");
        assert_eq!(name("door.locked"), "Door locked");
        assert_eq!(name("mika_data.data_key"), "");
    }
}
