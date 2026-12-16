//! Sparse fieldsets: `fields[orders]=id,total`.
//!
//! Model queries read every column, so the query builder applies fieldsets to the JSON of the
//! response rather than to the SQL.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::error::{InvalidQuery, Part};

/// Which keys of a JSON value to keep.
#[derive(Debug, Default, Clone)]
pub(crate) struct Projection {
    /// The keys the request asks for, or `None` to keep every key.
    fields: Option<Vec<String>>,
    /// The keys kept beside the fields: the model's key and the keys includes add.
    keep: Vec<String>,
    /// The projection of the value under a key, such as a relation.
    children: BTreeMap<String, Projection>,
}

/// Checks the fields a request asks for against `allowed`, returning them by resource: "" for the
/// queried model, and an include's key for related models. `table` is the queried model's table,
/// which a request may name instead of leaving the brackets out.
pub(crate) fn fieldsets(
    requested: &[(String, Vec<String>)],
    allowed: &[String],
    table: &str,
    ignore: bool,
) -> Result<BTreeMap<String, Vec<String>>, InvalidQuery> {
    let mut sets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut unknown = Vec::new();
    for (resource, fields) in requested {
        let path = if resource == table { "" } else { resource.as_str() };
        for field in fields {
            let (name, wildcard) = if path.is_empty() {
                (field.clone(), "*".to_owned())
            } else {
                (format!("{path}.{field}"), format!("{path}.*"))
            };
            if !allowed.contains(&name) && !allowed.contains(&wildcard) {
                unknown.push(name);
                continue;
            }
            let set = sets.entry(path.to_owned()).or_default();
            if !set.contains(field) {
                set.push(field.clone());
            }
        }
    }
    if !unknown.is_empty() && !ignore {
        return Err(InvalidQuery::not_allowed(Part::Fields, unknown, allowed.to_vec()));
    }

    Ok(sets)
}

impl Projection {
    /// The projection for `sets`, keeping `key` on every model and `keys` on the queried model.
    /// `related` names the keys under which includes load related models. Returns `None` when
    /// the request gives no fieldsets.
    pub(crate) fn new(
        mut sets: BTreeMap<String, Vec<String>>,
        keys: Vec<String>,
        related: Vec<String>,
        key: &str,
    ) -> Option<Self> {
        if sets.is_empty() {
            return None;
        }

        let mut root = Self {
            fields: sets.remove(""),
            keep: std::iter::once(key.to_owned()).chain(keys).collect(),
            children: BTreeMap::new(),
        };
        for relation in related {
            let child = Self {
                fields: sets.get(&relation).cloned(),
                keep: vec![key.to_owned()],
                children: BTreeMap::new(),
            };
            root.children.insert(relation, child);
        }

        Some(root)
    }

    /// Wraps the projection so it applies to a paginator's `data`.
    pub(crate) fn of_data(self) -> Self {
        Self {
            fields: None,
            keep: Vec::new(),
            children: BTreeMap::from([("data".to_owned(), self)]),
        }
    }

    /// Returns `value` with only the keys the projection keeps, in their order. Arrays are
    /// projected item by item.
    pub(crate) fn apply(&self, value: Value) -> Value {
        match value {
            Value::Array(items) => Value::Array(items.into_iter().map(|item| self.apply(item)).collect()),
            Value::Object(object) => Value::Object(self.object(object)),
            other => other,
        }
    }

    fn object(&self, object: Map<String, Value>) -> Map<String, Value> {
        object
            .into_iter()
            .filter_map(|(key, value)| match self.children.get(&key) {
                Some(child) => Some((key, child.apply(value))),
                None if self.keeps(&key) => Some((key, value)),
                None => None,
            })
            .collect()
    }

    fn keeps(&self, key: &str) -> bool {
        self.fields
            .as_ref()
            .is_none_or(|fields| fields.iter().any(|field| field == key))
            || self.keep.iter().any(|kept| kept == key)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn fieldsets_keep_the_key_and_includes() {
        let allowed = ["total".to_owned(), "customer.name".to_owned()];
        let requested = [
            ("orders".to_owned(), vec!["total".to_owned()]),
            ("customer".to_owned(), vec!["name".to_owned()]),
        ];
        let sets = fieldsets(&requested, &allowed, "orders", false).expect("allowed");
        let projection =
            Projection::new(sets, vec!["customer".into()], vec!["customer".into()], "id").expect("fieldsets");

        let order = json!({
            "id": 1, "status": "paid", "total": 500,
            "customer": {"id": 7, "name": "Ada", "email": "ada@example.com"},
        });

        assert_eq!(
            projection.apply(order),
            json!({"id": 1, "total": 500, "customer": {"id": 7, "name": "Ada"}})
        );
    }

    #[test]
    fn unknown_fields_are_not_allowed() {
        let error =
            fieldsets(&[("".to_owned(), vec!["password".to_owned()])], &[], "users", false).expect_err("not allowed");

        assert_eq!(error.unknown, ["password"]);
    }
}
