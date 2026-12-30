// @fork-change: web-protocol | ADD | symbols=provider_auth_e2e | why=Wire-shape e2e for the supervisor provider-auth commands over the real socket | ref=base:ed568f8de
//! Supervisor wire-shape e2e for the web-protocol provider-auth commands:
//! credential rows, API-key writes, logout, and the login error paths over
//! the real supervisor socket.
// Stack-resident futures by design on the daemon's hot paths.
#![allow(clippy::large_futures)]
// 64-bit-only targets; narrowing casts sit at bounded OS/protocol boundaries.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
#![cfg(unix)]

#[path = "support/daemon_socket.rs"]
mod daemon_socket;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

struct Daemon {
    child: Child,
    #[allow(dead_code)]
    socket: PathBuf,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// The timeout panic path cannot wait on the child; the test exits and reaps it.
#[allow(clippy::zombie_processes)]
fn spawn_daemon(socket: &Path, agent_dir: &Path) -> Daemon {
    let binary = env!("CARGO_BIN_EXE_pa-daemon");
    let child = Command::new(binary)
        .arg("supervisor")
        .arg("--socket")
        .arg(socket)
        .arg("--agent-dir")
        .arg(agent_dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env(
            pa_daemon::worker::WORKER_SUPERVISOR_LOST_EXIT_MS_ENV,
            "15000",
        )
        .spawn()
        .expect("spawn pa-daemon supervisor");
    daemon_socket::wait_until_listening(socket, Duration::from_secs(10));
    Daemon {
        child,
        socket: socket.to_path_buf(),
    }
}

struct Client {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Client {
    fn connect(socket: &Path) -> (Self, Value) {
        let deadline = Instant::now() + Duration::from_secs(5);
        let stream = loop {
            match UnixStream::connect(socket) {
                Ok(stream) => break stream,
                Err(_) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(error) => panic!("connect supervisor: {error}"),
            }
        };
        let write_stream = stream.try_clone().expect("clone socket");
        let mut client = Client {
            reader: BufReader::new(stream),
            writer: write_stream,
        };
        let hello = client.read_line();
        (client, hello)
    }

    fn send_command(&mut self, id: &str, command: &Value) {
        let mut line = serde_json::to_string(&json!({
            "type": "command",
            "id": id,
            "protocol": { "name": "prime-agent.daemon", "version": 7 },
            "command": command,
        }))
        .expect("serialize command");
        line.push('\n');
        self.writer.write_all(line.as_bytes()).expect("send");
        self.writer.flush().expect("flush");
    }

    fn read_line(&mut self) -> Value {
        let mut line = String::new();
        let deadline = Instant::now() + Duration::from_secs(15);
        self.reader
            .get_mut()
            .set_read_timeout(Some(Duration::from_millis(100)))
            .expect("set timeout");
        loop {
            match self.reader.read_line(&mut line) {
                Ok(0) => panic!("supervisor closed the connection"),
                Ok(_) if line.trim().is_empty() => line.clear(),
                Ok(_) => return serde_json::from_str(line.trim()).expect("parse response line"),
                Err(error) => {
                    assert!(
                        Instant::now() < deadline,
                        "timed out waiting for supervisor line: {error}"
                    );
                }
            }
        }
    }

    fn read_response(&mut self, id: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            assert!(Instant::now() < deadline, "no response for id {id}");
            let line = self.read_line();
            if line.get("id").and_then(Value::as_str) == Some(id) {
                return line;
            }
        }
    }
}

fn read_auth_json(agent_dir: &Path) -> Value {
    let text = std::fs::read_to_string(agent_dir.join("auth.json")).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_else(|_| json!({}))
}

#[test]
fn provider_auth_commands_answer_through_the_supervisor() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    let agent_dir = dir.path().join("agent");
    std::fs::create_dir_all(&agent_dir).expect("agent dir");
    let socket = dir.path().join("daemon.sock");
    let _daemon = spawn_daemon(&socket, &agent_dir);
    let (mut client, hello) = Client::connect(&socket);
    assert_eq!(hello["type"], "daemon_hello");

    client.send_command("a1", &json!({ "type": "auth_providers" }));
    let listed = client.read_response("a1");
    assert_eq!(listed["success"], true, "{listed}");
    let providers = listed["data"]["providers"]
        .as_array()
        .expect("providers array");
    let anthropic = providers
        .iter()
        .find(|row| row["id"] == "anthropic")
        .expect("anthropic row");
    assert_eq!(anthropic["authType"], "oauth");
    assert!(anthropic["configured"].is_boolean(), "{anthropic}");
    assert!(anthropic.get("key").is_none(), "{anthropic}");

    // A provider no environment key names keeps the status assertions honest.
    client.send_command(
        "a2",
        &json!({ "type": "auth_set_api_key", "provider": "custom-provider", "apiKey": "sk-test" }),
    );
    let saved = client.read_response("a2");
    assert_eq!(saved["success"], true, "{saved}");
    assert_eq!(saved["data"]["configured"], true);
    assert_eq!(
        read_auth_json(&agent_dir)["custom-provider"]["key"],
        "sk-test"
    );

    client.send_command(
        "a3",
        &json!({ "type": "auth_logout", "provider": "custom-provider" }),
    );
    let cleared = client.read_response("a3");
    assert_eq!(cleared["success"], true, "{cleared}");
    assert_eq!(cleared["data"]["configured"], false);
    assert!(read_auth_json(&agent_dir).get("custom-provider").is_none());

    client.send_command(
        "a4",
        &json!({ "type": "auth_login_start", "provider": "openai" }),
    );
    let refused = client.read_response("a4");
    assert_eq!(refused["success"], false, "{refused}");
    assert!(refused["error"]
        .as_str()
        .unwrap_or_default()
        .contains("does not support an OAuth login"));

    client.send_command(
        "a5",
        &json!({ "type": "auth_login_submit", "loginId": "login-404", "value": "x" }),
    );
    let missing = client.read_response("a5");
    assert_eq!(missing["success"], false, "{missing}");
    assert!(missing["error"]
        .as_str()
        .unwrap_or_default()
        .contains("Unknown login"));
}

#[test]
fn provider_login_prompts_and_cancels_through_the_supervisor() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    let agent_dir = dir.path().join("agent");
    std::fs::create_dir_all(&agent_dir).expect("agent dir");
    let socket = dir.path().join("daemon.sock");
    let _daemon = spawn_daemon(&socket, &agent_dir);
    let (mut client, _hello) = Client::connect(&socket);

    client.send_command(
        "l1",
        &json!({ "type": "auth_login_start", "provider": "github-copilot" }),
    );
    // The reply precedes the flow's first event on the same connection.
    let started = client.read_response("l1");
    assert_eq!(started["success"], true, "{started}");
    let login_id = started["data"]["loginId"]
        .as_str()
        .expect("loginId")
        .to_string();
    assert_eq!(started["data"]["provider"], "github-copilot");

    let prompt = client.read_line();
    assert_eq!(prompt["type"], "auth_login_event", "{prompt}");
    assert_eq!(prompt["loginId"], login_id.as_str());
    assert_eq!(prompt["provider"], "github-copilot");
    assert_eq!(prompt["kind"], "prompt");
    assert!(
        prompt["message"]
            .as_str()
            .unwrap_or_default()
            .contains("GitHub Enterprise"),
        "{prompt}"
    );

    client.send_command(
        "l2",
        &json!({ "type": "auth_login_cancel", "loginId": login_id }),
    );
    let mut cancel_response = None;
    let mut terminal = None;
    for _ in 0..10 {
        let line = client.read_line();
        if line.get("id").and_then(Value::as_str) == Some("l2") {
            cancel_response = Some(line);
        } else if line["type"] == "auth_login_event" && line["kind"] == "cancelled" {
            terminal = Some(line);
            break;
        }
    }
    let response = cancel_response.expect("cancel response");
    assert_eq!(response["success"], true, "{response}");
    let terminal = terminal.expect("cancelled event");
    assert_eq!(terminal["loginId"], login_id.as_str());
    assert_eq!(terminal["provider"], "github-copilot");
}
