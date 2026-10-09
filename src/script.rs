//! Input scripts — the cursor/keyboard simulator used by the visual Gauntlet.
//!
//! `type:Hello\nWorld; key:left+alt; cmd:=; click:600,90; dclick:300,200;
//!  drag:400,300,600,300; move:10,10; scroll:-120; wait:500; act:View=globe`
//!
//! `;` separates ops (escape as `\;`), `\n` / `\t` are newline / tab.
//! Coordinates are window points, top-left origin — the same space real
//! NSEvents are converted into.

use crate::app::{Action, Key, Mods};

#[derive(Debug, Clone, PartialEq)]
pub enum ScriptOp {
    Type(String),
    Key(Key, Mods),
    Shortcut(char, Mods),
    Click(f32, f32),
    DoubleClick(f32, f32),
    Drag(f32, f32, f32, f32),
    Move(f32, f32),
    Wait(u32),
    /// Navigate into a folder by path (absolute, or relative to the first storage).
    Cd(String),
    /// Select a node by path.
    Sel(String),
    /// Click wherever the node at this path is drawn right now (cursor test).
    ClickOn(String),
    Scroll(f32),
    Act(Action),
}

pub fn parse(src: &str) -> Result<Vec<ScriptOp>, String> {
    let mut pieces = Vec::new();
    let mut cur = String::new();
    let mut chars = src.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => cur.push('\n'),
                Some('t') => cur.push('\t'),
                Some(';') => cur.push(';'),
                Some('\\') => cur.push('\\'),
                Some(o) => {
                    cur.push('\\');
                    cur.push(o);
                }
                None => cur.push('\\'),
            },
            ';' => pieces.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    pieces.push(cur);

    let mut ops = Vec::new();
    for piece in pieces {
        let p = piece.trim_start();
        if p.trim().is_empty() {
            continue;
        }
        let (verb, arg) = p.split_once(':').ok_or_else(|| format!("missing ':' in {p:?}"))?;
        let op = match verb.trim() {
            "type" => ScriptOp::Type(arg.to_string()),
            "key" => {
                let mut parts = arg.split('+');
                let name = parts.next().unwrap_or("");
                let key = Key::parse(name).ok_or_else(|| format!("unknown key {name:?}"))?;
                let mut m = Mods::default();
                for modifier in parts {
                    match modifier.trim() {
                        "cmd" => m.cmd = true,
                        "shift" => m.shift = true,
                        "alt" | "opt" => m.alt = true,
                        "ctrl" => m.ctrl = true,
                        other => return Err(format!("unknown modifier {other:?}")),
                    }
                }
                ScriptOp::Key(key, m)
            }
            "cmd" => {
                let c = arg.trim().chars().next().ok_or("cmd: needs a character")?;
                ScriptOp::Shortcut(c, Mods { cmd: true, ..Mods::default() })
            }
            "click" => {
                let (x, y) = xy(arg)?;
                ScriptOp::Click(x, y)
            }
            "dclick" => {
                let (x, y) = xy(arg)?;
                ScriptOp::DoubleClick(x, y)
            }
            "drag" => {
                let v: Vec<f32> = arg.split(',').map(|n| n.trim().parse::<f32>()).collect::<Result<_, _>>().map_err(|_| format!("bad drag {arg:?}"))?;
                let [x0, y0, x1, y1] = v[..] else { return Err(format!("drag needs x0,y0,x1,y1: {arg:?}")) };
                ScriptOp::Drag(x0, y0, x1, y1)
            }
            "cd" => ScriptOp::Cd(arg.trim().to_string()),
            "sel" => ScriptOp::Sel(arg.trim().to_string()),
            "clickon" => ScriptOp::ClickOn(arg.trim().to_string()),
            "wait" => ScriptOp::Wait(arg.trim().parse().map_err(|_| format!("bad wait {arg:?}"))?),
            "move" => {
                let (x, y) = xy(arg)?;
                ScriptOp::Move(x, y)
            }
            "scroll" => ScriptOp::Scroll(arg.trim().parse().map_err(|_| format!("bad scroll {arg:?}"))?),
            "act" => ScriptOp::Act(Action::parse(arg).ok_or_else(|| format!("unknown action {arg:?}"))?),
            other => return Err(format!("unknown op {other:?}")),
        };
        ops.push(op);
    }
    Ok(ops)
}

fn xy(s: &str) -> Result<(f32, f32), String> {
    let (a, b) = s.split_once(',').ok_or_else(|| format!("expected x,y in {s:?}"))?;
    let p = |v: &str| v.trim().parse::<f32>().map_err(|_| format!("bad number {v:?}"));
    Ok((p(a)?, p(b)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Tab;

    #[test]
    fn parses_all_ops() {
        let ops = parse(r"type:a\;b\nc; key:left+alt+shift; cmd:=; click:10,20.5; move:1,2; scroll:-30; act:OpenTab=Help; dclick:3,4; drag:1,2,3,4; wait:250").unwrap();
        assert_eq!(ops[7], ScriptOp::DoubleClick(3.0, 4.0));
        assert_eq!(ops[8], ScriptOp::Drag(1.0, 2.0, 3.0, 4.0));
        assert_eq!(ops[9], ScriptOp::Wait(250));
        assert_eq!(ops[0], ScriptOp::Type("a;b\nc".into()));
        assert_eq!(ops[1], ScriptOp::Key(Key::Left, Mods { alt: true, shift: true, ..Mods::default() }));
        assert_eq!(ops[2], ScriptOp::Shortcut('=', Mods { cmd: true, ..Mods::default() }));
        assert_eq!(ops[3], ScriptOp::Click(10.0, 20.5));
        assert_eq!(ops[4], ScriptOp::Move(1.0, 2.0));
        assert_eq!(ops[5], ScriptOp::Scroll(-30.0));
        assert_eq!(ops[6], ScriptOp::Act(Action::OpenTab(Tab::Help)));
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse("jump:1").is_err());
        assert!(parse("key:hyper").is_err());
        assert!(parse("click:1").is_err());
        assert!(parse("noverb").is_err());
        assert_eq!(parse(" ; ;").unwrap(), vec![]);
    }
}
