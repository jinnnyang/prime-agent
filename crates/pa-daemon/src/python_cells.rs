// @fork-change: web-protocol | ADD | symbols=execute_python_cell,stop_python_cell,list_python_names | why=Direct user Python cell execution, cancellation, and namespace listing commands | ref=base:ed568f8de
//! Direct user Python cells: session-kernel execution, cancellation, and
//! namespace browsing (the web client's temporary cell runner).

use crate::protocol::{response_failure, response_success, DaemonResponse};
use crate::worker::Worker;
use pa_core::kernel::cancellation::AbortSignal;
use serde_json::{json, Value};

impl Worker {
    /// `execute_python_cell { code, cellId? }`: run one user cell in the
    /// session's shared kernel and answer once it settles. The client's
    /// `cellId` is the cancellation key for `stop_python_cell`.
    pub(crate) async fn handle_execute_python_cell(&self, payload: &Value) -> DaemonResponse {
        if let Err(response) = self.require_created("execute_python_cell") {
            return response;
        }
        let Some(code) = payload.get("code").and_then(Value::as_str) else {
            return response_failure(
                None,
                "execute_python_cell",
                "execute_python_cell requires a code string",
                None,
            );
        };
        let cell_id = match payload.get("cellId") {
            None | Some(Value::Null) => uuid::Uuid::new_v4().to_string(),
            Some(Value::String(cell_id)) if !cell_id.trim().is_empty() => cell_id.clone(),
            Some(_) => {
                return response_failure(
                    None,
                    "execute_python_cell",
                    "cellId must be a non-empty string",
                    None,
                )
            }
        };
        let Some(engine) = self.agent_engine.clone() else {
            return response_failure(None, "execute_python_cell", "Kernel is not running", None);
        };
        let signal = AbortSignal::new();
        {
            let mut cells = self
                .user_python_cells
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if cells.contains_key(&cell_id) {
                return response_failure(
                    None,
                    "execute_python_cell",
                    "cellId is already running",
                    None,
                );
            }
            cells.insert(cell_id.clone(), signal.clone());
        }
        let result = engine
            .execute_user_python_cell(code, Some(signal.clone()))
            .await;
        self.user_python_cells
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&cell_id);
        match result {
            Ok(mut details) => {
                if let Some(object) = details.as_object_mut() {
                    object.insert("cellId".to_string(), json!(cell_id));
                }
                response_success(None, "execute_python_cell", Some(details))
            }
            Err(_) if signal.is_aborted() => response_success(
                None,
                "execute_python_cell",
                Some(json!({
                    "status": "aborted",
                    "kernelRestarted": false,
                    "cellId": cell_id,
                })),
            ),
            Err(error) => response_failure(None, "execute_python_cell", &error.to_string(), None),
        }
    }

    /// `stop_python_cell { cellId }`: cancel the in-flight user cell with
    /// that id. `stopped: false` when no such cell is running (already
    /// settled or never started).
    pub(crate) fn handle_stop_python_cell(&self, payload: &Value) -> DaemonResponse {
        if let Err(response) = self.require_created("stop_python_cell") {
            return response;
        }
        let Some(cell_id) = payload
            .get("cellId")
            .and_then(Value::as_str)
            .filter(|cell_id| !cell_id.trim().is_empty())
        else {
            return response_failure(
                None,
                "stop_python_cell",
                "stop_python_cell requires a cellId string",
                None,
            );
        };
        let signal = self
            .user_python_cells
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(cell_id);
        let stopped = match &signal {
            Some(signal) => {
                signal.abort();
                true
            }
            None => false,
        };
        response_success(
            None,
            "stop_python_cell",
            Some(json!({ "cellId": cell_id, "stopped": stopped })),
        )
    }

    /// `list_python_names {}`: live user-defined names in the session's
    /// kernel namespace without booting an idle kernel.
    pub(crate) async fn handle_list_python_names(&self, _payload: &Value) -> DaemonResponse {
        if let Err(response) = self.require_created("list_python_names") {
            return response;
        }
        let Some(engine) = self.agent_engine.as_ref() else {
            return response_success(
                None,
                "list_python_names",
                Some(json!({ "running": false, "names": [] })),
            );
        };
        match engine.list_python_namespace_names().await {
            Ok(Some(names)) => response_success(
                None,
                "list_python_names",
                Some(json!({ "running": true, "names": names })),
            ),
            Ok(None) => response_success(
                None,
                "list_python_names",
                Some(json!({ "running": false, "names": [] })),
            ),
            Err(error) => response_failure(None, "list_python_names", &error.to_string(), None),
        }
    }
}
