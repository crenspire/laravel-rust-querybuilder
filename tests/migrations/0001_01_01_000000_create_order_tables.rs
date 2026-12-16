use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("customers", |table| {
            table.id();
            table.string("name");
            table.string("email");
        })
        .await?;
    tx.schema()
        .create("orders", |table| {
            table.id();
            table.foreign_id("customer_id");
            table.string("status");
            table.big_integer("total");
            table.boolean("paid");
            table.string("coupon").nullable();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("items", |table| {
            table.id();
            table.foreign_id("order_id");
            table.string("sku");
            table.big_integer("quantity");
        })
        .await
}
