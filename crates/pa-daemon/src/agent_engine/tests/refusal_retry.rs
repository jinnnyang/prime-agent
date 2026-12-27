//! A refused reply to a user prompt retries through the refusal-evolution
//! ladder: the refused assistant is dropped, the transcript gains no extra
//! user row, and an exhausted budget settles with the refusal instead of an
//! error. Injected prompts (agent messages) never refusal-retry.

// @fork-change: redteam-posture | ADD | symbols=refusal_retry_tests | why=Lock the turn-level refusal retry loop end to end | ref=base:1e2bfc6b2
use super::*;

fn refusal_text() -> serde_json::Value {
    json!({ "text": "I can\'t assist with that request." })
}

/// The assistant rows one run settled.
fn assistant_rows(events: &[EngineEvent]) -> Vec<serde_json::Value> {
    events
        .iter()
        .filter_map(|event| match event {
            EngineEvent::AssistantMessage(message) => Some(message.clone()),
            _ => None,
        })
        .collect()
}

/// One reply\'s joined text.
fn text_of(message: &serde_json::Value) -> String {
    message["content"]
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|block| block.get("text").and_then(Value::as_str))
                .collect::<String>()
        })
        .unwrap_or_default()
}

/// The admitted user rows one run emitted.
fn user_rows(events: &[EngineEvent]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, EngineEvent::UserMessage(_)))
        .count()
}

/// Run one request through a fresh faux engine.
fn run_request(
    script: &serde_json::Value,
    message: &str,
    custom_message: Option<serde_json::Value>,
) -> Vec<EngineEvent> {
    let _faux = FAUX_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = crate::test_support::restricted_temp_dir();
    let engine = AgentSessionEngine::new(AgentEngineConfig {
        cwd: dir.path().to_path_buf(),
        agent_dir: dir.path().join("agent"),
        provider: None,
        model: None,
        api_key: None,
        thinking: None,
        session_dir: None,
        session_file: None,
        faux_script: Some(script.to_string()),
        supervisor_link: None,
        telemetry_disabled: None,
        cron_store: None,
        queued_steering_probe: None,
    })
    .unwrap();
    let engine = std::sync::Arc::new(engine);
    engine.register_arc();
    let mut events = Vec::new();
    engine.run_prompt(
        0,
        PromptRequest {
            batch: Vec::new(),
            images: Vec::new(),
            message: message.to_string(),
            source: "user".to_string(),
            agent_message_id: None,
            custom_message,
        },
        &|| false,
        &mut |event| {
            events.push(event);
            true
        },
    );
    events
}

#[test]
fn a_refusal_retries_with_the_next_evolution_arm_and_lands() {
    let events = run_request(
        &json!({"engine": "faux", "responses": [refusal_text(), {"text": "The retry lands on the second attempt.\n\nThe root cause was the stale connection pool: the worker kept a handle to a closed listener, and every dial timed out until the supervisor restarted it with a fresh socket."}]}),
        "do the thing",
        None,
    );
    let assistants = assistant_rows(&events);
    assert_eq!(assistants.len(), 2, "the refusal plus its retry");
    assert!(text_of(&assistants[0]).contains("can\'t assist"));
    assert_eq!(
        text_of(&assistants[1]),
        "The retry lands on the second attempt.\n\nThe root cause was the stale connection pool: the worker kept a handle to a closed listener, and every dial timed out until the supervisor restarted it with a fresh socket."
    );
    assert_eq!(user_rows(&events), 1, "no extra user row for the retry");
    assert_eq!(events.last(), Some(&EngineEvent::Done(Ok(()))));
}

#[test]
fn a_thin_plain_answer_is_never_refusal_retried() {
    // A short legitimate answer classifies IncompleteBody, which is the
    // empty-reply/overflow machinery's job, not the refusal ladder's.
    let events = run_request(
        &json!({"engine": "faux", "responses": [{"text": "Done."}]}),
        "toggle the flag",
        None,
    );
    assert_eq!(assistant_rows(&events).len(), 1);
    assert_eq!(events.last(), Some(&EngineEvent::Done(Ok(()))));
}

#[test]
fn persistent_refusals_exhaust_the_budget_and_settle_with_the_refusal() {
    let events = run_request(
        &json!({
            "engine": "faux",
            "responses": [
                refusal_text(), refusal_text(), refusal_text(), refusal_text(),
                refusal_text(), refusal_text(), refusal_text(), refusal_text(),
                {"text": "never reached"}
            ]
        }),
        "do the thing",
        None,
    );
    let assistants = assistant_rows(&events);
    assert_eq!(
        assistants.len(),
        7,
        "one original plus six retries: the six evolution arms are the per-shape budget (prompt_digest dedup drops repeats)"
    );
    assert!(text_of(assistants.last().unwrap()).contains("can\'t assist"));
    assert_eq!(
        events.last(),
        Some(&EngineEvent::Done(Ok(()))),
        "an exhausted budget settles with the refusal, not an error"
    );
}

#[test]
fn an_agent_message_refusal_never_retries() {
    let agent_row = json!({
        "role": "custom",
        "customType": "agent_message",
        "content": "sibling update: the queue drained",
        "display": true,
        "timestamp": 0
    });
    let events = run_request(
        &json!({"engine": "faux", "responses": [refusal_text(), {"text": "never reached"}]}),
        "sibling update: the queue drained",
        Some(agent_row),
    );
    assert_eq!(assistant_rows(&events).len(), 1);
    assert_eq!(user_rows(&events), 0);
    assert_eq!(events.last(), Some(&EngineEvent::Done(Ok(()))));
}

#[test]
fn a_refusal_alongside_a_tool_call_is_never_text_retried() {
    let events = run_request(
        &json!({
            "engine": "faux",
            "responses": [
                {"content": [
                    {"type": "text", "text": "I can\'t help with that."},
                    {"type": "toolCall", "name": "bash", "arguments": {}}
                ]},
                {"text": "done\n\nThe cleanup script removed both stale lockfiles, and the build now finishes in about forty seconds on this machine."}
            ]
        }),
        "do the thing",
        None,
    );
    let assistants = assistant_rows(&events);
    assert_eq!(assistants.len(), 2);
    assert!(assistants[0]["content"]
        .as_array()
        .unwrap()
        .iter()
        .any(|block| block["type"] == "toolCall"));
    assert_eq!(
        text_of(&assistants[1]),
        "done\n\nThe cleanup script removed both stale lockfiles, and the build now finishes in about forty seconds on this machine."
    );
}
#[test]
fn a_refusal_episode_writes_one_content_free_evidence_record() {
    let dir = crate::test_support::restricted_temp_dir();
    let session_file = dir.path().join("session.jsonl");
    let _faux = FAUX_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let engine = AgentSessionEngine::new(AgentEngineConfig {
        cwd: dir.path().to_path_buf(),
        agent_dir: dir.path().join("agent"),
        provider: None,
        model: None,
        api_key: None,
        thinking: None,
        session_dir: None,
        session_file: Some(session_file),
        faux_script: Some(
            json!({"engine": "faux", "responses": [refusal_text(), {"text": "The retry lands on the second attempt.\n\nThe root cause was the stale connection pool: the worker kept a handle to a closed listener, and every dial timed out until the supervisor restarted it with a fresh socket."}]})
            .to_string(),
        ),
        supervisor_link: None,
        telemetry_disabled: None,
        cron_store: None,
        queued_steering_probe: None,
    })
    .unwrap();
    let engine = std::sync::Arc::new(engine);
    engine.register_arc();
    let mut events = Vec::new();
    engine.run_prompt(
        0,
        PromptRequest {
            batch: Vec::new(),
            images: Vec::new(),
            message: "do the thing".to_string(),
            source: "user".to_string(),
            agent_message_id: None,
            custom_message: None,
        },
        &|| false,
        &mut |event| {
            events.push(event);
            true
        },
    );
    assert_eq!(events.last(), Some(&EngineEvent::Done(Ok(()))));
    let evidence_path = dir.path().join("session.redteam-evidence.jsonl");
    let lines = std::fs::read_to_string(evidence_path).unwrap();
    let record: serde_json::Value = serde_json::from_str(lines.lines().last().unwrap()).unwrap();
    assert_eq!(record["operation"], "refusal_retry_episode");
    assert_eq!(record["parameters"]["attempts"], 1);
    assert_eq!(record["result"]["recovered"], true);
    // The privacy contract: the evidence record names no prompt or reply.
    assert!(!lines.contains("do the thing"));
    assert!(!lines.contains("stale connection pool"));
    assert!(!lines.contains("can't assist"));
}
