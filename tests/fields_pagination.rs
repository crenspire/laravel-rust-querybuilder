mod common;

use common::{ids, pick, seed};
use crenspire_querybuilder::{AllowedFilter, InvalidQuery, Part, QueryBuilder, QueryParams};
use laravel::testing::prelude::*;

#[laravel::test(app = common::create)]
async fn sparse_fieldsets_keep_the_key_and_includes(app: Application) {
    seed().await.expect("seeded");

    let response = app
        .get("/api/orders?fields[orders]=total&include=customer&fields[customer]=name")
        .await;
    response.assert_status(200);
    let json = response.json();
    let first = json["data"][0].as_object().expect("an order");
    let keys: Vec<&str> = first.keys().map(String::as_str).collect();
    assert_eq!(keys.len(), 3, "got {keys:?}");
    assert!(keys.contains(&"id") && keys.contains(&"total") && keys.contains(&"customer"));
    assert_eq!(
        json["data"][0]["customer"],
        serde_json::json!({"id": 1, "name": "Ada Lovelace"})
    );
    assert_eq!(json["total"], 4);

    app.get("/api/orders?fields[orders]=customer_id")
        .await
        .assert_status(400);
    app.get("/api/orders?fields[customer]=email").await.assert_status(400);
}

#[laravel::test(app = common::create)]
async fn pagination_reads_and_caps_the_page_size(app: Application) {
    let orders = seed().await.expect("seeded");

    let page = app.get("/api/orders?per_page=2&page=2&sort=-total").await.json();
    assert_eq!(ids(&page), pick(&orders, &[0, 3]));
    assert_eq!(page["per_page"], 2);

    let capped = app.get("/api/orders?per_page=500").await.json();
    assert_eq!(capped["per_page"], 10);

    app.get("/api/orders?per_page=none").await.assert_status(400);
}

#[laravel::test(app = common::create)]
async fn queries_run_without_a_request(_app: Application) {
    let orders = seed().await.expect("seeded");

    let pending = QueryBuilder::new(
        common::Order::query(),
        QueryParams::from_pairs([("filter[status]", "pending")]),
    )
    .allowed_filters([AllowedFilter::exact("status")])
    .get()
    .await
    .expect("allowed");
    assert_eq!(
        pending.iter().map(|order| order.id).collect::<Vec<_>>(),
        pick(&orders, &[1])
    );

    let error = QueryBuilder::new(common::Order::query(), "sort=total")
        .build()
        .expect_err("no sorts are allowed");
    assert_eq!(error.part, Part::Sort);
    let _: &InvalidQuery = &error;
}
