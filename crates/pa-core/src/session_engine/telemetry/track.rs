//! The one-shot daemon/worker event trackers: the `daemon event` surface the
//! supervisor seams call once per lifecycle event. Counts/categories only, never session
//! payload (the module's privacy contract).
use super::{base_properties, TelemetryClient, Value};

/// Track the supervision summary (`daemon event`, kind `summary`): the
/// frequent supervision events of one window as `<kind>_count`
/// properties. Kinds and counts only, never session payload.
pub fn track_daemon_event_summary(
    client: &TelemetryClient,
    window_ms: u64,
    counts: &std::collections::BTreeMap<String, u64>,
    saved_sessions_usage_rows_max: u64,
) {
    let mut properties = base_properties("daemon");
    properties.set("kind", Value::from("summary"));
    properties.set("window_ms", Value::from(window_ms));
    for (key, count) in counts {
        properties.set(key, Value::from(*count));
    }
    if counts.contains_key("saved_sessions_list_count") {
        properties.set(
            "saved_sessions_usage_rows_max",
            Value::from(saved_sessions_usage_rows_max),
        );
    }
    client.track("daemon event", properties);
}

/// Track the boot descriptor-adoption pass's `daemon event` (schema v1, kind
/// `worker_adoption`): the boot kind and per-outcome counts, never session payload.
/// `skipped_idle` counts the dead descriptors the busy-evidence filter parked.
pub fn track_worker_adoption(
    client: &TelemetryClient,
    boot: &str,
    adopted_live: usize,
    revived: usize,
    skipped_idle: usize,
    stopped: usize,
    failed: usize,
) {
    let mut properties = base_properties("daemon");
    properties.set("kind", Value::from("worker_adoption"));
    properties.set("boot", Value::from(boot));
    properties.set("adopted_live", Value::from(adopted_live));
    properties.set("revived", Value::from(revived));
    properties.set("skipped_idle", Value::from(skipped_idle));
    properties.set("stopped", Value::from(stopped));
    properties.set("failed", Value::from(failed));
    client.track("daemon event", properties);
}

/// Track the live-catalog warm-up settle's `daemon event` (schema v1, kind
/// `catalog_refresh`): how many models the resolved no-cold-start chain serves after the
/// startup refresh. A count only, never model ids, credentials, or catalog payloads.
pub fn track_catalog_refresh(client: &TelemetryClient, count: usize) {
    let mut properties = base_properties("daemon");
    properties.set("kind", Value::from("catalog_refresh"));
    properties.set("count", Value::from(count));
    client.track("daemon event", properties);
}

/// Track the abort supervision's terminal declaration (`daemon event`,
/// schema v1, kind `compaction_abort_declared`): the supervisor declared
/// a wedged worker's compaction aborted after its abort grace expired. A
/// count only, never session payload.
pub fn track_compaction_abort_declared(client: &TelemetryClient) {
    let mut properties = base_properties("daemon");
    properties.set("kind", Value::from("compaction_abort_declared"));
    properties.set("count", Value::from(1));
    client.track("daemon event", properties);
}

/// Track the parent-death child close's `daemon event` (kind `worker_children_closed`):
/// how many resident RLM children the supervisor stopped with a hard-killed parent worker.
/// A count only, never session payload.
pub fn track_worker_children_closed(client: &TelemetryClient, count: usize) {
    let mut properties = base_properties("daemon");
    properties.set("kind", Value::from("worker_children_closed"));
    properties.set("count", Value::from(count));
    client.track("daemon event", properties);
}

/// Track a digest render that carries a page-backed memory index
/// (`daemon event`, schema v1, kind `memory_index`): how many pages the agent
/// has, how many types, and which truncation rung the budget forced. Counts
/// only — never a slug, title, hook, or page body.
pub fn track_memory_index(client: &TelemetryClient, pages: usize, kinds: usize, rung: u8) {
    let mut properties = base_properties("daemon");
    properties.set("kind", Value::from("memory_index"));
    properties.set("pages", Value::from(pages));
    properties.set("kinds", Value::from(kinds));
    properties.set("rung", Value::from(rung));
    client.track("daemon event", properties);
}

/// Track page-backed memory adoption once per session start: the agent has
/// pages on disk and the digest will route through them. Counts only, and only
/// when pages exist — an agent on the legacy entry store reports nothing.
pub fn track_memory_index_adoption(
    client: &TelemetryClient,
    agent_dir: &std::path::Path,
    budget_chars: usize,
) {
    let pages = crate::memory::load_pages(agent_dir);
    if pages.is_empty() {
        return;
    }
    let index = crate::memory::render_index(&pages, budget_chars);
    let kinds = pages
        .iter()
        .map(|page| page.kind.as_str())
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    track_memory_index(client, pages.len(), kinds, index.rung);
}
