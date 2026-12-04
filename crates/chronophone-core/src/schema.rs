//! A small declarative schema language that validates, fills defaults and describes itself as
//! JSON Schema, with the exact semantics and French messages of the zod 4 schema used by the
//! TypeScript studio (`packages/cli/src/core/config.ts`).
//!
//! Compatibility is checked byte for byte against fixtures produced by the TypeScript oracle
//! (`tests/fixtures/validation.json`) and against `schemas/capsule.schema.json`.
//!
//! Semantics reproduced from zod 4:
//! - object keys are visited in declaration order; unknown keys are accepted and dropped;
//! - a missing key with a default takes the default as is, a missing block with a *prefault*
//!   is parsed from `{}` (so its own defaults apply);
//! - a type mismatch, an invalid enum value, a non-integer, a wrong array length or an unknown
//!   union tag *aborts*: the value's other checks are skipped, and so is the object-level
//!   refinement; failed checks (bounds, lengths, patterns) are *continuable*;
//! - every check of a string runs, even after a failed one;
//! - string lengths count UTF-16 code units, as in JavaScript.

use crate::json::{format_number, num};
use serde_json::{Map, Value};

/// `Number.MAX_SAFE_INTEGER`.
pub const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// One step of an issue path: an object key or an array index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathSeg {
    /// Object key.
    Key(&'static str),
    /// Array index.
    Index(usize),
}

/// A validation problem, located by its JSON path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// Path from the root (empty for the root itself).
    pub path: Vec<PathSeg>,
    /// Message in French, as zod words it.
    pub message: String,
    /// Whether the issue stops further checks (zod's non-continuable issues).
    pub aborting: bool,
}

impl Issue {
    /// The path joined with dots, `(root)` for the root, as the studio prints it.
    pub fn path_text(&self) -> String {
        if self.path.is_empty() {
            return "(root)".to_owned();
        }
        self.path
            .iter()
            .map(|s| match s {
                PathSeg::Key(k) => (*k).to_owned(),
                PathSeg::Index(i) => i.to_string(),
            })
            .collect::<Vec<_>>()
            .join(".")
    }
}

/// Collects issues while walking a value.
#[derive(Debug, Default)]
pub struct Ctx {
    path: Vec<PathSeg>,
    /// Issues found so far, in discovery order.
    pub issues: Vec<Issue>,
}

impl Ctx {
    /// Records an issue at the current path, optionally below it.
    pub fn issue(&mut self, below: &[PathSeg], message: impl Into<String>, aborting: bool) {
        let mut path = self.path.clone();
        path.extend_from_slice(below);
        self.issues.push(Issue { path, message: message.into(), aborting });
    }

    /// Whether an aborting issue was recorded.
    pub fn aborted(&self) -> bool {
        self.issues.iter().any(|i| i.aborting)
    }

    fn within<T>(&mut self, seg: PathSeg, f: impl FnOnce(&mut Self) -> T) -> T {
        self.path.push(seg);
        let r = f(self);
        self.path.pop();
        r
    }
}

/// A predicate on strings that JSON Schema shows as a `pattern`.
#[derive(Clone, Copy)]
pub struct Pattern {
    /// The JavaScript regular expression source, written to the JSON Schema.
    pub source: &'static str,
    /// The same test, written by hand (the `regex` crate has no look-ahead).
    pub test: fn(&str) -> bool,
}

/// A check on a string, in declaration order.
#[derive(Clone, Copy)]
pub enum StrCheck {
    /// Minimum length in UTF-16 code units, with an optional custom message.
    MinLen(usize, Option<&'static str>),
    /// `.max(n)`: at most `n` UTF-16 code units.
    MaxLen(usize),
    /// A pattern with its message.
    Pattern(Pattern, &'static str),
    /// A refinement not shown in JSON Schema: `(test, message)`; the message may use `{}` for the value.
    Refine(fn(&str) -> bool, &'static str),
}

/// A numeric bound.
#[derive(Clone, Copy, Debug)]
pub struct Bound {
    /// The limit.
    pub value: f64,
    /// `>=`/`<=` when true, `>`/`<` when false.
    pub inclusive: bool,
}

/// Inclusive bound.
pub const fn incl(value: f64) -> Option<Bound> {
    Some(Bound { value, inclusive: true })
}

/// Exclusive bound.
pub const fn excl(value: f64) -> Option<Bound> {
    Some(Bound { value, inclusive: false })
}

/// How an object field behaves when its key is missing.
#[derive(Clone)]
pub enum Presence {
    /// The key must be there.
    Required,
    /// The key may be missing and stays missing.
    Optional,
    /// A missing key takes this value, which is not validated.
    Default(Value),
    /// A missing key is parsed as if it held this value (zod's `prefault`).
    Prefault(Value),
}

/// An object field.
#[derive(Clone)]
pub struct Field {
    /// Key.
    pub name: &'static str,
    /// Missing-key behaviour.
    pub presence: Presence,
    /// Value schema.
    pub schema: Schema,
}

/// A schema node.
#[derive(Clone)]
pub enum Schema {
    /// A string with checks.
    Str(Vec<StrCheck>),
    /// A number; `int` adds JavaScript's safe-integer check.
    Num {
        /// `z.number().int()`.
        int: bool,
        /// Lower bound.
        min: Option<Bound>,
        /// Upper bound.
        max: Option<Bound>,
    },
    /// A boolean.
    Bool,
    /// One of these strings.
    Enum(&'static [&'static str]),
    /// Exactly this string (union tags).
    Literal(&'static str),
    /// An array with length bounds.
    Array {
        /// Item schema.
        item: Box<Schema>,
        /// Minimum length.
        min: Option<usize>,
        /// Maximum length.
        max: Option<usize>,
    },
    /// A fixed-length array.
    Tuple(Vec<Schema>),
    /// An object; unknown keys are dropped.
    Object(Vec<Field>),
    /// `z.object(…).strict()`: unknown keys are an issue.
    Strict(Vec<Field>),
    /// Objects told apart by the string at `key` (each option is an [`Schema::Object`] whose
    /// `key` field is a [`Schema::Literal`]).
    Union {
        /// Tag key.
        key: &'static str,
        /// Options.
        options: Vec<Schema>,
    },
    /// `z.unknown()`: anything, kept as is (a missing key stays missing).
    Any,
    /// `z.record(z.string(), z.unknown())`: any object, kept as is.
    Record,
    /// `.nullable()`.
    Nullable(Box<Schema>),
    /// `z.union([...])` of unrelated options: the first that accepts the value.
    OneOf(Vec<Schema>),
}

/// zod's name for the type of a JSON value, in French.
fn received(v: Option<&Value>) -> &'static str {
    match v {
        None => "indéfini",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "booléen",
        Some(Value::Number(_)) => "nombre",
        Some(Value::String(_)) => "chaîne de caractères",
        Some(Value::Array(_)) => "tableau",
        Some(Value::Object(_)) => "objet",
    }
}

fn invalid_type(ctx: &mut Ctx, expected: &str, v: Option<&Value>) {
    ctx.issue(&[], format!("Entrée invalide : {expected} attendu, {} reçu", received(v)), true);
}

fn too_small(ctx: &mut Ctx, what: &str, b: Bound, unit: &str) {
    let op = if b.inclusive { ">=" } else { ">" };
    ctx.issue(&[], format!("Trop petit : {what} {op}{}{unit}", format_number(b.value)), false);
}

fn too_big(ctx: &mut Ctx, what: &str, b: Bound, unit: &str) {
    let op = if b.inclusive { "<=" } else { "<" };
    ctx.issue(&[], format!("Trop grand : {what} {op}{}{unit}", format_number(b.value)), false);
}

fn below(x: f64, b: Bound) -> bool {
    if b.inclusive { x < b.value } else { x <= b.value }
}

fn above(x: f64, b: Bound) -> bool {
    if b.inclusive { x > b.value } else { x >= b.value }
}

/// Length of a string as JavaScript counts it.
pub fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

impl Schema {
    /// Validates `v` (`None` for a missing value) and returns the normalised value (defaults
    /// filled in, unknown keys dropped), or `None` when the value is unusable.
    pub fn parse(&self, v: Option<&Value>, ctx: &mut Ctx) -> Option<Value> {
        match self {
            Self::Str(checks) => {
                let Some(Value::String(s)) = v else {
                    invalid_type(ctx, "chaîne de caractères", v);
                    return None;
                };
                for c in checks {
                    match *c {
                        StrCheck::MinLen(n, msg) => {
                            if js_len(s) < n {
                                let m = msg.map_or_else(
                                    || format!("Trop petit : chaîne de caractères doit avoir >={n} caractères"),
                                    str::to_owned,
                                );
                                ctx.issue(&[], m, false);
                            }
                        }
                        StrCheck::MaxLen(n) => {
                            if js_len(s) > n {
                                ctx.issue(
                                    &[],
                                    format!("Trop grand : chaîne de caractères doit avoir <={n} caractères"),
                                    false,
                                );
                            }
                        }
                        StrCheck::Pattern(p, msg) => {
                            if !(p.test)(s) {
                                ctx.issue(&[], msg, false);
                            }
                        }
                        StrCheck::Refine(test, msg) => {
                            if !test(s) {
                                ctx.issue(&[], msg.replace("{}", s), false);
                            }
                        }
                    }
                }
                Some(Value::String(s.clone()))
            }
            Self::Num { int, min, max } => {
                let Some(x) = v.and_then(Value::as_f64) else {
                    invalid_type(ctx, "nombre", v);
                    return None;
                };
                if *int {
                    if x.fract() != 0.0 {
                        invalid_type(ctx, "entier", v);
                        return None;
                    }
                    if x > MAX_SAFE_INTEGER {
                        too_big(ctx, "entier doit être", Bound { value: MAX_SAFE_INTEGER, inclusive: true }, "");
                    } else if x < -MAX_SAFE_INTEGER {
                        too_small(ctx, "entier doit être", Bound { value: -MAX_SAFE_INTEGER, inclusive: true }, "");
                    }
                }
                if let Some(b) = min.filter(|b| below(x, *b)) {
                    too_small(ctx, "nombre doit être", b, "");
                }
                if let Some(b) = max.filter(|b| above(x, *b)) {
                    too_big(ctx, "nombre doit être", b, "");
                }
                // `1920.0` and `1920` are the same JavaScript number: keep integers integral
                Some(if *int && x.abs() <= MAX_SAFE_INTEGER { Value::from(x as i64) } else { num(x) })
            }
            Self::Bool => {
                if let Some(Value::Bool(b)) = v {
                    Some(Value::Bool(*b))
                } else {
                    invalid_type(ctx, "booléen", v);
                    None
                }
            }
            Self::Enum(values) => match v {
                Some(Value::String(s)) if values.contains(&s.as_str()) => Some(Value::String(s.clone())),
                _ => {
                    let list = values.iter().map(|x| format!("\"{x}\"")).collect::<Vec<_>>().join("|");
                    ctx.issue(&[], format!("Option invalide : une valeur parmi {list} attendue"), true);
                    None
                }
            },
            Self::Literal(lit) => match v {
                Some(Value::String(s)) if s == lit => Some(Value::String(s.clone())),
                _ => {
                    ctx.issue(&[], format!("Entrée invalide : \"{lit}\" attendu"), true);
                    None
                }
            },
            Self::Array { item, min, max } => {
                let Some(Value::Array(items)) = v else {
                    invalid_type(ctx, "tableau", v);
                    return None;
                };
                // zod 4: a too long array aborts before its items are looked at; a too short one
                // is reported after them and does not abort
                if let Some(m) = max.filter(|m| items.len() > *m) {
                    ctx.issue(&[], format!("Trop grand : tableau doit avoir <={m} éléments"), true);
                    return None;
                }
                let out = items
                    .iter()
                    .enumerate()
                    .map(|(i, x)| ctx.within(PathSeg::Index(i), |c| item.parse(Some(x), c)))
                    .collect::<Vec<_>>();
                if let Some(m) = min.filter(|m| items.len() < *m) {
                    ctx.issue(&[], format!("Trop petit : tableau doit avoir >={m} éléments"), false);
                }
                out.into_iter().collect::<Option<Vec<_>>>().map(Value::Array)
            }
            Self::Tuple(items) => {
                let Some(Value::Array(values)) = v else {
                    invalid_type(ctx, "tuple", v);
                    return None;
                };
                // zod 4: too short aborts at once; too long aborts but its first items are still checked
                let n = items.len();
                if values.len() < n {
                    ctx.issue(&[], format!("Trop petit : tableau doit avoir >={n} éléments"), true);
                    return None;
                }
                let too_long = values.len() > n;
                if too_long {
                    ctx.issue(&[], format!("Trop grand : tableau doit avoir <={n} éléments"), true);
                }
                let out = items
                    .iter()
                    .zip(values)
                    .enumerate()
                    .map(|(i, (s, x))| ctx.within(PathSeg::Index(i), |c| s.parse(Some(x), c)))
                    .collect::<Vec<_>>();
                if too_long {
                    return None;
                }
                out.into_iter().collect::<Option<Vec<_>>>().map(Value::Array)
            }
            Self::Object(fields) => {
                let Some(Value::Object(map)) = v else {
                    invalid_type(ctx, "objet", v);
                    return None;
                };
                parse_fields(fields, map, ctx)
            }
            Self::Strict(fields) => {
                let Some(Value::Object(map)) = v else {
                    invalid_type(ctx, "objet", v);
                    return None;
                };
                let out = parse_fields(fields, map, ctx);
                let unknown: Vec<String> =
                    map.keys().filter(|k| !fields.iter().any(|f| f.name == *k)).map(|k| format!("\"{k}\"")).collect();
                if unknown.is_empty() {
                    return out;
                }
                let s = if unknown.len() > 1 { "s" } else { "" };
                ctx.issue(&[], format!("Clé{s} non reconnue{s} : {}", unknown.join(", ")), false);
                None
            }
            Self::Union { key, options } => {
                let Some(Value::Object(map)) = v else {
                    invalid_type(ctx, "objet", v);
                    return None;
                };
                let tag = map.get(*key).and_then(Value::as_str);
                let chosen = options.iter().find_map(|o| match o {
                    Self::Object(fields) => fields
                        .iter()
                        .any(|f| f.name == *key && matches!(f.schema, Self::Literal(l) if Some(l) == tag))
                        .then_some(fields),
                    _ => None,
                });
                let Some(fields) = chosen else {
                    ctx.issue(&[PathSeg::Key(key)], "Entrée invalide", true);
                    return None;
                };
                parse_fields(fields, map, ctx)
            }
            Self::Any => v.cloned(),
            Self::Record => {
                if let Some(Value::Object(_)) = v {
                    v.cloned()
                } else {
                    invalid_type(ctx, "record", v);
                    None
                }
            }
            Self::Nullable(inner) => match v {
                Some(Value::Null) => Some(Value::Null),
                _ => inner.parse(v, ctx),
            },
            Self::OneOf(options) => {
                for o in options {
                    let mut trial = Ctx { path: ctx.path.clone(), issues: Vec::new() };
                    if let Some(out) = o.parse(v, &mut trial).filter(|_| trial.issues.is_empty()) {
                        return Some(out);
                    }
                }
                ctx.issue(&[], "Entrée invalide", true);
                None
            }
        }
    }
}

fn parse_fields(fields: &[Field], map: &Map<String, Value>, ctx: &mut Ctx) -> Option<Value> {
    let mut out = Map::new();
    let mut ok = true;
    for f in fields {
        let given = map.get(f.name);
        let parsed = match (&f.presence, given) {
            (Presence::Optional, None) => continue,
            // `z.unknown()` accepts a missing value: the key stays missing
            (Presence::Required, None) if matches!(f.schema, Schema::Any) => continue,
            (Presence::Default(d), None) => Some(d.clone()),
            (Presence::Prefault(p), None) => ctx.within(PathSeg::Key(f.name), |c| f.schema.parse(Some(p), c)),
            _ => ctx.within(PathSeg::Key(f.name), |c| f.schema.parse(given, c)),
        };
        match parsed {
            Some(x) => {
                out.insert(f.name.to_owned(), x);
            }
            None => ok = false,
        }
    }
    ok.then_some(Value::Object(out))
}

// ---------------------------------------------------------------------------------------------
// JSON Schema (draft 2020-12), laid out like `z.toJSONSchema(schema, { io: 'input' })`.

impl Schema {
    /// The JSON Schema of this node, keys in zod's order.
    pub fn json_schema(&self) -> Map<String, Value> {
        let mut m = Map::new();
        let s = |x: &str| Value::String(x.to_owned());
        match self {
            Self::Str(checks) => {
                m.insert("type".into(), s("string"));
                for c in checks {
                    match c {
                        StrCheck::MinLen(n, _) => {
                            m.insert("minLength".into(), Value::from(*n));
                        }
                        StrCheck::Pattern(p, _) => {
                            m.insert("pattern".into(), s(p.source));
                        }
                        StrCheck::MaxLen(n) => {
                            m.insert("maxLength".into(), Value::from(*n));
                        }
                        StrCheck::Refine(..) => {}
                    }
                }
            }
            Self::Num { int, min, max } => {
                m.insert("type".into(), s(if *int { "integer" } else { "number" }));
                let safe = |v: f64| if *int { incl(v) } else { None };
                let lo = min.or_else(|| safe(-MAX_SAFE_INTEGER));
                let hi = max.or_else(|| safe(MAX_SAFE_INTEGER));
                if let Some(b) = lo {
                    m.insert((if b.inclusive { "minimum" } else { "exclusiveMinimum" }).into(), num(b.value));
                }
                if let Some(b) = hi {
                    m.insert((if b.inclusive { "maximum" } else { "exclusiveMaximum" }).into(), num(b.value));
                }
            }
            Self::Bool => {
                m.insert("type".into(), s("boolean"));
            }
            Self::Enum(values) => {
                m.insert("type".into(), s("string"));
                m.insert("enum".into(), Value::Array(values.iter().map(|v| s(v)).collect()));
            }
            Self::Literal(lit) => {
                m.insert("type".into(), s("string"));
                m.insert("const".into(), s(lit));
            }
            Self::Array { item, min, max } => {
                if let Some(n) = min {
                    m.insert("minItems".into(), Value::from(*n));
                }
                if let Some(n) = max {
                    m.insert("maxItems".into(), Value::from(*n));
                }
                m.insert("type".into(), s("array"));
                m.insert("items".into(), Value::Object(item.json_schema()));
            }
            Self::Tuple(items) => {
                m.insert("type".into(), s("array"));
                m.insert(
                    "prefixItems".into(),
                    Value::Array(items.iter().map(|i| Value::Object(i.json_schema())).collect()),
                );
                m.insert("items".into(), Value::Bool(false));
                m.insert("minItems".into(), Value::from(items.len()));
                m.insert("maxItems".into(), Value::from(items.len()));
            }
            Self::Object(fields) | Self::Strict(fields) => {
                m.insert("type".into(), s("object"));
                let mut props = Map::new();
                for f in fields {
                    let mut p = Map::new();
                    match &f.presence {
                        Presence::Default(d) | Presence::Prefault(d) => {
                            p.insert("default".into(), d.clone());
                        }
                        Presence::Required | Presence::Optional => {}
                    }
                    p.extend(f.schema.json_schema());
                    props.insert(f.name.to_owned(), Value::Object(p));
                }
                m.insert("properties".into(), Value::Object(props));
                let required: Vec<Value> =
                    fields.iter().filter(|f| matches!(f.presence, Presence::Required)).map(|f| s(f.name)).collect();
                if !required.is_empty() {
                    m.insert("required".into(), Value::Array(required));
                }
                if matches!(self, Self::Strict(_)) {
                    m.insert("additionalProperties".into(), Value::Bool(false));
                }
            }
            Self::Union { options, .. } => {
                m.insert(
                    "oneOf".into(),
                    Value::Array(options.iter().map(|o| Value::Object(o.json_schema())).collect()),
                );
            }
            Self::Any => {}
            Self::Record => {
                m.insert("type".into(), s("object"));
                m.insert("propertyNames".into(), serde_json::json!({"type": "string"}));
                m.insert("additionalProperties".into(), serde_json::json!({}));
            }
            Self::Nullable(inner) => {
                m.insert(
                    "anyOf".into(),
                    Value::Array(vec![Value::Object(inner.json_schema()), serde_json::json!({"type": "null"})]),
                );
            }
            Self::OneOf(options) => {
                m.insert(
                    "anyOf".into(),
                    Value::Array(options.iter().map(|o| Value::Object(o.json_schema())).collect()),
                );
            }
        }
        m
    }
}

// ---------------------------------------------------------------------------------------------
// Builders, so that the capsule schema reads like its zod original.

/// `z.string()` with checks.
pub fn string(checks: impl Into<Vec<StrCheck>>) -> Schema {
    Schema::Str(checks.into())
}

/// `z.number()` with bounds.
pub fn number(min: Option<Bound>, max: Option<Bound>) -> Schema {
    Schema::Num { int: false, min, max }
}

/// `z.number().int()` with bounds.
pub fn integer(min: Option<Bound>, max: Option<Bound>) -> Schema {
    Schema::Num { int: true, min, max }
}

/// `z.array(item)` with length bounds.
pub fn array(item: Schema, min: Option<usize>, max: Option<usize>) -> Schema {
    Schema::Array { item: Box::new(item), min, max }
}

/// A required field.
pub fn req(name: &'static str, schema: Schema) -> Field {
    Field { name, presence: Presence::Required, schema }
}

/// An optional field.
pub fn opt(name: &'static str, schema: Schema) -> Field {
    Field { name, presence: Presence::Optional, schema }
}

/// A field with a default.
pub fn def(name: &'static str, schema: Schema, default: impl Into<Value>) -> Field {
    Field { name, presence: Presence::Default(default.into()), schema }
}

/// A block parsed from `{}` when missing.
pub fn block(name: &'static str, schema: Schema) -> Field {
    Field { name, presence: Presence::Prefault(Value::Object(Map::new())), schema }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn messages(s: &Schema, v: &Value) -> Vec<String> {
        let mut ctx = Ctx::default();
        s.parse(Some(v), &mut ctx);
        ctx.issues.iter().map(|i| format!("{}: {}", i.path_text(), i.message)).collect()
    }

    #[test]
    fn array_lengths_like_zod() {
        let s = array(string([StrCheck::MinLen(1, None)]), Some(1), Some(3));
        assert_eq!(messages(&s, &json!(["", "", "", ""])), ["(root): Trop grand : tableau doit avoir <=3 éléments"]);
        assert_eq!(messages(&s, &json!(["", 3])).len(), 2);
        let s = array(string([StrCheck::MinLen(1, None)]), Some(3), None);
        assert_eq!(
            messages(&s, &json!([""])),
            [
                "0: Trop petit : chaîne de caractères doit avoir >=1 caractères",
                "(root): Trop petit : tableau doit avoir >=3 éléments"
            ]
        );
    }

    #[test]
    fn integers_check_safe_range_then_bounds() {
        let s = integer(excl(0.0), None);
        assert_eq!(
            messages(&s, &json!(-1e300)),
            ["(root): Trop petit : entier doit être >=-9007199254740991", "(root): Trop petit : nombre doit être >0"]
        );
        assert_eq!(messages(&s, &json!(-2.5)), ["(root): Entrée invalide : entier attendu, nombre reçu"]);
    }

    #[test]
    fn strict_objects_name_unknown_keys_after_the_fields() {
        let s = Schema::Strict(vec![opt("a", Schema::Bool)]);
        assert_eq!(
            messages(&s, &json!({"a": 1, "x": 1, "y": 2})),
            ["a: Entrée invalide : booléen attendu, nombre reçu", "(root): Clés non reconnues : \"x\", \"y\""]
        );
        assert_eq!(messages(&s, &json!({"z": 1})), ["(root): Clé non reconnue : \"z\""]);
        assert_eq!(messages(&s, &json!({"a": true})), [] as [String; 0]);
    }

    #[test]
    fn utf16_lengths() {
        assert_eq!(js_len("é"), 1);
        assert_eq!(js_len("😀"), 2);
    }
}
