//! Command-line parsing with the exact behaviour and messages of Node's `util.parseArgs`
//! (`strict: true`, `allowPositionals: true`), which the TypeScript studio used. Scripts that
//! drove `studio` keep working, and its errors read the same.

use std::collections::HashMap;

/// Type of an option's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `--flag`.
    Bool,
    /// `--name value` or `--name=value`.
    Str,
}

/// An option a command accepts.
#[derive(Debug, Clone, Copy)]
pub struct Opt {
    /// Long name, without dashes.
    pub name: &'static str,
    /// Value type.
    pub kind: Kind,
    /// One-letter alias.
    pub short: Option<char>,
}

/// Shorthands for option tables.
pub const fn flag(name: &'static str) -> Opt {
    Opt { name, kind: Kind::Bool, short: None }
}
/// String option.
pub const fn string(name: &'static str) -> Opt {
    Opt { name, kind: Kind::Str, short: None }
}
/// With a one-letter alias.
pub const fn with_short(mut o: Opt, c: char) -> Opt {
    o.short = Some(c);
    o
}

/// A parsed value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// A flag that was given.
    Bool,
    /// A string value.
    Str(String),
}

/// Parsed arguments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    /// Option values by long name (the last occurrence wins).
    pub values: HashMap<String, Value>,
    /// Positional arguments.
    pub positionals: Vec<String>,
}

impl Parsed {
    /// A string option.
    pub fn str(&self, name: &str) -> Option<&str> {
        match self.values.get(name) {
            Some(Value::Str(s)) => Some(s),
            _ => None,
        }
    }

    /// A flag.
    pub fn flag(&self, name: &str) -> bool {
        matches!(self.values.get(name), Some(Value::Bool))
    }
}

struct Token {
    name: String,
    raw: String,
    value: Option<String>,
    inline: bool,
}

fn find_long(options: &[Opt], short: char) -> String {
    options.iter().find(|o| o.short == Some(short)).map_or_else(|| short.to_string(), |o| o.name.to_owned())
}

fn kind_of(options: &[Opt], name: &str) -> Option<Kind> {
    options.iter().find(|o| o.name == name).map(|o| o.kind)
}

fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

/// Parses `args` against `options`.
pub fn parse(args: &[String], options: &[Opt]) -> Result<Parsed, String> {
    let mut remaining: std::collections::VecDeque<String> = args.iter().cloned().collect();
    let mut tokens: Vec<Result<Token, String>> = Vec::new();
    while let Some(arg) = remaining.pop_front() {
        let c = chars(&arg);
        let is_str = |name: &str| kind_of(options, name) == Some(Kind::Str);
        if arg == "--" {
            tokens.extend(remaining.drain(..).map(Err));
            break;
        }
        if c.len() == 2 && c[0] == '-' && c[1] != '-' {
            // lone short option
            let name = find_long(options, c[1]);
            let value = if is_str(&name) { remaining.pop_front() } else { None };
            tokens.push(Ok(Token { name, raw: arg, value, inline: false }));
            continue;
        }
        if c.len() > 2 && c[0] == '-' && c[1] != '-' {
            let name = find_long(options, c[1]);
            if is_str(&name) {
                // short option and value: -j4
                let value: String = c[2..].iter().collect();
                tokens.push(Ok(Token { raw: format!("-{}", c[1]), name, value: Some(value), inline: true }));
            } else {
                // group: -vj4 → -v -j4
                let mut expanded = Vec::new();
                for i in 1..c.len() {
                    let long = find_long(options, c[i]);
                    if !is_str(&long) || i == c.len() - 1 {
                        expanded.push(format!("-{}", c[i]));
                    } else {
                        expanded.push(format!("-{}", c[i..].iter().collect::<String>()));
                        break;
                    }
                }
                for e in expanded.into_iter().rev() {
                    remaining.push_front(e);
                }
            }
            continue;
        }
        if c.len() > 2 && arg.starts_with("--") {
            // `=` counts only from the fourth character, as in Node
            let eq = c.iter().skip(3).position(|&x| x == '=').map(|p| p + 3);
            if let Some(eq) = eq {
                let name: String = c[2..eq].iter().collect();
                let value: String = c[eq + 1..].iter().collect();
                tokens.push(Ok(Token { raw: format!("--{name}"), name, value: Some(value), inline: true }));
            } else {
                let name: String = c[2..].iter().collect();
                let value = if is_str(&name) { remaining.pop_front() } else { None };
                tokens.push(Ok(Token { name, raw: arg, value, inline: false }));
            }
            continue;
        }
        tokens.push(Err(arg));
    }

    let mut out = Parsed::default();
    for t in tokens {
        let t = match t {
            Ok(t) => t,
            Err(positional) => {
                out.positionals.push(positional);
                continue;
            }
        };
        let Some(opt) = options.iter().find(|o| o.name == t.name) else {
            return Err(format!(
                "Unknown option '{0}'. To specify a positional argument starting with a '-', place it at the end of the command after '--', as in '-- \"{0}\"",
                t.raw
            ));
        };
        let short_and_long = match opt.short {
            Some(s) => format!("-{s}, --{}", opt.name),
            None => format!("--{}", opt.name),
        };
        match (opt.kind, &t.value) {
            (Kind::Str, None) => return Err(format!("Option '{short_and_long} <value>' argument missing")),
            (Kind::Bool, Some(_)) => return Err(format!("Option '{short_and_long}' does not take an argument")),
            _ => {}
        }
        if let Some(v) = &t.value
            && !t.inline
            && v.chars().count() > 1
            && v.starts_with('-')
        {
            let example = if t.raw.starts_with("--") {
                format!("'{}=-XYZ'", t.raw)
            } else {
                format!("'--{}=-XYZ' or '{}-XYZ'", t.name, t.raw)
            };
            return Err(format!(
                "Option '{0}' argument is ambiguous.\nDid you forget to specify the option argument for '{0}'?\nTo specify an option argument starting with a dash use {example}.",
                t.raw
            ));
        }
        out.values.insert(t.name, t.value.map_or(Value::Bool, Value::Str));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPTS: &[Opt] = &[
        string("title"),
        flag("vertical"),
        with_short(flag("verbose"), 'v'),
        flag("json"),
        with_short(string("workers"), 'j'),
    ];

    fn run(args: &[&str]) -> Result<Parsed, String> {
        parse(&args.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(), OPTS)
    }

    // expectations recorded from Node 24's util.parseArgs
    #[test]
    fn like_node() {
        assert!(run(&["--foo"]).unwrap_err().starts_with("Unknown option '--foo'. To specify"));
        assert_eq!(run(&["--title"]).unwrap_err(), "Option '--title <value>' argument missing");
        assert_eq!(run(&["-j"]).unwrap_err(), "Option '-j, --workers <value>' argument missing");
        assert_eq!(run(&["--json=1"]).unwrap_err(), "Option '--json' does not take an argument");
        assert_eq!(run(&["-vj", "3"]).unwrap().str("workers"), Some("3"));
        assert_eq!(run(&["-jv"]).unwrap().str("workers"), Some("v"));
        assert_eq!(run(&["-vj3"]).unwrap().str("workers"), Some("3"));
        assert_eq!(run(&["--title=a=b"]).unwrap().str("title"), Some("a=b"));
        assert_eq!(run(&["a", "--", "--json"]).unwrap().positionals, ["a", "--json"]);
        assert_eq!(run(&["--title", "-"]).unwrap().str("title"), Some("-"));
        assert!(run(&["--title", "-5"]).unwrap_err().contains("use '--title=-XYZ'."));
        assert!(run(&["-j", "-5"]).unwrap_err().contains("use '--workers=-XYZ' or '-j-XYZ'."));
        assert!(run(&["-v=1"]).unwrap_err().starts_with("Unknown option '-='."));
        assert!(run(&["--=x"]).unwrap_err().starts_with("Unknown option '--=x'."));
        assert_eq!(run(&["--title", "a", "--title", "b"]).unwrap().str("title"), Some("b"));
    }
}
