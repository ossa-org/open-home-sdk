use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

/// Why a value does not fit its schema.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct Violation(String);

/// The part of JSON Schema that values are checked against: `type`, `enum`, `minimum`, `maximum`,
/// `maxLength`, `items`, `maxItems`, `properties`, `required`, and `oneOf` as a list of `const` with
/// a `title`. Other words are kept and ignored.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Schema(pub Map<String, Value>);

impl Schema {
    pub fn boolean() -> Self {
        Self::of("boolean")
    }

    pub fn text() -> Self {
        Self::of("string")
    }

    pub fn number(minimum: f64, maximum: f64) -> Self {
        let mut schema = Self::of("number");
        schema.0.insert("minimum".to_owned(), minimum.into());
        schema.0.insert("maximum".to_owned(), maximum.into());
        schema
    }

    pub fn choice<'a>(options: impl IntoIterator<Item = &'a str>) -> Self {
        let mut schema = Self::text();
        let options = options.into_iter().map(Value::from).collect();
        schema.0.insert("enum".to_owned(), Value::Array(options));
        schema
    }

    /// A choice of values with a title for each, for when the values mean nothing to a person.
    pub fn named_choice<'a>(options: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut schema = Self::text();
        let options = options
            .into_iter()
            .map(|(value, title)| serde_json::json!({ "const": value, "title": title }))
            .collect();
        schema.0.insert("oneOf".to_owned(), Value::Array(options));
        schema
    }

    /// An object with these fields. The ones in `required` cannot be left out.
    pub fn object<'a>(
        fields: impl IntoIterator<Item = (&'a str, Schema)>,
        required: &[&str],
    ) -> Self {
        let mut schema = Self::of("object");
        let fields = fields
            .into_iter()
            .map(|(name, field)| (name.to_owned(), Value::Object(field.0)))
            .collect();
        schema
            .0
            .insert("properties".to_owned(), Value::Object(fields));
        schema.0.insert("required".to_owned(), required.into());
        schema
    }

    pub fn titled(self, title: &str) -> Self {
        self.with("title", title.into())
    }

    /// What a form starts with.
    pub fn default_to(self, value: impl Into<Value>) -> Self {
        self.with("default", value.into())
    }

    fn with(mut self, word: &str, value: Value) -> Self {
        self.0.insert(word.to_owned(), value);
        self
    }

    fn of(kind: &str) -> Self {
        Self(Map::from_iter([("type".to_owned(), Value::from(kind))]))
    }

    pub fn check(&self, value: &Value) -> Result<(), Violation> {
        check(&self.0, value, "the value")
    }
}

fn check(schema: &Map<String, Value>, value: &Value, place: &str) -> Result<(), Violation> {
    let fail = |reason: String| Err(Violation(format!("{place} {reason}")));
    if let Some(kind) = schema.get("type").and_then(Value::as_str)
        && !is_kind(kind, value)
    {
        return fail(format!("is not of the type {kind}"));
    }
    if let Some(options) = schema.get("enum").and_then(Value::as_array)
        && !options.contains(value)
    {
        return fail("is not one of the choices".to_owned());
    }
    if let Some(options) = schema.get("oneOf").and_then(Value::as_array) {
        let constants: Vec<_> = options.iter().map(|option| option.get("const")).collect();
        if constants.iter().all(Option::is_some) && !constants.contains(&Some(value)) {
            return fail("is not one of the choices".to_owned());
        }
    }
    if let Some(number) = value.as_f64() {
        let limit = |name: &str| schema.get(name).and_then(Value::as_f64);
        if let Some(minimum) = limit("minimum").filter(|minimum| number < *minimum) {
            return fail(format!("is below {minimum}"));
        }
        if let Some(maximum) = limit("maximum").filter(|maximum| number > *maximum) {
            return fail(format!("is above {maximum}"));
        }
    }
    let most = |name: &str| schema.get(name).and_then(Value::as_u64);
    match value {
        Value::String(text) => {
            if let Some(most) = most("maxLength")
                && text.chars().count() as u64 > most
            {
                return fail(format!("is longer than {most} characters"));
            }
        }
        Value::Array(items) => {
            if let Some(most) = most("maxItems")
                && items.len() as u64 > most
            {
                return fail(format!("has more than {most} items"));
            }
            if let Some(each) = schema.get("items").and_then(Value::as_object) {
                for item in items {
                    check(each, item, "an item")?;
                }
            }
        }
        Value::Object(fields) => {
            let required = schema.get("required").and_then(Value::as_array);
            for name in required.into_iter().flatten().filter_map(Value::as_str) {
                if !fields.contains_key(name) {
                    return fail(format!("has no `{name}`"));
                }
            }
            if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
                for (name, field) in fields {
                    if let Some(inner) = properties.get(name).and_then(Value::as_object) {
                        check(inner, field, &format!("`{name}`"))?;
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn is_kind(kind: &str, value: &Value) -> bool {
    match kind {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "integer" => {
            value.is_i64() || value.is_u64() || value.as_f64().is_some_and(|n| n.fract() == 0.0)
        }
        "number" => value.is_number(),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn limits_and_choices_are_kept() {
        let level = Schema::number(0.0, 100.0);
        assert!(level.check(&json!(50)).is_ok());
        assert!(level.check(&json!(-1)).is_err());
        assert!(level.check(&json!(100.5)).is_err());
        assert!(level.check(&json!("50")).is_err());
        let effect = Schema::choice(["none", "fire"]);
        assert!(effect.check(&json!("fire")).is_ok());
        assert!(effect.check(&json!("rain")).is_err());
        let room = Schema::named_choice([("7", "Kitchen"), ("9", "Hall")]);
        assert!(room.check(&json!("7")).is_ok());
        assert!(room.check(&json!("Kitchen")).is_err());
        let order = Schema::object([("room", room.titled("Room"))], &["room"]);
        assert!(order.check(&json!({ "room": "9" })).is_ok());
        assert!(order.check(&json!({ "room": "8" })).is_err());
        assert!(order.check(&json!({})).is_err());
    }

    #[test]
    fn the_fields_of_an_object_are_checked() {
        let schema: Schema = serde_json::from_value(json!({
            "type": "object",
            "required": ["hue"],
            "properties": { "hue": { "type": "number", "maximum": 360 } }
        }))
        .expect("schema");
        assert!(schema.check(&json!({ "hue": 10 })).is_ok());
        assert_eq!(
            schema.check(&json!({})).expect_err("missing").to_string(),
            "the value has no `hue`"
        );
        assert!(schema.check(&json!({ "hue": 400 })).is_err());
    }

    #[test]
    fn a_word_nobody_knows_is_no_error() {
        let schema: Schema =
            serde_json::from_value(json!({ "type": "galaxy", "shine": 1 })).expect("schema");
        assert!(schema.check(&json!([1, 2])).is_ok());
    }
}
