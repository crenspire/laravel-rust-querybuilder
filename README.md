# Query Builder

<!-- crenspire:header -->
![Laravel Rust 0.3](https://img.shields.io/badge/Laravel%20Rust-0.3-ff2d20) ![Rust 1.99+](https://img.shields.io/badge/rust-1.99%2B-dea584) [![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Also available for Laravel Go: [crenspire/laravel-go-querybuilder](https://github.com/crenspire/laravel-go-querybuilder).

<!-- crenspire:docs -->
**Documentation:** [crenspire.github.io/laravel-rust-querybuilder](https://crenspire.github.io/laravel-rust-querybuilder/)

Build [Laravel Rust](https://github.com/laravel/rust-framework) model queries from a request's query string, in the spirit of `spatie/laravel-query-builder`. This is the Rust counterpart of the Go package `github.com/crenspire/laravel-go-querybuilder`, with the same query parameters and environment variables.

> [!NOTE]
> Laravel Rust is in beta (0.x). This crate targets `laravel-rust` 0.3 and may need changes when the framework releases breaking changes.

## Installation

```shell
cargo add crenspire-querybuilder
```

Until the crate is published on crates.io, add it from GitHub instead:

```shell
cargo add crenspire-querybuilder --git https://github.com/crenspire/laravel-rust-querybuilder
```

The crate works without its provider, using the default settings. To read the settings from your environment, register the provider in `src/app.rs`:

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(crenspire_querybuilder::QueryBuilderServiceProvider);
    })
```

## Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `QUERYBUILDER_FILTER_PARAM` | `filter` | Parameter that holds filters: `filter[status]=paid` |
| `QUERYBUILDER_SORT_PARAM` | `sort` | Parameter that holds sorts: `sort=-created_at,name` |
| `QUERYBUILDER_INCLUDE_PARAM` | `include` | Parameter that names includes: `include=customer,items` |
| `QUERYBUILDER_FIELDS_PARAM` | `fields` | Parameter that holds sparse fieldsets: `fields[orders]=id,total` |
| `QUERYBUILDER_PAGE_PARAM` | `page` | Parameter that holds the page (or cursor) |
| `QUERYBUILDER_PER_PAGE_PARAM` | `per_page` | Parameter that holds the page size |
| `QUERYBUILDER_DEFAULT_PER_PAGE` | `15` | Page size when the request gives none |
| `QUERYBUILDER_MAX_PER_PAGE` | `100` | Largest page size; larger sizes are lowered to it |
| `QUERYBUILDER_DELIMITER` | `,` | Separates list values |
| `QUERYBUILDER_IGNORE_INVALID_FILTERS` | `false` | Skip unknown or invalid filters instead of responding with a `400` |
| `QUERYBUILDER_IGNORE_INVALID_SORTS` | `false` | Skip unknown sorts |
| `QUERYBUILDER_IGNORE_INVALID_INCLUDES` | `false` | Skip unknown includes |
| `QUERYBUILDER_IGNORE_INVALID_FIELDS` | `false` | Skip unknown fields |
| `QUERYBUILDER_IGNORE_INVALID_PAGINATION` | `false` | Use the default page size for an invalid `per_page` |

Change settings in code with `config.section_mut::<QueryBuilderConfig>()` in `with_config`, or for one query with `.configure(|config| config.ignore_invalid_filters = true)`. The application doesn't boot when two features share a parameter name.

## Usage

```rust
use crenspire_querybuilder::{AllowedFilter, AllowedInclude, AllowedSort, QueryBuilder, QueryParams};
use laravel::http::Json;

pub async fn index(params: QueryParams) -> laravel::Result<Json<serde_json::Value>> {
    let orders = QueryBuilder::new(Order::query(), params)
        .allowed_filters([
            AllowedFilter::exact("status").ignore(["all"]),
            AllowedFilter::partial("customer_name").through(Order::customer).column("name"),
            AllowedFilter::operator("total").parse_as::<i64>(),
            AllowedFilter::scope("large", Order::large),
        ])
        .allowed_sorts([AllowedSort::field("total"), AllowedSort::column("newest", "created_at")])
        .default_sort(["-created_at"])
        .allowed_includes([
            AllowedInclude::relation("customer", Order::customer),
            AllowedInclude::count("itemsCount", Order::items),
        ])
        .allowed_fields(["id", "status", "total", "customer.name"]);

    orders.json(&orders.paginate().await?)
}
```

`QueryParams` is an extractor that reads the query string; you may also pass `&request` or a query string. `Order::query().query_builder(params)` (with `QueryBuilderExt` in scope) does the same as `QueryBuilder::new`. `build()` returns the model query without running it, and `get`, `first`, `paginate`, `simple_paginate`, and `cursor_paginate` run it.

### Filters

| Filter | Request | Condition |
| --- | --- | --- |
| `exact("status")` | `filter[status]=paid,shipped` | `status in (...)` |
| `partial("name")` | `filter[name]=ada` | contains, ignoring case, `%` and `_` literal |
| `begins_with`, `ends_with` | `filter[sku]=BOLT` | starts or ends with the text |
| `operator("total")` | `filter[total][gte]=10&filter[total][lt]=99`, `filter[total][between]=10,20` | comparisons |
| `scope("large", Order::large)`, `condition("published", Post::is_published)` | `filter[large]=true` | the scope |
| `callback("sku", \|query, value\| ...)` | `filter[sku]=...` | your function |

Options: `.column("other")`, `.through(Order::customer)` (filter a related model's column), `.default(["pending"])`, `.nullable()` (`null` means `is null`, `[ne]=null` means `is not null`), `.ignore(["all"])`, `.operators([...])`, `.parse_as::<i64>()` / `.parse_with(..)` (typed values; a bad value is a `400`), and `.whole()` (don't split on commas). `true` and `false` compare as booleans by default; every other value is text unless parsed, so parse numeric and date columns.

### Sparse fieldsets

`fields[orders]=status,total` (the table name, or `fields=...`) and `fields[customer]=name` (an include's key) apply to the JSON written by `json` and `project`, because model queries always read every column. Each model keeps its key and the keys of the requested includes.

## Errors

Parameters that aren't allowed return `InvalidQuery`, which responds with a `400`:

```json
{"message": "Requested filter(s) `colour` are not allowed. Allowed filter(s) are `status, total`."}
```

A name in an allow-list that isn't a column of the model panics when you add it.

## Testing

```shell
cargo test
```

The tests use an in-memory SQLite database.

## Roadmap

- Nested include fieldsets (`fields[items.product]`) and dotted include names that allow their parents
- Selecting only requested columns once model queries support projections
- Filters on morph-to relationships

## More packages

This package is one of crenspire's community packages for Laravel Rust. See them all at [github.com/crenspire](https://github.com/crenspire).

## License

MIT
