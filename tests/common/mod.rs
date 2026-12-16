//! The test application: customers, orders, and items, and an `/api/orders` route built with the
//! query builder.

#![allow(dead_code, reason = "each test crate uses a part of the helpers")]

use crenspire_querybuilder::{
    AllowedFilter, AllowedInclude, AllowedSort, FilterValue, QueryBuilder, QueryBuilderServiceProvider, QueryParams,
};
use laravel::db::Builder;
use laravel::foundation::ApplicationBuilder;
use laravel::http::Json;
use laravel::model::{BelongsTo, HasMany, Relation, create, model};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

laravel::db::migrations!(pub fn migrations = "tests/migrations");

#[model]
pub struct Customer {
    pub id: i64,
    pub name: String,
    pub email: String,
}

#[model]
pub struct Order {
    pub id: i64,
    pub customer_id: i64,
    pub status: String,
    pub total: i64,
    pub paid: bool,
    pub coupon: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub customer: BelongsTo<Customer>,
    #[has_many]
    pub items: HasMany<Item>,
}

#[model]
pub struct Item {
    pub id: i64,
    pub order_id: i64,
    pub sku: String,
    pub quantity: i64,
}

impl Order {
    /// Orders of at least 1000.
    pub fn large(query: Builder<Order>) -> Builder<Order> {
        query.filter(Order::total.ge(1000))
    }
}

/// `GET /api/orders`, the endpoint most tests call.
pub async fn index(params: QueryParams) -> laravel::Result<Json<serde_json::Value>> {
    let orders = QueryBuilder::new(Order::query(), params)
        .allowed_filters([
            AllowedFilter::exact("status").ignore(["all"]),
            AllowedFilter::exact("paid"),
            AllowedFilter::exact("customer_email")
                .through(Order::customer)
                .column("email"),
            AllowedFilter::partial("customer_name")
                .through(Order::customer)
                .column("name"),
            AllowedFilter::operator("total").parse_as::<i64>(),
            AllowedFilter::exact("coupon").nullable(),
            AllowedFilter::begins_with("coupon_prefix").column("coupon"),
            AllowedFilter::scope("large", Order::large),
            AllowedFilter::callback("sku", |query, value: &FilterValue| {
                Ok(query.filter(Order::items.exists_where(Item::sku.eq(value.first()))))
            }),
        ])
        .allowed_sorts([AllowedSort::field("total"), AllowedSort::column("newest", "created_at")])
        .default_sort(["id"])
        .allowed_includes([
            AllowedInclude::relation("customer", Order::customer),
            AllowedInclude::relation("items", Order::items),
            AllowedInclude::count("itemsCount", Order::items),
        ])
        .allowed_fields(["id", "status", "total", "customer.name", "items.*"]);

    let page = orders.paginate().await?;

    orders.json(&page)
}

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("DB_CONNECTION", "sqlite"),
            ("DATABASE_URL", "sqlite::memory:"),
            ("QUERYBUILDER_DEFAULT_PER_PAGE", "10"),
            ("QUERYBUILDER_MAX_PER_PAGE", "10"),
        ])
        .with_providers(|providers| {
            providers.add(QueryBuilderServiceProvider);
        })
        .with_migrations(migrations())
        .with_routing(|routing, _| {
            routing.api(|route| {
                route.get("/orders", index);
            });
        })
        .refresh_database()
}

pub fn create() -> Application {
    configure().create()
}

/// Two customers with four orders between them, in the order they were created.
pub async fn seed() -> laravel::Result<Vec<Order>> {
    let ada = create!(Customer {
        name: "Ada Lovelace",
        email: "ada@example.com"
    })
    .await?;
    let grace = create!(Customer {
        name: "Grace Hopper",
        email: "grace@example.com"
    })
    .await?;

    let orders = vec![
        create!(Order {
            customer_id: ada.id,
            status: "paid",
            total: 500_i64,
            paid: true,
            coupon: Some(String::from("SUMMER10"))
        })
        .await?,
        create!(Order {
            customer_id: ada.id,
            status: "pending",
            total: 1500_i64,
            paid: false
        })
        .await?,
        create!(Order {
            customer_id: grace.id,
            status: "shipped",
            total: 2500_i64,
            paid: true,
            coupon: Some(String::from("WINTER5"))
        })
        .await?,
        create!(Order {
            customer_id: grace.id,
            status: "cancelled",
            total: 50_i64,
            paid: false
        })
        .await?,
    ];
    create!(Item {
        order_id: orders[0].id,
        sku: "BOLT-1",
        quantity: 10_i64
    })
    .await?;
    create!(Item {
        order_id: orders[0].id,
        sku: "NUT-2",
        quantity: 5_i64
    })
    .await?;
    create!(Item {
        order_id: orders[2].id,
        sku: "NUT-2",
        quantity: 1_i64
    })
    .await?;

    Ok(orders)
}

/// The ids of the orders in a paginated response.
pub fn ids(json: &serde_json::Value) -> Vec<i64> {
    json["data"]
        .as_array()
        .map(|orders| orders.iter().filter_map(|order| order["id"].as_i64()).collect())
        .unwrap_or_default()
}

/// Requests `/api/orders?query`, asserts a 200, and returns the ids of the orders.
pub async fn order_ids(app: &Application, query: &str) -> Vec<i64> {
    let response = app.get(&format!("/api/orders?{query}")).await;
    response.assert_status(200);
    ids(&response.json())
}

/// The ids of `orders` at the given positions.
pub fn pick(orders: &[Order], positions: &[usize]) -> Vec<i64> {
    positions.iter().map(|&i| orders[i].id).collect()
}
