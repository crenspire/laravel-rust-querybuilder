mod common;

use common::{order_ids, pick, seed};
use laravel::testing::prelude::*;

#[laravel::test(app = common::create)]
async fn exact_filters_compare_values_and_lists(app: Application) {
    let orders = seed().await.expect("seeded");

    assert_eq!(order_ids(&app, "filter[status]=paid").await, pick(&orders, &[0]));
    assert_eq!(
        order_ids(&app, "filter[status]=paid,shipped").await,
        pick(&orders, &[0, 2])
    );
    assert_eq!(
        order_ids(&app, "filter[status][]=paid&filter[status][]=pending").await,
        pick(&orders, &[0, 1])
    );
    assert_eq!(
        order_ids(&app, "filter[status]=all").await,
        pick(&orders, &[0, 1, 2, 3])
    );
    assert_eq!(order_ids(&app, "filter[paid]=false").await, pick(&orders, &[1, 3]));
    assert_eq!(order_ids(&app, "filter[coupon]=null").await, pick(&orders, &[1, 3]));
    assert_eq!(order_ids(&app, "filter[coupon_prefix]=SUM").await, pick(&orders, &[0]));
}

#[laravel::test(app = common::create)]
async fn relationship_filters_match_related_rows(app: Application) {
    let orders = seed().await.expect("seeded");

    assert_eq!(
        order_ids(&app, "filter[customer_email]=grace@example.com").await,
        pick(&orders, &[2, 3])
    );
    assert_eq!(
        order_ids(&app, "filter[customer_name]=love").await,
        pick(&orders, &[0, 1])
    );
}

#[laravel::test(app = common::create)]
async fn operator_filters_compare_ranges(app: Application) {
    let orders = seed().await.expect("seeded");

    assert_eq!(order_ids(&app, "filter[total][gte]=1500").await, pick(&orders, &[1, 2]));
    assert_eq!(
        order_ids(&app, "filter[total][gt]=100&filter[total][lt]=2000").await,
        pick(&orders, &[0, 1])
    );
    assert_eq!(
        order_ids(&app, "filter[total][between]=50,500").await,
        pick(&orders, &[0, 3])
    );
    assert_eq!(
        order_ids(&app, "filter[total][ne]=50,500").await,
        pick(&orders, &[1, 2])
    );

    app.get("/api/orders?filter[total][gte]=lots").await.assert_status(400);
    app.get("/api/orders?filter[total][near]=10").await.assert_status(400);
    app.get("/api/orders?filter[status][gte]=a").await.assert_status(400);
}

#[laravel::test(app = common::create)]
async fn scope_and_callback_filters(app: Application) {
    let orders = seed().await.expect("seeded");

    assert_eq!(order_ids(&app, "filter[large]=true").await, pick(&orders, &[1, 2]));
    assert_eq!(order_ids(&app, "filter[large]=0").await, pick(&orders, &[0, 1, 2, 3]));
    app.get("/api/orders?filter[large]=maybe").await.assert_status(400);
    assert_eq!(order_ids(&app, "filter[sku]=NUT-2").await, pick(&orders, &[0, 2]));
}

#[laravel::test(app = common::create)]
async fn unknown_filters_fail_with_the_allowed_ones(app: Application) {
    seed().await.expect("seeded");

    let response = app.get("/api/orders?filter[colour]=red").await;
    response.assert_status(400);
    let message = response.json()["message"].as_str().unwrap_or_default().to_owned();
    assert!(
        message.contains("`colour`") && message.contains("status, paid"),
        "got {message}"
    );
}

#[laravel::test]
async fn unknown_filters_may_be_ignored() {
    let app = common::configure()
        .with_env("QUERYBUILDER_IGNORE_INVALID_FILTERS", "true")
        .create();
    let orders = app.scope(async || seed().await).await.expect("seeded");

    assert_eq!(
        order_ids(&app, "filter[colour]=red&filter[status]=paid").await,
        pick(&orders, &[0])
    );
}
