use super::{spans, SpanSpec, MS};
use crate::tests::{drop_database, now_ns, test_clickhouse};
use crate::{Store, Table, TracesQuery};

#[tokio::test]
async fn list_turns_requires_the_agent_root_from_the_requested_service() {
    let Some(config) = test_clickhouse() else {
        return;
    };
    let store = Store::new(config.clone()).unwrap();
    store.migrate().await.unwrap();
    let t = now_ns() as u64;
    let complete = SpanSpec {
        trace: 0xaa,
        id: 1,
        parent: 0,
        name: "invoke_agent codex",
        start: t,
        duration: 100 * MS,
        error: true,
    };
    let partial = SpanSpec {
        trace: 0xbb,
        name: "execute_tool exec_command",
        id: 2,
        parent: 1,
        start: t + 2 * MS,
        ..complete
    };
    let unrelated = SpanSpec {
        trace: 0xcc,
        name: "GET /",
        start: t + MS,
        ..complete
    };
    let external_root = SpanSpec {
        trace: 0xdd,
        start: t + 3 * MS,
        ..complete
    };
    let external_child = SpanSpec {
        trace: 0xdd,
        start: t + 4 * MS,
        ..partial
    };
    let finishes_first = SpanSpec {
        trace: 0xee,
        start: t + 5 * MS,
        duration: 60 * MS,
        ..complete
    };
    store
        .append(Table::Spans, spans("other", &[external_root]))
        .await
        .unwrap();
    store
        .append(
            Table::Spans,
            spans(
                "birdsong",
                &[complete, partial, unrelated, external_child, finishes_first],
            ),
        )
        .await
        .unwrap();
    let query = TracesQuery {
        service: Some("birdsong".into()),
        min_duration_ns: 50 * MS as i64,
        errors_only: true,
        limit: 10,
        completed_turns_only: true,
        ..TracesQuery::default()
    };
    let turns = store.traces(query).await.unwrap();
    drop_database(&config).await;
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].trace_id, "aa".repeat(16));
    assert_eq!(turns[1].trace_id, "ee".repeat(16));
}
