mod common;

use common::{order_ids, pick, seed};
use laravel::testing::prelude::*;

#[laravel::test(app = common::create)]
async fn sorts_follow_the_request_or_the_default(app: Application) {
    let orders = seed().await.expect("seeded");

    assert_eq!(order_ids(&app, "sort=-total").await, pick(&orders, &[2, 1, 0, 3]));
    assert_eq!(order_ids(&app, "sort=total").await, pick(&orders, &[3, 0, 1, 2]));
    assert_eq!(
        order_ids(&app, "sort=-total,newest").await,
        pick(&orders, &[2, 1, 0, 3])
    );
    assert_eq!(order_ids(&app, "").await, pick(&orders, &[0, 1, 2, 3]));

    app.get("/api/orders?sort=password").await.assert_status(400);
}

#[laravel::test(app = common::create)]
async fn includes_load_relations_and_counts(app: Application) {
    seed().await.expect("seeded");

    let response = app.get("/api/orders?include=customer,items,itemsCount").await;
    response.assert_status(200);
    let json = response.json();
    let first = &json["data"][0];
    assert_eq!(first["customer"]["name"], "Ada Lovelace");
    assert_eq!(first["items"].as_array().map(Vec::len), Some(2));
    assert_eq!(first["items_count"], 2);

    let without = app.get("/api/orders").await.json();
    assert!(without["data"][0].get("customer").is_none());

    app.get("/api/orders?include=secrets").await.assert_status(400);
}
