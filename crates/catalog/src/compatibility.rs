//! Finds what a new version of a contract would break.
//!
//! A higher minor version may add, but never remove or change. JSON Schemas
//! cannot be compared in every case, so what cannot be decided is refused.

use std::collections::{BTreeMap, BTreeSet};

use bakingcore_api::manifest::Contract;
use serde_json::{Map, Value};

/// Who writes the values that a schema describes.
#[derive(Clone, Copy, PartialEq)]
enum Writer {
    /// The plugin that provides the contract. New values must suit old readers.
    Provider,
    /// The others. What they already send must still be accepted.
    Others,
}

/// Why `new` cannot replace `old`, one line for each reason.
pub fn breaks(old: &Contract, new: &Contract) -> Vec<String> {
    let mut problems = Vec::new();
    if old.name != new.name || old.version.major != new.version.major {
        return problems;
    }
    if new.version < old.version {
        problems.push(format!(
            "version {} is lower than {}, already published",
            new.version, old.version
        ));
    } else if new.version == old.version && !same(old, new) {
        problems.push(format!(
            "it changed but its version is still {}: raise it",
            old.version
        ));
    }

    let mut maps = |kind: &str, old, new, writer| schemas(kind, old, new, writer, &mut problems);
    maps("data", &old.data, &new.data, Writer::Provider);
    maps("points", &old.points, &new.points, Writer::Others);
    for (name, old) in &old.functions {
        let place = format!("functions/{name}");
        let Some(new) = new.functions.get(name) else {
            problems.push(format!("{place} was removed"));
            continue;
        };
        if old.scene && !new.scene {
            problems.push(format!("{place} can no longer be called by scenes"));
        }
        if old.remote && !new.remote {
            problems.push(format!("{place} can no longer be called from other PCs"));
        }
        let mut compare = |part, old, new, writer| {
            schema(&format!("{place}/{part}"), old, new, writer, &mut problems);
        };
        compare("input", &old.input, &new.input, Writer::Others);
        compare("output", &old.output, &new.output, Writer::Provider);
    }
    problems
}

/// Whether nothing changed but the explanations.
fn same(old: &Contract, new: &Contract) -> bool {
    let plain = |contract: &Contract| {
        let mut contract = contract.clone();
        contract.description.clear();
        for schema in contract
            .data
            .values_mut()
            .chain(contract.points.values_mut())
        {
            *schema = without_notes(schema);
        }
        for function in contract.functions.values_mut() {
            function.description.clear();
            function.input = without_notes(&function.input);
            function.output = without_notes(&function.output);
        }
        contract
    };
    plain(old) == plain(new)
}

fn schemas(
    kind: &str,
    old: &BTreeMap<String, Value>,
    new: &BTreeMap<String, Value>,
    writer: Writer,
    problems: &mut Vec<String>,
) {
    for (name, old) in old {
        let place = format!("{kind}/{name}");
        match new.get(name) {
            Some(new) => schema(&place, old, new, writer, problems),
            None => problems.push(format!("{place} was removed")),
        }
    }
}

/// Keywords that only explain.
const NOTES: [&str; 7] = [
    "title",
    "description",
    "examples",
    "default",
    "$comment",
    "deprecated",
    "$schema",
];
const LOWER_BOUNDS: [&str; 5] = [
    "minimum",
    "exclusiveMinimum",
    "minLength",
    "minItems",
    "minProperties",
];
const UPPER_BOUNDS: [&str; 5] = [
    "maximum",
    "exclusiveMaximum",
    "maxLength",
    "maxItems",
    "maxProperties",
];

/// Leaves out the keywords that only explain, but not the properties that
/// happen to have the same name.
fn without_notes(schema: &Value) -> Value {
    let Value::Object(object) = schema else {
        return schema.clone();
    };
    let clean = object
        .iter()
        .filter(|(key, _)| !NOTES.contains(&key.as_str()))
        .map(|(key, value)| {
            let value = match (key.as_str(), value) {
                (
                    "properties" | "$defs" | "definitions" | "patternProperties",
                    Value::Object(all),
                ) => {
                    let all = all.iter().map(|(name, v)| (name.clone(), without_notes(v)));
                    Value::Object(all.collect())
                }
                ("anyOf" | "oneOf" | "allOf" | "prefixItems", Value::Array(all)) => {
                    all.iter().map(without_notes).collect()
                }
                ("items" | "additionalProperties" | "not", value) => without_notes(value),
                (_, value) => value.clone(),
            };
            (key.clone(), value)
        });
    Value::Object(clean.collect())
}

fn schema(place: &str, old: &Value, new: &Value, writer: Writer, problems: &mut Vec<String>) {
    let (old, new) = (without_notes(old), without_notes(new));
    if old == new {
        return;
    }
    let (Some(old), Some(new)) = (keywords(&old), keywords(&new)) else {
        problems.push(format!("{place} no longer accepts the same values"));
        return;
    };
    // What the writer may send must stay within what the reader expects.
    let (written, expected) = match writer {
        Writer::Provider => (&new, &old),
        Writer::Others => (&old, &new),
    };

    if !within(types(written), types(expected)) {
        problems.push(format!("{place} has another type"));
        // The rest would only repeat it.
        return;
    }
    if !within(choices(written), choices(expected)) {
        problems.push(format!("{place} has other possible values"));
    }
    let (sent, wanted) = (required(written), required(expected));
    for name in wanted.difference(&sent) {
        problems.push(match writer {
            Writer::Provider => format!("{place}/{name} may now be absent"),
            Writer::Others => format!("{place}/{name} is now required"),
        });
    }
    for (bounds, upper) in [(LOWER_BOUNDS, false), (UPPER_BOUNDS, true)] {
        for bound in bounds {
            let limit = |schema: &Map<String, Value>| schema.get(bound).and_then(Value::as_f64);
            let fits = match (limit(written), limit(expected)) {
                (_, None) => true,
                (None, Some(_)) => false,
                (Some(written), Some(expected)) if upper => written <= expected,
                (Some(written), Some(expected)) => written >= expected,
            };
            if !fits {
                problems.push(format!("{place} has another `{bound}`"));
            }
        }
    }

    // Properties that appear are what a minor version is for.
    let empty = Map::new();
    let map = |schema: &Map<String, Value>, key: &str| {
        let map = schema.get(key).and_then(Value::as_object);
        map.unwrap_or(&empty).clone()
    };
    let new_properties = map(&new, "properties");
    for (name, old) in map(&old, "properties") {
        let place = format!("{place}/{name}");
        match new_properties.get(&name) {
            Some(new) => schema(&place, &old, new, writer, problems),
            None => problems.push(format!("{place} was removed")),
        }
    }
    for key in ["$defs", "definitions"] {
        let new = map(&new, key);
        for (name, old) in map(&old, key) {
            // If something still refers to a definition that disappeared, the
            // schema is not valid at all.
            if let Some(new) = new.get(&name) {
                schema(
                    &format!("{place}/{key}/{name}"),
                    &old,
                    new,
                    writer,
                    problems,
                );
            }
        }
    }

    let anything = Value::Bool(true);
    let part = |schema: &Map<String, Value>, key| schema.get(key).unwrap_or(&anything).clone();
    schema(
        &format!("{place}/items"),
        &part(&old, "items"),
        &part(&new, "items"),
        writer,
        problems,
    );
    let (old_others, new_others) = (
        part(&old, "additionalProperties"),
        part(&new, "additionalProperties"),
    );
    // A provider that lists more properties than before is fine, even if it said
    // that there would be no others.
    if !(writer == Writer::Provider && old_others == Value::Bool(false)) {
        let place = format!("{place}/additionalProperties");
        schema(&place, &old_others, &new_others, writer, problems);
    }

    for key in ["anyOf", "oneOf"] {
        let list = |schema: &Map<String, Value>| schema.get(key).and_then(Value::as_array).cloned();
        let fits = match (list(&old), list(&new)) {
            (old, new) if old == new => true,
            (Some(old), Some(new)) => {
                let fit = |old: &Value, new: &Value| {
                    let mut found = Vec::new();
                    schema("", old, new, writer, &mut found);
                    found.is_empty()
                };
                match writer {
                    Writer::Provider => new.iter().all(|new| old.iter().any(|old| fit(old, new))),
                    Writer::Others => old.iter().all(|old| new.iter().any(|new| fit(old, new))),
                }
            }
            _ => false,
        };
        if !fits {
            problems.push(format!("{place} has other choices in `{key}`"));
        }
    }

    const COMPARED: [&str; 11] = [
        "type",
        "enum",
        "const",
        "required",
        "properties",
        "$defs",
        "definitions",
        "items",
        "additionalProperties",
        "anyOf",
        "oneOf",
    ];
    let keys: BTreeSet<_> = old.keys().chain(new.keys()).collect();
    for key in keys {
        let known = [&COMPARED[..], &LOWER_BOUNDS, &UPPER_BOUNDS].concat();
        if !known.contains(&key.as_str()) && old.get(key) != new.get(key) {
            problems.push(format!(
                "{place} has another `{key}`, whose effect cannot be checked"
            ));
        }
    }
}

/// `true` accepts anything, like a schema without keywords. `false` has no
/// equivalent.
fn keywords(schema: &Value) -> Option<Map<String, Value>> {
    match schema {
        Value::Bool(true) => Some(Map::new()),
        Value::Object(object) => Some(object.clone()),
        _ => None,
    }
}

/// `None` stands for everything.
fn within<T: Ord>(inner: Option<BTreeSet<T>>, outer: Option<BTreeSet<T>>) -> bool {
    match (inner, outer) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some(inner), Some(outer)) => inner.is_subset(&outer),
    }
}

fn types(schema: &Map<String, Value>) -> Option<BTreeSet<String>> {
    let mut types: BTreeSet<String> = match schema.get("type")? {
        Value::Array(types) => types
            .iter()
            .filter_map(Value::as_str)
            .map(Into::into)
            .collect(),
        one => one.as_str().map(Into::into).into_iter().collect(),
    };
    // Every integer is a number.
    if types.contains("number") {
        types.insert("integer".into());
    }
    Some(types)
}

/// The values listed by `enum` or `const`, written as text to be compared.
fn choices(schema: &Map<String, Value>) -> Option<BTreeSet<String>> {
    if let Some(value) = schema.get("const") {
        return Some(BTreeSet::from([value.to_string()]));
    }
    let values = schema.get("enum")?.as_array()?;
    Some(values.iter().map(ToString::to_string).collect())
}

fn required(schema: &Map<String, Value>) -> BTreeSet<String> {
    let names = schema.get("required").and_then(Value::as_array);
    let names = names.into_iter().flatten().filter_map(Value::as_str);
    names.map(Into::into).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn contract(version: &str, parts: Value) -> Contract {
        let mut base = json!({ "name": "t.a", "version": version });
        let parts = parts.as_object().unwrap().clone();
        base.as_object_mut().unwrap().extend(parts);
        serde_json::from_value(base).unwrap()
    }

    /// Compares two schemas of a published value, then of an entry.
    fn both(old: Value, new: Value) -> (bool, bool) {
        let compare = |kind: &str| {
            let old = contract("1.0", json!({ kind: { "x": old } }));
            let new = contract("1.1", json!({ kind: { "x": new } }));
            breaks(&old, &new).is_empty()
        };
        (compare("data"), compare("points"))
    }

    #[test]
    fn a_minor_version_may_add() {
        let old = contract(
            "1.0",
            json!({
                "data": { "count": { "type": "object", "required": ["blue"], "properties": { "blue": { "type": "integer" } } } },
                "functions": { "reset": { "input": { "properties": { "team": { "enum": [0, 1] } } } } },
                "points": { "sounds": { "type": "object", "required": ["file", "volume"], "additionalProperties": false,
                    "properties": { "file": { "type": "string" }, "volume": { "maximum": 1 } } } }
            }),
        );
        let new = contract(
            "1.1",
            json!({
                "description": "Better explained",
                "data": {
                    "count": { "type": "object", "required": ["blue", "orange"], "title": "Count",
                        "properties": { "blue": { "type": "integer" }, "orange": { "type": "integer" } } },
                    "other": true
                },
                "functions": {
                    "reset": { "scene": true, "remote": true, "input": { "properties": { "team": { "enum": [0, 1, 2] }, "why": { "type": "string" } } } },
                    "undo": {}
                },
                "points": { "sounds": { "type": "object", "required": ["file"], "additionalProperties": false,
                    "properties": { "file": { "type": ["string", "null"] }, "volume": { "maximum": 2 }, "loop": { "type": "boolean" } } } }
            }),
        );
        assert_eq!(breaks(&old, &new), [""; 0]);
        // The other way, each of these breaks something.
        let mut back = old.clone();
        back.version = contract("1.2", json!({})).version;
        assert_eq!(breaks(&new, &back).len(), 12, "{:#?}", breaks(&new, &back));
    }

    #[test]
    fn depends_on_who_writes_the_value() {
        let number = json!({ "type": "number" });
        let integer = json!({ "type": "integer" });
        assert_eq!(both(number.clone(), integer.clone()), (true, false));
        assert_eq!(both(integer, number.clone()), (false, true));
        assert_eq!(
            both(number.clone(), json!({ "type": "string" })),
            (false, false)
        );
        assert_eq!(both(number.clone(), json!(true)), (false, true));
        assert_eq!(both(json!({}), number.clone()), (true, false));
        assert_eq!(both(json!(true), json!({})), (true, true));
        assert_eq!(both(json!(true), json!(false)), (false, false));

        let list = |items: &Value| json!({ "type": "array", "items": items });
        assert_eq!(both(list(&json!({})), list(&number)), (true, false));
        let map = |values: &Value| json!({ "additionalProperties": values });
        assert_eq!(both(map(&number), map(&json!(true))), (false, true));
        let choice = |all: Value| json!({ "anyOf": all });
        let (one, two) = (
            choice(json!([number])),
            choice(json!([number, { "type": "string" }])),
        );
        assert_eq!(both(one.clone(), two.clone()), (false, true));
        assert_eq!(both(two, one), (true, false));
    }

    #[test]
    fn refuses_what_it_cannot_compare() {
        let pattern = |text: &str| json!({ "type": "string", "pattern": text });
        assert_eq!(both(pattern("a"), pattern("b")), (false, false));
        assert_eq!(both(pattern("a"), pattern("a")), (true, true));
        // A property may have the name of a keyword.
        let title = json!({ "properties": { "title": { "type": "string" } } });
        assert_eq!(both(title, json!({ "properties": {} })), (false, false));
    }

    #[test]
    fn wants_a_new_version_for_each_change() {
        let old = contract("1.1", json!({ "data": { "a": true } }));
        let changed = |version| contract(version, json!({ "data": { "a": true, "b": true } }));
        assert_eq!(breaks(&old, &changed("1.1")).len(), 1);
        assert_eq!(breaks(&old, &changed("1.0")).len(), 1);
        assert!(breaks(&old, &changed("1.2")).is_empty());
        assert!(breaks(&old, &contract("2.0", json!({}))).is_empty());
        let mut explained = old.clone();
        explained.description = "Clearer".into();
        assert!(breaks(&old, &explained).is_empty());
    }
}
