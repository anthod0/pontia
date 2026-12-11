mod support;
use pontia_core::{
    LaunchMode, SessionMode,
    delivery::{DeliveryOutcome, DeliveryTarget, TargetDispatcher},
};
use pontia_schedule::{
    APPLICATION_ID, CreateSchedule, DeliveryTargetKind, RunReference, ScheduleService,
};
use serde_json::json;
use std::sync::{Arc, Mutex};
use support::Fixture;

#[tokio::test]
async fn concurrent_manual_triggers_share_one_foreground_yolo_session_and_input() {
    let f = Fixture::new().await;
    let id = f.service.create(f.request.clone()).await.unwrap();
    let (a, b) = tokio::join!(
        f.service.trigger_now(&id, false),
        f.service.trigger_now(&id, false)
    );
    let run = a.unwrap();
    assert_eq!(run, b.unwrap());
    let token: String = sqlx::query_scalar("SELECT session_token FROM sessions WHERE session_id=?")
        .bind(run.session_id.as_deref().unwrap())
        .fetch_one(&f.control.db())
        .await
        .unwrap();
    {
        let requests = f.client.launches.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].mode, SessionMode::Yolo);
        assert_eq!(requests[0].launch_mode, LaunchMode::Foreground);
        assert_eq!(requests[0].environment.len(), 1);
        assert!(requests[0].environment.get("PONTIA_SESSION_TOKEN") == Some(&token));
    }
    let owner = f
        .control
        .queries()
        .session_ownership(run.session_id.as_deref().unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(owner.application_id, APPLICATION_ID);
    assert_eq!(owner.reference, format!("{id}:{}", run.scheduled_for));
    let inputs: Vec<String> =
        sqlx::query_scalar("SELECT input_summary FROM inbox_messages WHERE session_id=?")
            .bind(run.session_id.as_deref().unwrap())
            .fetch_all(&f.control.db())
            .await
            .unwrap();
    assert_eq!(inputs, [f.request.prompt.unwrap()]);
    let runs = f.service.list_runs(&id, 10).await.unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].session_state.as_deref(),
        Some(
            f.control
                .queries()
                .get_session(run.session_id.as_deref().unwrap())
                .await
                .unwrap()
                .unwrap()
                .state
                .as_str()
        )
    );
}

#[tokio::test]
async fn recovery_repairs_links_rearms_exit_and_terminates_an_orphan_without_resending() {
    let f = Fixture::new().await;
    let id = f.service.create(f.request.clone()).await.unwrap();
    let run = f.service.trigger_now(&id, false).await.unwrap();
    let db = f.control.db();
    sqlx::query("DELETE FROM schedule_runs")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE sessions SET exit_when_done=0")
        .execute(&db)
        .await
        .unwrap();
    let reference = RunReference::new(&id, "2025-04-01T00:00:00Z".parse().unwrap()).unwrap();
    sqlx::query("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES ('orphan','acp','created','schedule',?)").bind(reference.encode()).execute(&db).await.unwrap();
    let service = ScheduleService::new(f.control.clone());
    service.recover().await.unwrap();
    let rows = service.list_runs(&id, 10).await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].session_id, run.session_id);
    assert_eq!(rows[1].session_id.as_deref(), Some("orphan"));
    assert_eq!(*f.client.exits.lock().unwrap(), ["orphan"]);
    let armed: bool = sqlx::query_scalar("SELECT exit_when_done FROM sessions WHERE session_id=?")
        .bind(run.session_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(armed);
    assert_eq!(f.client.launches.lock().unwrap().len(), 1);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM inbox_messages")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[derive(Clone, Default)]
struct Dispatcher(Arc<Mutex<Vec<(DeliveryTarget, String)>>>);
impl TargetDispatcher for Dispatcher {
    async fn dispatch(&self, target: &DeliveryTarget, text: &str) -> DeliveryOutcome {
        self.0.lock().unwrap().push((target.clone(), text.into()));
        match target {
            DeliveryTarget::Session { session_id } if session_id == "offline" => {
                DeliveryOutcome::RetryableFailure
            }
            DeliveryTarget::Session { session_id } if session_id == "gone" => {
                DeliveryOutcome::PermanentFailure
            }
            DeliveryTarget::Session { session_id } if session_id == "uncertain" => {
                DeliveryOutcome::Uncertain
            }
            _ => DeliveryOutcome::Delivered,
        }
    }
}

async fn completed_session(f: &Fixture, target: &str, history: bool) -> String {
    let kind = if target == "ops" {
        DeliveryTargetKind::Bot
    } else {
        DeliveryTargetKind::Session
    };
    let id = f
        .service
        .create(CreateSchedule {
            delivery_target_kind: kind,
            delivery_target_id: target.into(),
            ..f.request.clone()
        })
        .await
        .unwrap();
    let session = f
        .service
        .trigger_now(&id, false)
        .await
        .unwrap()
        .session_id
        .unwrap();
    let db = f.control.db();
    if history {
        sqlx::query("INSERT INTO agent_bindings(id,session_id,client_type,launch_cwd,client_session_key,metadata) VALUES (?,?, 'acp',?,?,'{}')").bind(&session).bind(&session).bind(f.root.path().to_str().unwrap()).bind(&session).execute(&db).await.unwrap();
    }
    sqlx::query("INSERT INTO turns(turn_id,session_id,state,head_cursor,tail_cursor,topology_status) VALUES (?,?,'completed','start','end','root')").bind(format!("zz_{session}")).bind(&session).execute(&db).await.unwrap();
    f.control
        .event_ingest_service()
        .ingest_pontia_event(pontia_agent_control::PontiaEvent::new(
            &session,
            None,
            pontia_agent_control::PontiaEventSource::ExternalApi,
            "acp",
            pontia_agent_control::PontiaEventType::SessionExited,
            json!({"reason":"done"}),
        ))
        .await
        .unwrap();
    id
}

#[tokio::test]
async fn bounded_history_and_dispatch_retries_release_the_cursor_and_deliver_full_replies() {
    let f = Fixture::new().await;
    let dispatcher = Dispatcher::default();
    let sub = f.service.register_events(dispatcher.clone()).await.unwrap();
    completed_session(&f, "missing-history", false).await;
    completed_session(&f, "offline", true).await;
    completed_session(&f, "ops", true).await;
    let deleted = completed_session(&f, "deleted", true).await;
    f.service.delete(&deleted).await.unwrap();
    completed_session(&f, "live", true).await;
    for _ in 0..16 {
        assert!(sub.catch_up().await.is_err());
        tokio::time::pause();
        tokio::time::advance(std::time::Duration::from_secs(31)).await;
        tokio::time::resume();
    }
    sub.catch_up().await.unwrap();
    sub.catch_up().await.unwrap();
    let calls = dispatcher.0.lock().unwrap();
    assert_eq!(calls.len(), 11);
    assert!(calls[..9].iter().all(|(t, _)| t
        == &DeliveryTarget::Session {
            session_id: "offline".into()
        }));
    assert_eq!(
        calls[9].0,
        DeliveryTarget::Application {
            application_id: "bot".into(),
            target_id: "ops".into()
        }
    );
    assert_eq!(
        calls[10].0,
        DeliveryTarget::Session {
            session_id: "live".into()
        }
    );
    assert!(
        calls
            .iter()
            .all(|(_, text)| text.starts_with("<source type=\"schedule\" ")
                && text.ends_with(&support::reply()))
    );
}

#[tokio::test]
async fn terminal_outcomes_advance_and_a_failed_last_turn_never_delivers_an_earlier_reply() {
    let f = Fixture::new().await;
    let dispatcher = Dispatcher::default();
    let sub = f.service.register_events(dispatcher.clone()).await.unwrap();
    let id = completed_session(&f, "failed", true).await;
    let run = f.service.list_runs(&id, 1).await.unwrap().pop().unwrap();
    sqlx::query("INSERT INTO turns(turn_id,session_id,state) VALUES ('zzz_failed',?,'failed')")
        .bind(run.session_id)
        .execute(&f.control.db())
        .await
        .unwrap();
    for target in ["uncertain", "gone", "live"] {
        completed_session(&f, target, true).await;
    }
    sub.catch_up().await.unwrap();
    sub.catch_up().await.unwrap();
    let calls = dispatcher.0.lock().unwrap();
    assert!(!calls[0].1.contains(&support::reply()));
    assert!(calls[0].1.contains("without a completed final turn"));
    assert_eq!(
        calls.iter().map(|(t, _)| t.clone()).collect::<Vec<_>>(),
        ["failed", "uncertain", "gone", "live"].map(|id| DeliveryTarget::Session {
            session_id: id.into()
        })
    );
}

#[tokio::test]
async fn startup_error_event_repairs_a_missing_link_and_delivers_failure() {
    let f = Fixture::new().await;
    let dispatcher = Dispatcher::default();
    let sub = f.service.register_events(dispatcher.clone()).await.unwrap();
    let id = f.service.create(f.request.clone()).await.unwrap();
    let run = f.service.trigger_now(&id, false).await.unwrap();
    sqlx::query("DELETE FROM schedule_runs WHERE run_id=?")
        .bind(run.run_id)
        .execute(&f.control.db())
        .await
        .unwrap();
    f.control
        .event_ingest_service()
        .ingest_pontia_event(pontia_agent_control::PontiaEvent::new(
            run.session_id.as_deref().unwrap(),
            None,
            pontia_agent_control::PontiaEventSource::RuntimeManager,
            "acp",
            pontia_agent_control::PontiaEventType::SessionError,
            json!({"reason":"startup_failed","failure":{"message":"test"}}),
        ))
        .await
        .unwrap();
    sub.catch_up().await.unwrap();
    let runs = f.service.list_runs(&id, 10).await.unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].session_id, run.session_id);
    let calls = dispatcher.0.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].1.ends_with("\n\ntest"));
}

#[tokio::test]
async fn turn_failures_deliver_the_summary_before_session_exit() {
    for (kind, source) in [
        ("turn.failed", "agent_adapter"),
        ("turn.dispatch_failed", "runtime_manager"),
    ] {
        let f = Fixture::new().await;
        let dispatcher = Dispatcher::default();
        let sub = f.service.register_events(dispatcher.clone()).await.unwrap();
        let id = f.service.create(f.request.clone()).await.unwrap();
        let session = f
            .service
            .trigger_now(&id, false)
            .await
            .unwrap()
            .session_id
            .unwrap();
        let failure =
            json!({"summary":"Provider rejected input","category":"protocol","code":"bad_request"});
        let db = f.control.db();
        let turn: String = sqlx::query_scalar(
            "UPDATE turns SET state='failed',failure=? WHERE session_id=? RETURNING turn_id",
        )
        .bind(failure.to_string())
        .bind(&session)
        .fetch_one(&db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO events(event_id,session_id,turn_id,source,client_type,event_type,occurred_at,payload) VALUES ('failure',?,?,?,'acp',?,'2026-01-01T00:00:00Z',?)")
            .bind(&session).bind(turn).bind(source).bind(kind).bind(json!({"failure":failure}).to_string()).execute(&db).await.unwrap();
        sub.catch_up().await.unwrap();
        assert_eq!(
            dispatcher.0.lock().unwrap()[0].1,
            format!("<source type=\"schedule\" schedule_id=\"{id}\" />\n\nProvider rejected input")
        );
        sqlx::query("INSERT INTO events(event_id,session_id,source,client_type,event_type,occurred_at) VALUES ('exit',?,'agent_client','acp','session.exited','2026-01-01T00:00:01Z')")
            .bind(&session).execute(&db).await.unwrap();
        sub.catch_up().await.unwrap();
        assert_eq!(dispatcher.0.lock().unwrap().len(), 1);
    }
}
