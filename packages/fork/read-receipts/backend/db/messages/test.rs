use super::*;

#[sqlx::test(migrations = false)]
async fn migration_and_projections_use_only_official_receipts(pool: PgPool) -> anyhow::Result<()> {
    sqlx::raw_sql(include_str!("../test-schema.sql"))
        .execute(&pool)
        .await?;
    sqlx::raw_sql(r#"
        INSERT INTO email_links VALUES ('00000000-0000-0000-0000-000000000001', 'macro|owner@example.com');
        INSERT INTO email_messages(id, thread_id, link_id, is_sent, open_tracking_token, open_count, first_opened_at, last_opened_at)
        SELECT lpad(n::text,32,'0')::uuid, '00000000-0000-0000-0000-000000000010',
               '00000000-0000-0000-0000-000000000001', true, lpad(n::text,32,'0')::uuid,
               4, '2026-10-01T00:00:00Z'::timestamptz, '2026-10-03T00:00:00Z'::timestamptz
        FROM generate_series(1, 3) n;
        UPDATE email_messages SET is_draft=true WHERE id='00000000-0000-0000-0000-000000000003';
        INSERT INTO email_message_read_receipts(message_id,token,open_count,first_opened_at,last_opened_at)
        VALUES ('00000000-0000-0000-0000-000000000001', repeat('a',43), 2, '2026-10-02T00:00:00Z', '2026-10-04T00:00:00Z');
    "#).execute(&pool).await?;
    let migration = include_str!("../migrate.sql")
        .replace(":'cursor'", "'00000000-0000-0000-0000-000000000000'")
        .replace(":batch_size", "500");
    for _ in 0..2 {
        sqlx::raw_sql(&migration).execute(&pool).await?;
    }
    let first = opened_receipt(&pool, &"a".repeat(43)).await?.unwrap();
    assert_eq!(first.open_count, 4);
    assert_eq!(
        first.first_opened_at.unwrap().date_naive().to_string(),
        "2026-10-01"
    );
    assert_eq!(
        first.last_opened_at.unwrap().date_naive().to_string(),
        "2026-10-04"
    );
    assert_eq!(first.user_ids, ["macro|owner@example.com"]);
    let links = [Uuid::from_u128(1)];
    let statuses = receipt_statuses(
        &pool,
        &[Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3)],
        &links,
    )
    .await?;
    assert_eq!(statuses.len(), 2);
    assert!(
        receipt_statuses(&pool, &[Uuid::from_u128(1)], &[Uuid::from_u128(99)])
            .await?
            .is_empty()
    );
    // Legacy fields remain for rollback but are no longer a live data source.
    sqlx::raw_sql("UPDATE email_messages SET open_count=99")
        .execute(&pool)
        .await?;
    assert_eq!(
        opened_receipt(&pool, &"a".repeat(43))
            .await?
            .unwrap()
            .open_count,
        4
    );
    let latest = thread_statuses(&pool, &[Uuid::from_u128(16)], &links).await?;
    assert_eq!(latest.len(), 1);
    assert_eq!(latest[0].latest_sent_message_id, Uuid::from_u128(2));
    assert!(latest[0].is_opened);
    Ok(())
}
