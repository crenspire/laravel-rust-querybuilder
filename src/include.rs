//! Includes: `include=customer,items`.

use std::fmt;
use std::sync::Arc;

use laravel::db::Builder;
use laravel::model::{IntoCount, IntoEager, Model};
use laravel::str::Str;

type IncludeFn<M> = Arc<dyn Fn(Builder<M>) -> Builder<M> + Send + Sync>;

/// An include a query allows. Build one with [`relation`](Self::relation),
/// [`count`](Self::count), [`exists`](Self::exists), or [`custom`](Self::custom).
pub struct AllowedInclude<M> {
    pub(crate) name: String,
    /// The JSON keys the include adds to each model, which sparse fieldsets keep.
    pub(crate) keys: Vec<String>,
    /// Whether the include loads related models, whose fieldset is under its first key.
    pub(crate) loads: bool,
    apply: IncludeFn<M>,
}

impl<M> Clone for AllowedInclude<M> {
    fn clone(&self) -> Self {
        Self {
            name: self.name.clone(),
            keys: self.keys.clone(),
            loads: self.loads,
            apply: Arc::clone(&self.apply),
        }
    }
}

impl<M> fmt::Debug for AllowedInclude<M> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AllowedInclude")
            .field("name", &self.name)
            .field("keys", &self.keys)
            .finish_non_exhaustive()
    }
}

impl<M: Model> AllowedInclude<M> {
    /// Allows `include=name`, eager-loading `relation`: a relation method such as
    /// `Order::customer`. Name the include after the relation field, which is the key the
    /// related models serialize under, or set the key with [`keys`](Self::keys).
    #[must_use]
    pub fn relation<R>(name: impl Into<String>, relation: R) -> Self
    where
        R: IntoEager<M> + Copy + Send + Sync + 'static,
    {
        let name = name.into();
        Self {
            keys: vec![name.clone()],
            name,
            loads: true,
            apply: Arc::new(move |query: Builder<M>| query.with(relation)),
        }
    }

    /// Allows `include=name`, counting `relation`'s rows with `with_count`. The count serializes
    /// as `<relation>_count`, which the key defaults to: `itemsCount` and `items` both give
    /// `items_count`.
    #[must_use]
    pub fn count<R>(name: impl Into<String>, relation: R) -> Self
    where
        R: IntoCount<M> + Copy + Send + Sync + 'static,
    {
        let name = name.into();
        Self {
            keys: vec![suffixed(&name, "Count", "_count")],
            name,
            loads: false,
            apply: Arc::new(move |query: Builder<M>| query.with_count(relation)),
        }
    }

    /// Allows `include=name`, checking whether `relation` has rows with `with_exists`. The key
    /// defaults to `<relation>_exists`, as for [`count`](Self::count).
    #[must_use]
    pub fn exists<R>(name: impl Into<String>, relation: R) -> Self
    where
        R: IntoCount<M> + Copy + Send + Sync + 'static,
    {
        let name = name.into();
        Self {
            keys: vec![suffixed(&name, "Exists", "_exists")],
            name,
            loads: false,
            apply: Arc::new(move |query: Builder<M>| query.with_exists(relation)),
        }
    }

    /// Allows `include=name` and changes the query with a function of your own, such as a
    /// constrained or nested eager load:
    ///
    /// ```no_run
    /// # use crenspire_querybuilder::AllowedInclude;
    /// # use laravel::model::{HasMany, Relation, model};
    /// # #[model] pub struct Order { pub id: i64, #[has_many] pub items: HasMany<Item> }
    /// # #[model] pub struct Item { pub id: i64, pub order_id: i64 }
    /// let include = AllowedInclude::custom("items", |query| {
    ///     query.with(Order::items.query(|items| items.order_by(Item::id.desc()).limit(5)))
    /// });
    /// ```
    ///
    /// The key defaults to the name, and the include counts as loading related models.
    #[must_use]
    pub fn custom(name: impl Into<String>, include: impl Fn(Builder<M>) -> Builder<M> + Send + Sync + 'static) -> Self {
        let name = name.into();
        Self {
            keys: vec![name.split('.').next().unwrap_or(&name).to_owned()],
            name,
            loads: true,
            apply: Arc::new(include),
        }
    }

    /// Sets the JSON keys the include adds to each model, which sparse fieldsets keep beside the
    /// fields a request asks for. For an include that loads models, the first key is the one its
    /// fieldset (`fields[key]=..`) applies to.
    #[must_use]
    pub fn keys<S: Into<String>>(mut self, keys: impl IntoIterator<Item = S>) -> Self {
        self.keys = keys.into_iter().map(Into::into).collect();
        self
    }

    /// Returns the name the request gives the include.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn apply(&self, query: Builder<M>) -> Builder<M> {
        (self.apply)(query)
    }
}

/// `itemsCount` and `items` both become `items_count`.
fn suffixed(name: &str, camel: &str, snake: &str) -> String {
    let base = name.strip_suffix(camel).unwrap_or(name).snake();
    if base.ends_with(snake) {
        base
    } else {
        format!("{base}{snake}")
    }
}

#[cfg(test)]
mod tests {
    use super::suffixed;

    #[test]
    fn count_keys_follow_the_relation() {
        assert_eq!(suffixed("itemsCount", "Count", "_count"), "items_count");
        assert_eq!(suffixed("items", "Count", "_count"), "items_count");
        assert_eq!(suffixed("line_items_count", "Count", "_count"), "line_items_count");
        assert_eq!(suffixed("lineItemsExists", "Exists", "_exists"), "line_items_exists");
    }
}
