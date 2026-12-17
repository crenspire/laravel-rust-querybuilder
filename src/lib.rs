//! Build [Laravel Rust](https://github.com/laravel/rust-framework) model queries from a request's
//! query string, in the spirit of `spatie/laravel-query-builder`.
//!
//! Everything a request may ask for is named in an allow-list, so column names never come from
//! the request:
//!
//! ```no_run
//! use crenspire_querybuilder::{AllowedFilter, AllowedInclude, QueryBuilder, QueryParams};
//! use laravel::http::Json;
//! # use laravel::model::{BelongsTo, model};
//! # #[model] pub struct Customer { pub id: i64, pub name: String }
//! # #[model] pub struct Order { pub id: i64, pub customer_id: i64, pub status: String, pub total: i64, #[belongs_to] pub customer: BelongsTo<Customer> }
//!
//! pub async fn index(params: QueryParams) -> laravel::Result<Json<serde_json::Value>> {
//!     let orders = QueryBuilder::new(Order::query(), params)
//!         .allowed_filters([
//!             AllowedFilter::exact("status"),
//!             AllowedFilter::operator("total").parse_as::<i64>(),
//!         ])
//!         .allowed_sorts(["id", "total"])
//!         .default_sort(["-id"])
//!         .allowed_includes([AllowedInclude::relation("customer", Order::customer)]);
//!
//!     orders.json(&orders.paginate().await?)
//! }
//! ```
//!
//! That handler answers requests such as
//! `/api/orders?filter[status]=paid,shipped&filter[total][gte]=100&sort=-total&include=customer&per_page=50`.
//! A parameter that isn't allowed fails with [`InvalidQuery`], which responds with a `400` that
//! lists the allowed values.
//!
//! # Configuration
//!
//! Register [`QueryBuilderServiceProvider`] to read [`QueryBuilderConfig`] from the environment.
//! Without it, queries use the defaults:
//!
//! | Variable | Default | Meaning |
//! | --- | --- | --- |
//! | `QUERYBUILDER_FILTER_PARAM` | `filter` | Parameter that holds filters |
//! | `QUERYBUILDER_SORT_PARAM` | `sort` | Parameter that holds sorts |
//! | `QUERYBUILDER_INCLUDE_PARAM` | `include` | Parameter that names includes |
//! | `QUERYBUILDER_FIELDS_PARAM` | `fields` | Parameter that holds sparse fieldsets |
//! | `QUERYBUILDER_PAGE_PARAM` | `page` | Parameter that holds the page (or cursor) |
//! | `QUERYBUILDER_PER_PAGE_PARAM` | `per_page` | Parameter that holds the page size |
//! | `QUERYBUILDER_DEFAULT_PER_PAGE` | `15` | Page size when the request gives none |
//! | `QUERYBUILDER_MAX_PER_PAGE` | `100` | Largest page size |
//! | `QUERYBUILDER_DELIMITER` | `,` | Separates list values |
//! | `QUERYBUILDER_IGNORE_INVALID_FILTERS` | `false` | Skip unknown or invalid filters instead of a `400` |
//! | `QUERYBUILDER_IGNORE_INVALID_SORTS` | `false` | Skip unknown sorts |
//! | `QUERYBUILDER_IGNORE_INVALID_INCLUDES` | `false` | Skip unknown includes |
//! | `QUERYBUILDER_IGNORE_INVALID_FIELDS` | `false` | Skip unknown fields |
//! | `QUERYBUILDER_IGNORE_INVALID_PAGINATION` | `false` | Use the default page size for an invalid `per_page` |
//!
//! The package targets Laravel Rust 0.4, which is in beta, and may need changes when the framework
//! releases breaking changes.

#![warn(missing_docs)]

mod builder;
mod config;
mod error;
mod fields;
mod filter;
mod include;
mod params;
mod sort;

use laravel::config::{Config, Env};
use laravel::container::Container;
use laravel::foundation::ServiceProvider;

pub use self::builder::{QueryBuilder, QueryBuilderExt};
pub use self::config::QueryBuilderConfig;
pub use self::error::{InvalidQuery, Part};
pub use self::filter::{AllowedFilter, FilterValue, Operator};
pub use self::include::AllowedInclude;
pub use self::params::QueryParams;
pub use self::sort::AllowedSort;

/// The package's service provider. Register it in `src/app.rs` with `with_providers`.
///
/// It reads [`QueryBuilderConfig`] from the environment, and stops the application from starting
/// when the settings can't work together, such as two features sharing one query parameter.
#[derive(Debug, Clone, Copy, Default)]
pub struct QueryBuilderServiceProvider;

impl ServiceProvider for QueryBuilderServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        app.config()
            .section::<QueryBuilderConfig>()
            .validate()
            .map_err(|problem| laravel::abort_with(500, format!("querybuilder: {problem}")))
    }
}
