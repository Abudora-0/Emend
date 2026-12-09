//! Prints the goals Trace finds in a game and the route to one of them.
//! Read only. Usage: trace <game folder> [goal number] [from label]

use emend_formats::renpy_fix::Script;
use emend_formats::renpy_trace::{num_text, Flow, Op, Val};
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(dir) = args.first() else {
        eprintln!("usage: trace <game folder> [goal] [from label]");
        return;
    };
    let script = Script::read(Path::new(dir));
    let flow = Flow::parse(&script.sources, &script.trees);
    println!("{} sources, {} compiled-only, {} goals, {} custom menus", script.sources.len(), script.trees.len(), flow.goals().len(), flow.custom_menus);
    for g in flow.goals().iter().take(15) {
        println!("  {:>2} {} {:<24} in {:<20} if {}", g.id, if g.ending { "*" } else { " " }, g.target, g.in_label, g.cond);
    }
    let Some(goal) = args.get(1).and_then(|g| g.parse().ok()) else { return };
    let r = flow.route(goal, args.get(2).map(String::as_str));
    for g in &r.groups {
        println!("[{}]", g.label);
        for m in &g.menus {
            for c in &m.choices {
                let fx: Vec<String> = c
                    .effects
                    .iter()
                    .map(|e| match &e.op {
                        Op::Add { by } => format!("{}{} {}", if *by >= 0.0 { "+" } else { "" }, num_text(*by), e.var),
                        Op::Set { to: Val::Bool(b) } => format!("{} = {b}", e.var),
                        Op::Set { to: Val::Num(n) } => format!("{} = {}", e.var, num_text(*n)),
                        Op::Set { to: Val::Str(t) } => format!("{} = \"{t}\"", e.var),
                    })
                    .collect();
                println!("   {} {} {:?} {}", if c.best { "BEST" } else { "    " }, c.text, c.cond, fx.join(", "));
            }
            println!();
        }
    }
    println!("gains {:?}, random {}", r.gains, r.random);
}
