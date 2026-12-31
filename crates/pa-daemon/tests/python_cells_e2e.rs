// @fork-change: web-protocol | ADD | symbols=python_cells_e2e | why=End-to-end coverage for direct user Python cells, variable listing, rich displays, and cancellation | ref=base:ed568f8de
//! End-to-end verifier for the direct user Python cell commands
//! (`execute_python_cell` / `stop_python_cell` / `list_python_names`): one
//! live session kernel executes user code, lists namespace variables, passes
//! arbitrary `emit()` MIME payloads through, and cancels a sleeping cell
//! without losing kernel state.
#![cfg(unix)]

#[path = "support/daemon_socket.rs"]
mod daemon_socket;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

fn kernel_python() -> Option<PathBuf> {
    let candidate = PathBuf::from(std::env::var("HOME").map_or_else(
        |_| "/home/ubuntu/.prime/agent/kernel-venv/bin/python".to_string(),
        |home| format!("{home}/.prime/agent/kernel-venv/bin/python"),
    ));
    if candidate.exists() {
        return Some(candidate);
    }
    eprintln!(
        "kernel python {} not found; skipping live kernel test",
        candidate.display()
    );
    None
}

fn faux_script(dir: &Path) -> PathBuf {
    let path = dir.join("faux-script.json");
    std::fs::write(
        &path,
        json!({
            "engine": "faux",
            "modelId": "faux-1",
            "modelName": "Faux Model",
            "reasoning": false,
            "contextWindow": 128_000,
            "tokensPerSecond": 30,
            "responses": [
                {"content": [{"type": "text", "text": "done"}]}
            ]
        })
        .to_string(),
    )
    .expect("write faux script");
    path
}

struct Supervisor {
    child: Child,
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[allow(clippy::zombie_processes)]
fn spawn_supervisor(socket: &Path, agent_dir: &Path, script: &Path) -> Supervisor {
    std::fs::create_dir_all(agent_dir).expect("agent dir");
    let child = Command::new(env!("CARGO_BIN_EXE_pa-daemon"))
        .arg("supervisor")
        .arg("--socket")
        .arg(socket)
        .arg("--agent-dir")
        .arg(agent_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env_remove("PRIME_API_KEY")
        .env_remove("PRIME_AGENT_CODING_AGENT_DIR")
        .env(pa_daemon::worker::WORKER_SCRIPT_ENV, script)
        .env(
            "PRIME_AGENT_KERNEL_PYTHON",
            kernel_python().expect("kernel python"),
        )
        .env(
            pa_daemon::worker::WORKER_SUPERVISOR_LOST_EXIT_MS_ENV,
            "15000",
        )
        .spawn()
        .expect("spawn pa-daemon supervisor");
    daemon_socket::wait_until_listening(socket, Duration::from_secs(10));
    Supervisor { child }
}

struct Client {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
    responses: HashMap<String, Value>,
}

impl Client {
    fn connect(socket: &Path) -> Client {
        let stream = UnixStream::connect(socket).expect("connect");
        let writer = stream.try_clone().expect("clone");
        let mut client = Client {
            reader: BufReader::new(stream),
            writer,
            responses: HashMap::new(),
        };
        let hello = client.read_line();
        assert_eq!(hello["type"], "daemon_hello");
        client
    }

    fn read_line(&mut self) -> Value {
        let deadline = Instant::now() + Duration::from_mins(1);
        self.reader
            .get_mut()
            .set_read_timeout(Some(Duration::from_millis(100)))
            .expect("timeout");
        let mut line = String::new();
        loop {
            match self.reader.read_line(&mut line) {
                Ok(0) => panic!("supervisor closed the connection"),
                Ok(_) if line.trim().is_empty() => line.clear(),
                Ok(_) => return serde_json::from_str(line.trim()).expect("parse line"),
                Err(error) => {
                    assert!(
                        Instant::now() < deadline,
                        "timed out waiting for supervisor line: {error}"
                    );
                }
            }
        }
    }

    fn send_command(&mut self, id: &str, command: &Value) {
        let envelope = json!({
            "type": "command",
            "id": id,
            "protocol": { "name": "prime-agent.daemon", "version": 7 },
            "command": command,
        });
        let mut line = serde_json::to_string(&envelope).expect("serialize");
        line.push('\n');
        self.writer
            .write_all(line.as_bytes())
            .unwrap_or_else(|error| panic!("write command {id}: {error}"));
    }

    fn wait_for_responses(&mut self, ids: &[&str]) -> Vec<Value> {
        let deadline = Instant::now() + Duration::from_mins(2);
        while !ids.iter().all(|id| self.responses.contains_key(*id)) {
            assert!(Instant::now() < deadline, "timed out waiting for {ids:?}");
            let line = self.read_line();
            if let Some(id) = line.get("id").and_then(Value::as_str) {
                if ids.contains(&id) {
                    self.responses.insert(id.to_string(), line);
                }
            }
        }
        ids.iter()
            .map(|id| self.responses.remove(*id).expect("collected response"))
            .collect()
    }

    fn request(&mut self, id: &str, command: &Value) -> Value {
        self.send_command(id, command);
        self.wait_for_responses(&[id]).remove(0)
    }
}

fn wait_for_file(path: &Path, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if path.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    path.exists()
}

#[test]
#[allow(clippy::too_many_lines)]
fn user_python_cells_execute_list_and_stop_in_the_shared_kernel() {
    let Some(_) = kernel_python() else {
        return;
    };
    let dir = tempfile::TempDir::new().expect("temp dir");
    let agent_dir = dir.path().join("agent");
    let session_dir = agent_dir.join("sessions");
    let cwd = dir.path().join("project");
    std::fs::create_dir_all(&session_dir).expect("session dir");
    std::fs::create_dir_all(&cwd).expect("project dir");
    let script = faux_script(dir.path());
    let socket = dir.path().join("python-cells.sock");
    let _supervisor = spawn_supervisor(&socket, &agent_dir, &script);
    let mut client = Client::connect(&socket);
    let created = client.request(
        "c1",
        &json!({
            "type": "create",
            "config": {
                "cwd": cwd.to_string_lossy(),
                "sessionDir": session_dir.to_string_lossy(),
                "model": "faux-1",
            },
        }),
    );
    assert_eq!(created["success"], true, "create failed: {created}");
    let session_id = created["data"]["id"]
        .as_str()
        .or_else(|| created["data"]["sessionId"].as_str())
        .expect("session id")
        .to_string();
    let attached = client.request(
        "a1",
        &json!({ "type": "attach", "activeSessionId": session_id }),
    );
    assert_eq!(attached["success"], true, "attach failed: {attached}");

    // Execute a cell: stdout, trailing expression, file side effect, and
    // arbitrary rich emit() payloads all come back together.
    let ran_first = cwd.join("ran-first");
    let executed = client.request(
        "u1",
        &json!({
            "type": "execute_python_cell",
            "activeSessionId": session_id,
            "cellId": "cell-1",
            "code": "x = 41\nprint('hello')\nfrom rlm.repl import emit\nemit({'text/plain': 'rich-text', 'application/json': {'ok': True}})\nopen('ran-first', 'w').write('1')\nx",
        }),
    );
    assert_eq!(executed["success"], true, "execute failed: {executed}");
    let data = &executed["data"];
    assert_eq!(data["status"], "ok", "unexpected status: {data}");
    assert_eq!(data["cellId"], "cell-1");
    assert!(data["stdout"].as_str().is_some_and(|s| s.contains("hello")));
    assert_eq!(data["result"], "41");
    assert!(ran_first.exists());
    let displays = data["displays"].as_array().expect("displays array");
    assert!(
        displays
            .iter()
            .any(|entry| entry["mime"] == "text/plain" && entry["data"] == "rich-text"),
        "missed text/plain display: {displays:?}"
    );
    assert!(
        displays
            .iter()
            .any(|entry| entry["mime"] == "application/json" && entry["data"]["ok"] == true),
        "missed application/json display: {displays:?}"
    );

    // Variable browser sees the live namespace without re-running code.
    let names = client.request(
        "n1",
        &json!({ "type": "list_python_names", "activeSessionId": session_id }),
    );
    assert_eq!(names["success"], true, "list names failed: {names}");
    assert_eq!(names["data"]["running"], true);
    assert!(
        names["data"]["names"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| row == "x")),
        "x missing from names: {names}"
    );

    // A sleeping cell can be cancelled through stop_python_cell; the kernel
    // keeps its state for the next cell.
    let stop_started = cwd.join("stop-started");
    let stop_finished = cwd.join("stop-finished");
    client.send_command(
        "u2",
        &json!({
            "type": "execute_python_cell",
            "activeSessionId": session_id,
            "cellId": "cell-2",
            "code": "import time\nopen('stop-started', 'w').write('1')\ntime.sleep(300)\nopen('stop-finished', 'w').write('1')",
        }),
    );
    assert!(
        wait_for_file(&stop_started, Duration::from_secs(60)),
        "the sleeping cell never started"
    );
    client.send_command(
        "s1",
        &json!({
            "type": "stop_python_cell",
            "activeSessionId": session_id,
            "cellId": "cell-2",
        }),
    );
    let mut both = client.wait_for_responses(&["u2", "s1"]);
    let stop_response = both.pop().expect("stop response");
    let execute_response = both.pop().expect("execute response");
    assert_eq!(
        stop_response["success"], true,
        "stop failed: {stop_response}"
    );
    assert_eq!(stop_response["data"]["stopped"], true);
    assert_eq!(
        execute_response["success"], true,
        "execute should settle aborted: {execute_response}"
    );
    assert_eq!(execute_response["data"]["status"], "aborted");
    assert!(!stop_finished.exists(), "the stopped cell must not finish");

    let after_stop = client.request(
        "u3",
        &json!({
            "type": "execute_python_cell",
            "activeSessionId": session_id,
            "cellId": "cell-3",
            "code": "x",
        }),
    );
    assert_eq!(
        after_stop["success"], true,
        "post-stop cell failed: {after_stop}"
    );
    assert_eq!(after_stop["data"]["status"], "ok");
    assert_eq!(after_stop["data"]["result"], "41");

    let stop_again = client.request(
        "s2",
        &json!({
            "type": "stop_python_cell",
            "activeSessionId": session_id,
            "cellId": "cell-2",
        }),
    );
    assert_eq!(stop_again["success"], true);
    assert_eq!(stop_again["data"]["stopped"], false);
}
