//! The query builder.

use std::future::Future;

use laravel::db::{Builder, Direction};
use laravel::http::Json;
use laravel::model::Model;
use laravel::pagination::{CursorPaginator, Paginator, SimplePaginator};
use serde::Serialize;

use crate::config::QueryBuilderConfig;
use crate::error::{InvalidQuery, Part};
use crate::fields::{Projection, fieldsets};
use crate::filter::AllowedFilter;
use crate::include::AllowedInclude;
use crate::params::{FilterInput, Input, QueryParams};
use crate::sort::{AllowedSort, check_column};

/// Builds a model query from a request's query string, with allow-lists for everything the
/// request may ask for:
///
/// ```no_run
/// use crenspire_querybuilder::{AllowedFilter, AllowedInclude, QueryBuilder, QueryParams};
/// use laravel::http::Json;
/// # use laravel::model::{BelongsTo, model};
/// # #[model] pub struct Customer { pub id: i64, pub name: String }
/// # #[model] pub struct Order { pub id: i64, pub customer_id: i64, pub status: String, pub total: i64, #[belongs_to] pub customer: BelongsTo<Customer> }
///
/// pub async fn index(params: QueryParams) -> laravel::Result<Json<serde_json::Value>> {
///     let orders = QueryBuilder::new(Order::query(), params)
///         .allowed_filters([
///             AllowedFilter::exact("status"),
///             AllowedFilter::operator("total").parse_as::<i64>(),
///         ])
///         .allowed_sorts(["created_at", "total"])
///         .default_sort(["-id"])
///         .allowed_includes([AllowedInclude::relation("customer", Order::customer)])
///         .allowed_fields(["id", "status", "total", "customer.name"]);
///
///     let page = orders.paginate().await?;
///
///     orders.json(&page)
/// }
/// ```
///
/// A parameter that isn't allowed fails with [`InvalidQuery`], which responds with a `400`.
/// Column names only come from the allow-lists, and a name in an allow-list that isn't a column of
/// the model panics when you add it, so a typo shows up in the first test that runs the query.
#[must_use = "a query builder does nothing until it runs"]
pub struct QueryBuilder<M: Model> {
    query: Builder<M>,
    params: QueryParams,
    filters: Vec<AllowedFilter<M>>,
    sorts: Vec<AllowedSort<M>>,
    default_sorts: Vec<String>,
    includes: Vec<AllowedInclude<M>>,
    fields: Vec<String>,
    key: String,
    config: Option<QueryBuilderConfig>,
}

impl<M: Model> Clone for QueryBuilder<M> {
    fn clone(&self) -> Self {
        Self {
            query: self.query.clone(),
            params: self.params.clone(),
            filters: self.filters.clone(),
            sorts: self.sorts.clone(),
            default_sorts: self.default_sorts.clone(),
            includes: self.includes.clone(),
            fields: self.fields.clone(),
            key: self.key.clone(),
            config: self.config.clone(),
        }
    }
}

impl<M: Model> std::fmt::Debug for QueryBuilder<M> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("QueryBuilder")
            .field("params", &self.params)
            .field("filters", &self.filters)
            .field("sorts", &self.sorts)
            .field("includes", &self.includes)
            .field("fields", &self.fields)
            .finish_non_exhaustive()
    }
}

/// Starts a [`QueryBuilder`] from a model query, as in
/// `Order::query().query_builder(params)`.
pub trait QueryBuilderExt<M: Model> {
    /// Returns a [`QueryBuilder`] that adds what `params` ask for to this query.
    fn query_builder(self, params: impl Into<QueryParams>) -> QueryBuilder<M>;
}

impl<M: Model> QueryBuilderExt<M> for Builder<M> {
    fn query_builder(self, params: impl Into<QueryParams>) -> QueryBuilder<M> {
        QueryBuilder::new(self, params)
    }
}

impl<M: Model> QueryBuilder<M> {
    /// Starts from `query`, such as `Order::query()` or a query scoped to the signed-in user,
    /// with the request's parameters: a [`QueryParams`] extractor, `&request`, or a query string.
    pub fn new(query: Builder<M>, params: impl Into<QueryParams>) -> Self {
        Self {
            query,
            params: params.into(),
            filters: Vec::new(),
            sorts: Vec::new(),
            default_sorts: Vec::new(),
            includes: Vec::new(),
            fields: Vec::new(),
            key: M::META.key.name().to_owned(),
            config: None,
        }
    }

    /// Names the filters a request may give. A filter replaces an earlier one of the same name.
    ///
    /// # Panics
    ///
    /// Panics when a filter's column isn't a column of its model.
    #[track_caller]
    pub fn allowed_filters(mut self, filters: impl IntoIterator<Item = AllowedFilter<M>>) -> Self {
        for filter in filters {
            filter.check();
            self.filters.retain(|other| other.name != filter.name);
            self.filters.push(filter);
        }
        self
    }

    /// Names the columns a request may sort by, as `sort=name` and `sort=-name`. Pass names, or
    /// [`AllowedSort`]s for public names and callbacks.
    ///
    /// # Panics
    ///
    /// Panics when a sort's column isn't a column of the model.
    #[track_caller]
    pub fn allowed_sorts<S: Into<AllowedSort<M>>>(mut self, sorts: impl IntoIterator<Item = S>) -> Self {
        for sort in sorts {
            let sort = sort.into();
            sort.check();
            self.sorts.retain(|other| other.name != sort.name);
            self.sorts.push(sort);
        }
        self
    }

    /// Sorts the query when the request gives no sort, as in `default_sort(["-created_at", "id"])`.
    /// A name that isn't an allowed sort orders by the column of that name.
    ///
    /// # Panics
    ///
    /// Panics when a name is neither an allowed sort nor a column of the model.
    #[track_caller]
    pub fn default_sort<S: Into<String>>(mut self, sorts: impl IntoIterator<Item = S>) -> Self {
        self.default_sorts = sorts.into_iter().map(Into::into).collect();
        for sort in &self.default_sorts {
            let name = sort.trim_start_matches('-');
            if !self.sorts.iter().any(|allowed| allowed.name == name) {
                check_column::<M>(name, "default sort");
            }
        }
        self
    }

    /// Names the includes a request may give, as `include=customer,itemsCount`.
    pub fn allowed_includes(mut self, includes: impl IntoIterator<Item = AllowedInclude<M>>) -> Self {
        for include in includes {
            self.includes.retain(|other| other.name != include.name);
            self.includes.push(include);
        }
        self
    }

    /// Names the fields a request may ask for in a sparse fieldset: the model's fields by their
    /// JSON keys, such as `total`, and an include's fields by its key, such as `customer.name`. A
    /// name ending in `.*` allows every field of an include.
    ///
    /// A request asks for fields as `fields[orders]=status,total` (naming the model's table) or
    /// `fields=status,total`, and `fields[customer]=name`. Fieldsets apply to the JSON that
    /// [`json`](Self::json) and [`project`](Self::project) write: each model keeps its key and the
    /// keys of its includes beside the fields the request asks for.
    pub fn allowed_fields<S: Into<String>>(mut self, fields: impl IntoIterator<Item = S>) -> Self {
        self.fields.extend(fields.into_iter().map(Into::into));
        self
    }

    /// Sets the JSON key of every model's primary key, which fieldsets always keep. It is the
    /// model's key column unless set.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }

    /// Changes the settings for this query alone, such as letting one endpoint ignore filters it
    /// doesn't know.
    pub fn configure(mut self, configure: impl FnOnce(&mut QueryBuilderConfig)) -> Self {
        let mut config = self.config.take().unwrap_or_else(QueryBuilderConfig::current);
        configure(&mut config);
        self.config = Some(config);
        self
    }

    fn config(&self) -> QueryBuilderConfig {
        self.config.clone().unwrap_or_else(QueryBuilderConfig::current)
    }

    /// Returns the model query with every filter, include, and sort the request asks for, ready
    /// for clauses of your own or a method that runs it.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidQuery`] for a parameter the query doesn't allow or a value it can't use.
    pub fn build(&self) -> Result<Builder<M>, InvalidQuery> {
        self.prepare().map(|(query, _)| query)
    }

    /// Builds the query and the projection of the request's fieldsets.
    fn prepare(&self) -> Result<(Builder<M>, Option<Projection>), InvalidQuery> {
        let config = self.config();
        let input = Input::parse(&self.params, &config)?;

        let query = self.apply_filters(self.query.clone(), &input, &config)?;
        let includes = self.requested_includes(&input, &config)?;
        let query = includes.iter().fold(query, |query, include| include.apply(query));
        let query = self.apply_sorts(query, &input, &config)?;

        let sets = fieldsets(&input.fields, &self.fields, M::META.table, config.ignore_invalid_fields)?;
        let keys = includes
            .iter()
            .flat_map(|include| include.keys.iter().cloned())
            .collect();
        let related = includes
            .iter()
            .filter(|include| include.loads)
            .filter_map(|include| include.keys.first().cloned())
            .collect();

        Ok((query, Projection::new(sets, keys, related, &self.key)))
    }

    fn apply_filters(
        &self,
        mut query: Builder<M>,
        input: &Input,
        config: &QueryBuilderConfig,
    ) -> Result<Builder<M>, InvalidQuery> {
        let unknown: Vec<String> = input
            .filters
            .iter()
            .map(|(name, _)| name)
            .filter(|name| !self.filters.iter().any(|filter| filter.name == **name))
            .cloned()
            .collect();
        if !unknown.is_empty() && !config.ignore_invalid_filters {
            let allowed = self.filters.iter().map(|filter| filter.name.clone()).collect();
            return Err(InvalidQuery::not_allowed(Part::Filter, unknown, allowed));
        }

        for filter in &self.filters {
            let defaults;
            let inputs = match input.filters.iter().find(|(name, _)| *name == filter.name) {
                Some((_, inputs)) => inputs.as_slice(),
                None => match &filter.defaults {
                    Some(values) => {
                        defaults = [FilterInput {
                            operator: None,
                            values: values.clone(),
                        }];
                        &defaults[..]
                    }
                    None => continue,
                },
            };
            for filter_input in inputs {
                match filter.apply(query.clone(), filter_input, &config.delimiter) {
                    Ok(filtered) => query = filtered,
                    Err(_) if config.ignore_invalid_filters => {}
                    Err(error) => return Err(error),
                }
            }
        }

        Ok(query)
    }

    fn requested_includes(
        &self,
        input: &Input,
        config: &QueryBuilderConfig,
    ) -> Result<Vec<AllowedInclude<M>>, InvalidQuery> {
        let mut requested = Vec::new();
        let mut unknown = Vec::new();
        for name in &input.includes {
            match self.includes.iter().find(|include| include.name == *name) {
                Some(include) => requested.push(include.clone()),
                None => unknown.push(name.clone()),
            }
        }
        if !unknown.is_empty() && !config.ignore_invalid_includes {
            let allowed = self.includes.iter().map(|include| include.name.clone()).collect();
            return Err(InvalidQuery::not_allowed(Part::Include, unknown, allowed));
        }

        Ok(requested)
    }

    fn apply_sorts(
        &self,
        query: Builder<M>,
        input: &Input,
        config: &QueryBuilderConfig,
    ) -> Result<Builder<M>, InvalidQuery> {
        let mut sorts = Vec::new();
        let mut unknown = Vec::new();
        for requested in &input.sorts {
            let (name, direction) = direction(requested);
            match self.sorts.iter().find(|sort| sort.name == name) {
                Some(sort) => sorts.push((sort.clone(), direction)),
                None => unknown.push(name.to_owned()),
            }
        }
        if !unknown.is_empty() && !config.ignore_invalid_sorts {
            let allowed = self.sorts.iter().map(|sort| sort.name.clone()).collect();
            return Err(InvalidQuery::not_allowed(Part::Sort, unknown, allowed));
        }

        if sorts.is_empty() {
            for fallback in &self.default_sorts {
                let (name, direction) = direction(fallback);
                let sort = self
                    .sorts
                    .iter()
                    .find(|sort| sort.name == name)
                    .cloned()
                    .unwrap_or_else(|| AllowedSort::field(name));
                sorts.push((sort, direction));
            }
        }

        Ok(sorts
            .into_iter()
            .fold(query, |query, (sort, direction)| sort.apply(query, direction)))
    }

    /// Runs the query and returns every matching model.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidQuery`] for a parameter the query doesn't allow, or the query's error.
    pub fn get(&self) -> impl Future<Output = laravel::Result<Vec<M>>> + Send + use<M> {
        let built = self.build();
        async move { Ok(built?.get().await?) }
    }

    /// Runs the query and returns the first matching model.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidQuery`] for a parameter the query doesn't allow, or the query's error.
    pub fn first(&self) -> impl Future<Output = laravel::Result<Option<M>>> + Send + use<M> {
        let built = self.build();
        async move { Ok(built?.first().await?) }
    }

    /// Runs the query for the page that the request asks for, with the page size from `per_page`
    /// (or the default), lowered to the largest page size. Page links keep the request's query
    /// string, so filters and sorts carry over to other pages.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidQuery`] for a parameter the query doesn't allow or an invalid page size,
    /// or the query's error.
    pub fn paginate(&self) -> impl Future<Output = laravel::Result<Paginator<M>>> + Send + use<M> {
        let paged = self.paged();
        async move {
            let (query, per_page, name) = paged?;
            Ok(query.paginate(per_page).page_name(name).await?.with_query_string())
        }
    }

    /// Like [`paginate`](Self::paginate), without the count query.
    ///
    /// # Errors
    ///
    /// As for [`paginate`](Self::paginate).
    pub fn simple_paginate(&self) -> impl Future<Output = laravel::Result<SimplePaginator<M>>> + Send + use<M> {
        let paged = self.paged();
        async move {
            let (query, per_page, name) = paged?;
            Ok(query
                .simple_paginate(per_page)
                .page_name(name)
                .await?
                .with_query_string())
        }
    }

    /// Like [`paginate`](Self::paginate), with cursor pagination. The cursor comes from the page
    /// parameter when it isn't `page`, and from the framework's `cursor` parameter otherwise.
    /// Give the query a default sort that ends with a unique column, such as
    /// `default_sort(["-created_at", "-id"])`.
    ///
    /// # Errors
    ///
    /// As for [`paginate`](Self::paginate).
    pub fn cursor_paginate(&self) -> impl Future<Output = laravel::Result<CursorPaginator<M>>> + Send + use<M> {
        let paged = self.paged();
        async move {
            let (query, per_page, name) = paged?;
            let paginate = query.cursor_paginate(per_page);
            let paginate = if name == "page" {
                paginate
            } else {
                paginate.cursor_name(name)
            };
            Ok(paginate.await?.with_query_string())
        }
    }

    /// The built query, the page size, and the page parameter.
    fn paged(&self) -> Result<(Builder<M>, u64, String), InvalidQuery> {
        let query = self.build()?;
        let config = self.config();
        let mut per_page = config.default_per_page;
        if let Some(raw) = self
            .params
            .get(&config.per_page_param)
            .map(str::trim)
            .filter(|raw| !raw.is_empty())
        {
            match raw.parse::<u64>() {
                Ok(size) if size >= 1 => per_page = size.min(config.max_per_page),
                _ if config.ignore_invalid_pagination => {}
                _ => {
                    return Err(InvalidQuery::invalid(
                        Part::Pagination,
                        format!(
                            "The page size `{raw}` isn't valid: give {} a whole number from 1 to {}.",
                            config.per_page_param, config.max_per_page
                        ),
                    ));
                }
            }
        }

        Ok((query, per_page, config.page_param))
    }

    /// Returns `value` (a model, a list of models, or a paginator from this query) as JSON,
    /// keeping only the fields of the request's sparse fieldsets.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidQuery`] for an invalid fieldset, or the error of serializing `value`.
    pub fn project<T: Serialize>(&self, value: &T) -> laravel::Result<serde_json::Value> {
        let (_, projection) = self.prepare()?;
        let json = serde_json::to_value(value)?;
        let Some(projection) = projection else {
            return Ok(json);
        };
        // A paginator serializes its models under `data`, beside `current_page`.
        let paginated = json
            .as_object()
            .is_some_and(|object| object.contains_key("data") && object.contains_key("per_page"));
        let projection = if paginated { projection.of_data() } else { projection };

        Ok(projection.apply(json))
    }

    /// Returns [`project`](Self::project)'s JSON as a response.
    ///
    /// # Errors
    ///
    /// As for [`project`](Self::project).
    pub fn json<T: Serialize>(&self, value: &T) -> laravel::Result<Json<serde_json::Value>> {
        self.project(value).map(Json)
    }
}

impl<M: Model> From<&str> for AllowedSort<M> {
    fn from(name: &str) -> Self {
        Self::field(name)
    }
}

impl<M: Model> From<String> for AllowedSort<M> {
    fn from(name: String) -> Self {
        Self::field(name)
    }
}

/// Splits `-name` into `name` and a descending direction.
fn direction(sort: &str) -> (&str, Direction) {
    match sort.strip_prefix('-') {
        Some(name) => (name, Direction::Desc),
        None => (sort, Direction::Asc),
    }
}
