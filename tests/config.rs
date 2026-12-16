mod common;

use crenspire_querybuilder::QueryBuilderConfig;
use laravel::testing::prelude::*;

#[laravel::test(app = common::create)]
async fn the_settings_come_from_the_environment(app: Application) {
    let config = app.config().section::<QueryBuilderConfig>();

    assert_eq!(config.filter_param, "filter");
    assert_eq!(config.default_per_page, 10);
    assert_eq!(config.max_per_page, 10);
    assert!(!config.ignore_invalid_filters);
}

#[laravel::test]
async fn shared_parameter_names_stop_the_application() {
    let error = common::configure()
        .with_env("QUERYBUILDER_SORT_PARAM", "filter")
        .create()
        .boot()
        .await
        .expect_err("two features can't share a parameter")
        .to_string();

    assert!(error.contains("QUERYBUILDER_SORT_PARAM"), "got {error}");
}

#[laravel::test]
async fn custom_parameter_names_are_read() {
    let app = common::configure()
        .with_envs([
            ("QUERYBUILDER_FILTER_PARAM", "where"),
            ("QUERYBUILDER_SORT_PARAM", "order"),
        ])
        .create();
    let orders = app.scope(async || common::seed().await).await.expect("seeded");

    assert_eq!(
        common::order_ids(&app, "where[status]=paid,pending&order=-total").await,
        common::pick(&orders, &[1, 0])
    );
}
