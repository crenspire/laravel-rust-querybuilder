//! Sorts: `sort=-created_at,name`.

use std::fmt;
use std::sync::Arc;

use laravel::db::{Builder, Direction, col};
use laravel::model::Model;

type SortFn<M> = Arc<dyn Fn(Builder<M>, Direction) -> Builder<M> + Send + Sync>;

/// A sort a query allows. Build one with [`field`](Self::field), [`column`](Self::column), or
/// [`callback`](Self::callback). A request sorts ascending with `sort=name` and descending with
/// `sort=-name`.
pub struct AllowedSort<M> {
    pub(crate) name: String,
    column: Option<String>,
    callback: Option<SortFn<M>>,
}

impl<M> Clone for AllowedSort<M> {
    fn clone(&self) -> Self {
        Self {
            name: self.name.clone(),
            column: self.column.clone(),
            callback: self.callback.clone(),
        }
    }
}

impl<M> fmt::Debug for AllowedSort<M> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AllowedSort")
            .field("name", &self.name)
            .field("column", &self.column)
            .finish_non_exhaustive()
    }
}

impl<M: Model> AllowedSort<M> {
    /// Allows sorting by the column `name`.
    #[must_use]
    pub fn field(name: impl Into<String>) -> Self {
        let name = name.into();
        let name = name.strip_prefix('-').map(str::to_owned).unwrap_or(name);
        Self {
            column: Some(name.clone()),
            name,
            callback: None,
        }
    }

    /// Allows sorting by `column` under a public name of its own, such as `newest` for
    /// `created_at`.
    #[must_use]
    pub fn column(name: impl Into<String>, column: impl Into<String>) -> Self {
        Self {
            column: Some(column.into()),
            ..Self::field(name)
        }
    }

    /// Allows sorting with a function of your own, which receives the direction:
    ///
    /// ```no_run
    /// # use crenspire_querybuilder::AllowedSort;
    /// # use laravel::db::Direction;
    /// # use laravel::model::{HasMany, Relation, model};
    /// # #[model] pub struct Post { pub id: i64, #[has_many] pub comments: HasMany<Comment> }
    /// # #[model] pub struct Comment { pub id: i64, pub post_id: i64 }
    /// let sort = AllowedSort::<Post>::callback("comments", |query, direction: Direction| match direction {
    ///     Direction::Asc => query.order_by(Post::comments.count().asc()),
    ///     Direction::Desc => query.order_by(Post::comments.count().desc()),
    /// });
    /// ```
    #[must_use]
    pub fn callback(
        name: impl Into<String>,
        sort: impl Fn(Builder<M>, Direction) -> Builder<M> + Send + Sync + 'static,
    ) -> Self {
        Self {
            column: None,
            callback: Some(Arc::new(sort)),
            ..Self::field(name)
        }
    }

    /// Returns the name the request gives the sort.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Panics when the sort's column isn't a column of the model.
    #[track_caller]
    pub(crate) fn check(&self) {
        if let Some(column) = &self.column {
            check_column::<M>(column, "sort");
        }
    }

    /// Orders `query` by this sort.
    pub(crate) fn apply(&self, query: Builder<M>, direction: Direction) -> Builder<M> {
        match (&self.callback, &self.column) {
            (Some(sort), _) => sort(query, direction),
            (None, Some(column)) => query.order_by(col(format!("{}.{column}", M::META.table)).order(direction)),
            (None, None) => query,
        }
    }
}

/// Panics when `column` isn't a column of `M`, for a typo in an allow-list.
#[track_caller]
pub(crate) fn check_column<M: Model>(column: &str, what: &str) {
    let base = column.split("->").next().unwrap_or(column);
    if !M::META.columns.iter().any(|field| field.name == base) {
        let columns: Vec<&str> = M::META.columns.iter().map(|field| field.name).collect();
        panic!(
            "querybuilder: the {what} `{column}` isn't a column of `{}`: its columns are {}",
            M::META.table,
            columns.join(", ")
        );
    }
}
