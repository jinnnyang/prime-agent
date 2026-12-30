// @fork-change: web-protocol | ADD | symbols=ProviderAuthHub,LoginFlow,LoginUi | why=Supervisor-side provider auth commands (status, API key, logout, OAuth login bridged to auth_login_event frames) | ref=base:ed568f8de
//! Supervisor-side provider auth (`auth_*`, web-protocol): provider credential
//! rows without secrets, API-key writes, logout, and interactive OAuth logins
//! bridged to `auth_login_event` frames on the connection that started them.
//! Credentials live in the shared agent-dir `auth.json`, so every worker (and
//! the CLI) sees them.

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};

use pa_ai::oauth::{
    login_anthropic, login_github_copilot, login_openai_codex, login_xai, CodexLoginUi,
    OAuthLoginUi, OAuthPrompt, ReqwestCodexHttp, ReqwestProviderHttp, DEFAULT_ORIGINATOR,
    LOGIN_CANCELLED,
};
use pa_core::auth::{
    AuthCredential, AuthStatus, AuthStorage, ANTHROPIC_PROVIDER_ID, GITHUB_COPILOT_PROVIDER_ID,
    OPENAI_CODEX_PROVIDER_ID, XAI_PROVIDER_ID,
};

use crate::protocol::{response_failure, response_line, response_success, DaemonResponse};
use crate::supervisor::{Outbound, Supervisor};

/// The providers whose OAuth login this build carries, with their display names.
const SUBSCRIPTION_PROVIDERS: [(&str, &str); 4] = [
    (ANTHROPIC_PROVIDER_ID, "Anthropic (Claude Pro/Max)"),
    (GITHUB_COPILOT_PROVIDER_ID, "GitHub Copilot"),
    (
        OPENAI_CODEX_PROVIDER_ID,
        "ChatGPT Plus/Pro (Codex Subscription)",
    ),
    (XAI_PROVIDER_ID, "xAI (Grok)"),
];

/// The manual-paste prompt's text (the browser callback still races it).
const MANUAL_CODE_PROMPT: &str =
    "Paste the redirect URL or authorization code, or finish the login in the browser";

/// The supervisor's live provider-auth state: the agent dir, the running login
/// flows by id, and the login-id counter.
pub(crate) struct ProviderAuthHub {
    agent_dir: std::path::PathBuf,
    flows: Mutex<HashMap<String, Arc<LoginFlow>>>,
    next_id: AtomicU64,
}

impl ProviderAuthHub {
    pub(crate) fn new(agent_dir: std::path::PathBuf) -> Self {
        ProviderAuthHub {
            agent_dir,
            flows: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(0),
        }
    }

    /// `auth_providers`: the subscription providers plus every model-catalog
    /// provider, each with its credential status (never a credential value).
    pub(crate) fn providers(&self) -> Value {
        let auth = AuthStorage::create(&self.agent_dir);
        let registry = pa_core::models::ModelRegistry::create(
            AuthStorage::create(&self.agent_dir),
            self.agent_dir.join("models.json"),
        );
        let mut rows: Vec<Value> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for (id, name) in SUBSCRIPTION_PROVIDERS {
            seen.insert(id.to_string());
            let status = auth.get_auth_status(id);
            rows.push(provider_row(id, name, "oauth", &status));
        }
        let mut model_providers: Vec<String> = registry
            .get_all()
            .iter()
            .map(|model| model.provider.clone())
            .collect();
        model_providers.sort();
        model_providers.dedup();
        for id in model_providers {
            if seen.contains(&id) {
                continue;
            }
            let status = auth.get_auth_status(&id);
            rows.push(provider_row(&id, &id, "api_key", &status));
        }
        json!({ "providers": rows })
    }

    /// `auth_set_api_key`: store one provider's API key credential.
    pub(crate) fn set_api_key(&self, provider: &str, api_key: &str) -> Result<Value, String> {
        if provider.is_empty() {
            return Err("provider is required".to_string());
        }
        if api_key.is_empty() {
            return Err("API key cannot be empty".to_string());
        }
        let mut auth = AuthStorage::create(&self.agent_dir);
        auth.set(
            provider,
            AuthCredential::ApiKey {
                key: api_key.to_string(),
                prime_team: None,
            },
        );
        if let Some(error) = auth.drain_errors().pop() {
            return Err(format!("could not save the API key: {error}"));
        }
        Ok(json!({ "provider": provider, "configured": true }))
    }

    /// `auth_logout`: remove one provider's stored credential.
    pub(crate) fn logout(&self, provider: &str) -> Result<Value, String> {
        let mut auth = AuthStorage::create(&self.agent_dir);
        auth.logout(provider);
        if let Some(error) = auth.drain_errors().pop() {
            return Err(format!("could not remove the credential: {error}"));
        }
        let configured = auth.get_auth_status(provider).configured;
        Ok(json!({ "provider": provider, "configured": configured }))
    }

    /// `auth_login_start`: run one provider's OAuth login in the background
    /// and stream its progress to `stream` as `auth_login_event` frames.
    pub(crate) fn start_login(
        self: &Arc<Self>,
        provider: &str,
        stream: &mpsc::Sender<(Vec<Outbound>, bool)>,
    ) -> Result<Value, String> {
        if !SUBSCRIPTION_PROVIDERS.iter().any(|(id, _)| *id == provider) {
            return Err(format!(
                "Provider {provider} does not support an OAuth login"
            ));
        }
        let login_id = format!("login-{}", self.next_id.fetch_add(1, Ordering::SeqCst) + 1);
        let flow = Arc::new(LoginFlow::new());
        self.flows
            .lock()
            .unwrap()
            .insert(login_id.clone(), Arc::clone(&flow));
        let (events, mut event_rx) = mpsc::unbounded_channel::<Value>();
        let ui = LoginUi {
            login_id: login_id.clone(),
            provider: provider.to_string(),
            flow: Arc::clone(&flow),
            events,
        };
        let hub = Arc::clone(self);
        let forward_stream = stream.clone();
        let forward_flow = Arc::clone(&flow);
        let task_login_id = login_id.clone();
        let task_provider = provider.to_string();
        tokio::spawn(async move {
            // One forwarder drains the flow's unbounded event queue into the
            // connection's ordered outbound stream; a closed stream cancels the flow.
            let forwarder = tokio::spawn(async move {
                while let Some(event) = event_rx.recv().await {
                    if forward_stream
                        .send((vec![Outbound::Line(event)], false))
                        .await
                        .is_err()
                    {
                        forward_flow.cancelled.store(true, Ordering::SeqCst);
                        break;
                    }
                }
            });
            let outcome = run_provider_login(&hub.agent_dir, &task_provider, &ui).await;
            let (kind, message) = match outcome {
                LoginOutcome::Complete => ("complete", None),
                LoginOutcome::Cancelled => ("cancelled", None),
                LoginOutcome::Failed(message) => ("error", Some(message)),
            };
            ui.emit(kind, &json!({ "message": message }));
            drop(ui);
            let _ = forwarder.await;
            hub.flows.lock().unwrap().remove(&task_login_id);
        });
        Ok(json!({ "loginId": login_id, "provider": provider }))
    }

    /// `auth_login_submit`: answer the running login's pending prompt or
    /// manual-code input.
    pub(crate) fn submit(&self, login_id: &str, value: &str) -> Result<Value, String> {
        let flow = self.flow(login_id)?;
        let sender = flow
            .pending
            .lock()
            .unwrap()
            .take()
            .ok_or_else(|| format!("Login {login_id} is not waiting for input"))?;
        let delivered = sender.send(Some(value.to_string())).is_ok();
        Ok(json!({ "loginId": login_id, "delivered": delivered }))
    }

    /// `auth_login_cancel`: cancel one running login.
    pub(crate) fn cancel(&self, login_id: &str) -> Result<Value, String> {
        let flow = self.flow(login_id)?;
        flow.cancelled.store(true, Ordering::SeqCst);
        if let Some(sender) = flow.pending.lock().unwrap().take() {
            let _ = sender.send(None);
        }
        Ok(json!({ "loginId": login_id }))
    }

    fn flow(&self, login_id: &str) -> Result<Arc<LoginFlow>, String> {
        self.flows
            .lock()
            .unwrap()
            .get(login_id)
            .cloned()
            .ok_or_else(|| format!("Unknown login: {login_id}"))
    }
}

/// One provider status row: `id`, `name`, `authType`, and the safe `AuthStatus`
/// fields (`configured`, optional `source` and `label`).
fn provider_row(id: &str, name: &str, auth_type: &str, status: &AuthStatus) -> Value {
    let mut row = json!({
        "id": id,
        "name": name,
        "authType": auth_type,
        "configured": status.configured,
    });
    if let Some(source) = status.source {
        row["source"] = json!(source);
    }
    if let Some(label) = &status.label {
        row["label"] = json!(label);
    }
    row
}

#[derive(Default)]
struct LoginFlow {
    cancelled: AtomicBool,
    pending: Mutex<Option<oneshot::Sender<Option<String>>>>,
}

impl LoginFlow {
    fn new() -> Self {
        LoginFlow::default()
    }
}

/// The login's UI surface: each callback turns into an `auth_login_event` frame;
/// a prompt (or manual-code input) waits for `auth_login_submit`.
struct LoginUi {
    login_id: String,
    provider: String,
    flow: Arc<LoginFlow>,
    events: mpsc::UnboundedSender<Value>,
}

impl LoginUi {
    fn emit(&self, kind: &str, extra: &Value) {
        let mut event = json!({
            "type": "auth_login_event",
            "loginId": self.login_id,
            "provider": self.provider,
            "kind": kind,
        });
        if let (Some(object), Some(extra)) = (event.as_object_mut(), extra.as_object()) {
            for (key, value) in extra {
                if !value.is_null() {
                    object.insert(key.clone(), value.clone());
                }
            }
        }
        let _ = self.events.send(event);
    }

    /// Wait for one `auth_login_submit` answer; a newer prompt supersedes an
    /// unanswered older one.
    fn wait_for_input(&self) -> Pin<Box<dyn Future<Output = Option<String>> + Send>> {
        let flow = Arc::clone(&self.flow);
        Box::pin(async move {
            let (sender, receiver) = oneshot::channel();
            {
                let mut pending = flow.pending.lock().unwrap();
                if let Some(previous) = pending.take() {
                    let _ = previous.send(None);
                }
                *pending = Some(sender);
            }
            receiver.await.ok().flatten()
        })
    }
}

impl OAuthLoginUi for LoginUi {
    fn on_auth(&self, url: &str, instructions: Option<&str>) {
        self.emit(
            "auth_url",
            &json!({ "url": url, "instructions": instructions }),
        );
    }

    fn on_prompt(
        &self,
        prompt: &OAuthPrompt,
    ) -> Pin<Box<dyn Future<Output = Option<String>> + Send + '_>> {
        self.emit(
            "prompt",
            &json!({
                "message": prompt.message,
                "placeholder": prompt.placeholder,
                "allowEmpty": prompt.allow_empty,
            }),
        );
        self.wait_for_input()
    }

    fn on_progress(&self, message: &str) {
        self.emit("progress", &json!({ "message": message }));
    }

    fn on_manual_code_input(
        &self,
    ) -> Option<Pin<Box<dyn Future<Output = Option<String>> + Send + '_>>> {
        self.emit(
            "prompt",
            &json!({ "message": MANUAL_CODE_PROMPT, "allowEmpty": false }),
        );
        Some(self.wait_for_input())
    }

    fn is_cancelled(&self) -> bool {
        self.flow.cancelled.load(Ordering::SeqCst)
    }
}

impl CodexLoginUi for LoginUi {
    fn on_auth(&self, url: &str, instructions: &str) {
        self.emit(
            "auth_url",
            &json!({ "url": url, "instructions": instructions }),
        );
    }

    fn on_manual_code_input(&self) -> Option<Pin<Box<dyn Future<Output = Option<String>> + Send>>> {
        self.emit(
            "prompt",
            &json!({ "message": MANUAL_CODE_PROMPT, "allowEmpty": false }),
        );
        Some(self.wait_for_input())
    }

    fn on_prompt(&self, message: &str) -> Pin<Box<dyn Future<Output = Option<String>> + Send>> {
        self.emit(
            "prompt",
            &json!({ "message": message, "allowEmpty": false }),
        );
        self.wait_for_input()
    }

    fn is_cancelled(&self) -> bool {
        self.flow.cancelled.load(Ordering::SeqCst)
    }
}

enum LoginOutcome {
    Complete,
    Cancelled,
    Failed(String),
}

/// Run one provider's OAuth flow and store its credential on success.
async fn run_provider_login(agent_dir: &Path, provider: &str, ui: &LoginUi) -> LoginOutcome {
    let result: Result<AuthCredential, String> = match provider {
        ANTHROPIC_PROVIDER_ID => {
            login_anthropic(&ReqwestProviderHttp::new(), ui)
                .await
                .map(|credentials| AuthCredential::Oauth {
                    access: credentials.access,
                    refresh: Some(credentials.refresh),
                    expires: credentials.expires,
                    account_id: None,
                    enterprise_url: None,
                    endpoint: None,
                    token_endpoint: None,
                    client_id: None,
                    resource: None,
                    issuer: None,
                    audience_mode: None,
                })
        }
        GITHUB_COPILOT_PROVIDER_ID => login_github_copilot(&ReqwestProviderHttp::new(), ui)
            .await
            .map(|credentials| AuthCredential::Oauth {
                access: credentials.access,
                refresh: Some(credentials.refresh),
                expires: credentials.expires,
                account_id: None,
                enterprise_url: credentials.enterprise_url,
                endpoint: None,
                token_endpoint: None,
                client_id: None,
                resource: None,
                issuer: None,
                audience_mode: None,
            }),
        OPENAI_CODEX_PROVIDER_ID => {
            login_openai_codex(&ReqwestCodexHttp::new(), ui, DEFAULT_ORIGINATOR)
                .await
                .map(|credentials| AuthCredential::Oauth {
                    access: credentials.access,
                    refresh: Some(credentials.refresh),
                    expires: credentials.expires,
                    account_id: Some(credentials.account_id),
                    enterprise_url: None,
                    endpoint: None,
                    token_endpoint: None,
                    client_id: None,
                    resource: None,
                    issuer: None,
                    audience_mode: None,
                })
        }
        XAI_PROVIDER_ID => login_xai(&ReqwestProviderHttp::new(), ui)
            .await
            .map(|credentials| AuthCredential::Oauth {
                access: credentials.access,
                refresh: Some(credentials.refresh),
                expires: credentials.expires,
                account_id: None,
                enterprise_url: None,
                endpoint: None,
                token_endpoint: None,
                client_id: None,
                resource: None,
                issuer: None,
                audience_mode: None,
            }),
        other => Err(format!("Provider {other} does not support an OAuth login")),
    };
    let credential = match result {
        Ok(credential) => credential,
        // Every subscription flow reports cancellation with the same message.
        Err(message) if message == LOGIN_CANCELLED => return LoginOutcome::Cancelled,
        Err(message) => return LoginOutcome::Failed(message),
    };
    if OAuthLoginUi::is_cancelled(ui) {
        return LoginOutcome::Cancelled;
    }
    let mut auth = AuthStorage::create(agent_dir);
    auth.set(provider, credential);
    if let Some(error) = auth.drain_errors().pop() {
        return LoginOutcome::Failed(format!("could not save the login: {error}"));
    }
    LoginOutcome::Complete
}

impl Supervisor {
    pub(crate) async fn handle_auth_providers(
        &self,
        command_id: &str,
        type_name: &str,
    ) -> DaemonResponse {
        let hub = Arc::clone(&self.provider_auth);
        match tokio::task::spawn_blocking(move || hub.providers()).await {
            Ok(data) => response_success(Some(command_id), type_name, Some(data)),
            Err(error) => response_failure(Some(command_id), type_name, &error.to_string(), None),
        }
    }

    pub(crate) async fn handle_auth_set_api_key(
        &self,
        command_id: &str,
        type_name: &str,
        provider: &str,
        api_key: &str,
    ) -> DaemonResponse {
        let hub = Arc::clone(&self.provider_auth);
        let provider = provider.to_string();
        let api_key = api_key.to_string();
        match tokio::task::spawn_blocking(move || hub.set_api_key(&provider, &api_key)).await {
            Ok(Ok(data)) => response_success(Some(command_id), type_name, Some(data)),
            Ok(Err(message)) => response_failure(Some(command_id), type_name, &message, None),
            Err(error) => response_failure(Some(command_id), type_name, &error.to_string(), None),
        }
    }

    pub(crate) async fn handle_auth_logout(
        &self,
        command_id: &str,
        type_name: &str,
        provider: &str,
    ) -> DaemonResponse {
        let hub = Arc::clone(&self.provider_auth);
        let provider = provider.to_string();
        match tokio::task::spawn_blocking(move || hub.logout(&provider)).await {
            Ok(Ok(data)) => response_success(Some(command_id), type_name, Some(data)),
            Ok(Err(message)) => response_failure(Some(command_id), type_name, &message, None),
            Err(error) => response_failure(Some(command_id), type_name, &error.to_string(), None),
        }
    }
}

/// The response line for an `auth_login_submit` / `auth_login_cancel` answer.
pub(crate) fn login_command_response(
    command_id: &str,
    type_name: &str,
    result: Result<Value, String>,
) -> Value {
    match result {
        Ok(data) => response_line(&response_success(Some(command_id), type_name, Some(data))),
        Err(message) => response_line(&response_failure(
            Some(command_id),
            type_name,
            &message,
            None,
        )),
    }
}

// @fork-change: web-protocol | ADD | symbols=provider_auth::tests | why=Cover the provider-auth hub: status rows, API key writes, login bridging, supervisor handlers | ref=base:ed568f8de
#[cfg(test)]
mod tests {
    use super::*;
    use crate::supervisor::SupervisorOptions;

    fn temp_agent_dir() -> tempfile::TempDir {
        let dir = crate::test_support::restricted_temp_dir();
        std::fs::create_dir_all(dir.path().join("agent")).unwrap();
        dir
    }

    #[test]
    fn providers_lists_subscription_rows_without_secrets() {
        let dir = temp_agent_dir();
        let hub = ProviderAuthHub::new(dir.path().join("agent"));
        let data = hub.providers();
        let providers = data["providers"].as_array().expect("providers array");
        assert!(providers
            .iter()
            .any(|row| row["id"] == "anthropic" && row["authType"] == "oauth"));
        assert!(providers
            .iter()
            .any(|row| row["id"] == "openai-codex" && row["authType"] == "oauth"));
        for row in providers {
            assert!(row["configured"].is_boolean(), "{row}");
            assert!(row.get("key").is_none(), "{row}");
            assert!(row.get("access").is_none(), "{row}");
        }
    }

    #[test]
    fn set_api_key_and_logout_round_trip() {
        let dir = temp_agent_dir();
        let agent_dir = dir.path().join("agent");
        let hub = ProviderAuthHub::new(agent_dir.clone());
        let saved = hub
            .set_api_key("custom-provider", "sk-test")
            .expect("saved");
        assert_eq!(saved["configured"], json!(true));
        assert!(AuthStorage::create(&agent_dir).has("custom-provider"));
        let cleared = hub.logout("custom-provider").expect("logged out");
        assert_eq!(cleared["configured"], json!(false));
        assert!(!AuthStorage::create(&agent_dir).has("custom-provider"));
        assert!(hub.set_api_key("custom-provider", "").is_err());
    }

    #[test]
    fn unknown_login_ids_fail() {
        let dir = temp_agent_dir();
        let hub = ProviderAuthHub::new(dir.path().join("agent"));
        assert!(hub.submit("login-404", "x").is_err());
        assert!(hub.cancel("login-404").is_err());
    }

    #[test]
    fn start_login_rejects_api_key_providers() {
        let dir = temp_agent_dir();
        let hub = Arc::new(ProviderAuthHub::new(dir.path().join("agent")));
        let (tx, _rx) = mpsc::channel(1);
        let error = hub.start_login("openai", &tx).unwrap_err();
        assert!(error.contains("does not support an OAuth login"), "{error}");
    }

    #[tokio::test]
    async fn login_prompt_event_waits_for_a_submit_answer() {
        let dir = temp_agent_dir();
        let hub = ProviderAuthHub::new(dir.path().join("agent"));
        let flow = Arc::new(LoginFlow::new());
        hub.flows
            .lock()
            .unwrap()
            .insert("login-1".to_string(), Arc::clone(&flow));
        let (events, mut rx) = mpsc::unbounded_channel();
        let ui = LoginUi {
            login_id: "login-1".to_string(),
            provider: "anthropic".to_string(),
            flow: Arc::clone(&flow),
            events,
        };
        // The prompt event is emitted as the prompt future is handed out.
        let _prompt = OAuthLoginUi::on_prompt(
            &ui,
            &OAuthPrompt {
                message: "Paste the code".to_string(),
                placeholder: None,
                allow_empty: false,
            },
        );
        let event = rx.try_recv().expect("prompt event");
        assert_eq!(event["type"], "auth_login_event");
        assert_eq!(event["kind"], "prompt");
        assert_eq!(event["message"], "Paste the code");
        assert!(event.get("placeholder").is_none());

        let waiter = tokio::spawn(ui.wait_for_input());
        for _ in 0..100 {
            if flow.pending.lock().unwrap().is_some() {
                break;
            }
            tokio::task::yield_now().await;
        }
        let receipt = hub.submit("login-1", "the-code").expect("submit");
        assert_eq!(receipt["delivered"], json!(true));
        assert_eq!(waiter.await.unwrap(), Some("the-code".to_string()));
    }

    #[tokio::test]
    async fn cancelling_a_login_resolves_its_pending_prompt_with_none() {
        let dir = temp_agent_dir();
        let hub = ProviderAuthHub::new(dir.path().join("agent"));
        let flow = Arc::new(LoginFlow::new());
        hub.flows
            .lock()
            .unwrap()
            .insert("login-2".to_string(), Arc::clone(&flow));
        let (events, _rx) = mpsc::unbounded_channel();
        let ui = LoginUi {
            login_id: "login-2".to_string(),
            provider: "github-copilot".to_string(),
            flow: Arc::clone(&flow),
            events,
        };
        let waiter = tokio::spawn(ui.wait_for_input());
        for _ in 0..100 {
            if flow.pending.lock().unwrap().is_some() {
                break;
            }
            tokio::task::yield_now().await;
        }
        hub.cancel("login-2").expect("cancel");
        assert_eq!(waiter.await.unwrap(), None);
        assert!(flow.cancelled.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn supervisor_handlers_round_trip_provider_status_and_keys() {
        let dir = temp_agent_dir();
        let agent_dir = dir.path().join("agent");
        let supervisor = Supervisor::new(SupervisorOptions {
            socket_path: dir.path().join("daemon.sock"),
            agent_dir: agent_dir.clone(),
        })
        .expect("supervisor");
        let listed = supervisor
            .handle_auth_providers("cmd-1", "auth_providers")
            .await;
        assert!(listed.success, "providers: {listed:?}");
        let data = listed.data.expect("providers data");
        assert!(data["providers"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty()));

        let saved = supervisor
            .handle_auth_set_api_key("cmd-2", "auth_set_api_key", "openai", "sk-x")
            .await;
        assert!(saved.success, "set key: {saved:?}");
        assert!(AuthStorage::create(&agent_dir).has("openai"));

        let cleared = supervisor
            .handle_auth_logout("cmd-3", "auth_logout", "openai")
            .await;
        assert!(cleared.success, "logout: {cleared:?}");
        assert!(!AuthStorage::create(&agent_dir).has("openai"));
    }
}
