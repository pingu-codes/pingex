use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tauri_specta::Event;

use crate::codex::child::{spawn_child, ChildSink, CodexChild, RequestError};
use crate::codex::compat::{self, Feature};
use crate::codex::events::{
    CodexDisconnected, CodexEvent, CodexNotification, CodexServerRequest, ServerRequest,
};
use crate::codex::journal::TurnJournal;
use crate::codex::wire::WireLog;
use crate::{RuntimeConfig, SharedRuntime};

/// JSON-RPC "method not found", used to refuse server requests this client
/// does not implement.
const METHOD_NOT_FOUND: i64 = -32601;

/// A single long-lived `codex app-server` process shared by all commands.
/// Responses are matched to callers by request id; notifications and
/// server-initiated requests (approvals) are forwarded to the frontend as
/// Tauri events.
pub(crate) struct CodexSession {
    runtime: SharedRuntime,
    /// Canonical home this session belongs to; stamped onto every event so a
    /// window bound to another home can drop it.
    home_key: String,
    inner: tokio::sync::Mutex<Option<MainSession>>,
    /// Opt-in record of the traffic below, shared with every spawned child so
    /// switching homes does not lose the switch.
    wire: Arc<WireLog>,
}

/// The live child plus the state that only the main session keeps.
struct MainSession {
    child: Arc<CodexChild>,
    sink: Arc<MainSessionSink>,
    /// The file the child was spawned from, past symlinks. A package-manager
    /// upgrade deletes it while the child keeps running, and the child then
    /// fails to spawn its own helpers (the code-mode host), so its tools break
    /// with nothing shown in the thread. `None` when it could not be located.
    installed: Option<PathBuf>,
    /// When [`Self::installed`] was last looked at; the look is throttled to
    /// [`INSTALL_CHECK_EVERY`].
    install_checked_at: Instant,
    /// Whether the threads that had a turn running when the install went have
    /// been told why their tools may fail. Once per child.
    install_gone_warned: bool,
}

/// How often a request may stat the child's install.
const INSTALL_CHECK_EVERY: Duration = Duration::from_secs(5);

/// What to do with a live child whose install may have gone.
#[derive(Debug, PartialEq, Eq)]
enum InstallAction {
    Keep,
    /// Turns are running on it: say why tools may fail and keep it until they
    /// end, rather than kill their work.
    Warn,
    /// Nothing is running on it: replace it with one from the new install.
    Restart,
}

fn install_action(gone: bool, turns_running: bool, warned: bool) -> InstallAction {
    match (gone, turns_running, warned) {
        (false, _, _) => InstallAction::Keep,
        (true, false, _) => InstallAction::Restart,
        (true, true, false) => InstallAction::Warn,
        (true, true, true) => InstallAction::Keep,
    }
}

const INSTALL_GONE_WARNING: &str = "Codex was updated while this turn was running, so its tools \
    may fail. Pingex restarts Codex when the turn ends.";

impl MainSession {
    /// Look at the install if it is due, act on a warning here, and report
    /// whether the caller should replace the child.
    fn must_restart_for_install(&mut self) -> bool {
        let Some(installed) = &self.installed else {
            return false;
        };
        if self.install_checked_at.elapsed() < INSTALL_CHECK_EVERY {
            return false;
        }
        self.install_checked_at = Instant::now();
        let gone = crate::codex::binary::install_is_gone(installed);
        let running = if gone {
            self.sink.journal.open_threads()
        } else {
            Vec::new()
        };
        match install_action(gone, !running.is_empty(), self.install_gone_warned) {
            InstallAction::Keep => false,
            InstallAction::Restart => true,
            InstallAction::Warn => {
                self.install_gone_warned = true;
                for thread_id in running {
                    self.sink.emit(
                        "warning",
                        &json!({"threadId": thread_id, "message": INSTALL_GONE_WARNING}),
                    );
                }
                false
            }
        }
    }
}

/// What the app does with everything the main app-server child says: journal
/// the work items, cache the settings a thread resolved to, and forward the
/// rest to the frontend.
struct MainSessionSink {
    /// Canonical home of the context this child serves — the `codexHome` tag
    /// on everything emitted, and the key background writes resolve their
    /// database through.
    home_key: String,
    resumed: Mutex<HashMap<String, Value>>,
    /// Why this child refused an optional API, keyed by the feature's method
    /// prefix, once it has. Lives on the sink rather than on [`CodexSession`]
    /// so that replacing the child — a binary override, a home switch, a
    /// crash respawn — forgets it structurally, with no reset code to keep in
    /// step. See [`crate::codex::compat`].
    unsupported: Mutex<HashMap<&'static str, String>>,
    /// Journaling and per-turn stream bookkeeping, shared with every subagent's
    /// sink so both keep the same record of what streamed.
    journal: TurnJournal,
    app: AppHandle,
}

impl MainSessionSink {
    fn new(app: AppHandle, home_key: String) -> Self {
        Self {
            resumed: Mutex::new(HashMap::new()),
            unsupported: Mutex::new(HashMap::new()),
            journal: TurnJournal::new(
                app.clone(),
                home_key.clone(),
                crate::harness::HarnessKind::Codex,
            ),
            home_key,
            app,
        }
    }

    /// Fold the subagent policies a thread just resolved to into the cached
    /// resume response, so the composer can show them without another read.
    fn cache_thread_settings(&self, params: &Value) {
        let (Some(thread_id), Some(settings)) = (
            params.get("threadId").and_then(Value::as_str),
            params.get("threadSettings"),
        ) else {
            return;
        };
        let Ok(mut resumed) = self.resumed.lock() else {
            return;
        };
        let cached = resumed
            .entry(thread_id.to_string())
            .or_insert_with(|| json!({}));
        if !cached.is_object() {
            *cached = json!({});
        }
        if let Some(object) = cached.as_object_mut() {
            for key in ["subagentModelPolicy", "subagentReasoningEffortPolicy"] {
                if let Some(setting) = settings.get(key) {
                    object.insert(key.to_string(), setting.clone());
                }
            }
        }
    }
}

impl MainSessionSink {
    /// Forward a notification to the frontend, tagged with this child's home.
    fn emit(&self, method: &str, params: &Value) {
        let _ = CodexEvent {
            codex_home: self.home_key.clone(),
            event: CodexNotification::decode(method, params),
        }
        .emit(&self.app);
    }

    /// Codex stops waiting on a dynamic tool call when it resolves the
    /// request itself or the turn ends; stop the browser work behind it.
    fn cancel_browser_calls(&self, method: &str, params: &Value) {
        use tauri::Manager;
        let Some(browser) = self
            .app
            .try_state::<crate::browser::commands::BrowserState>()
        else {
            return;
        };
        match method {
            "serverRequest/resolved" => {
                if let Some(request_id) = params["requestId"].as_i64() {
                    browser.cancel_request(request_id);
                }
            }
            "turn/completed" => {
                if let (Some(thread), Some(turn)) =
                    (params["threadId"].as_str(), params["turn"]["id"].as_str())
                {
                    browser.cancel_turn(thread, turn);
                }
            }
            _ => {}
        }
    }
}

impl ChildSink for MainSessionSink {
    fn on_notification(&self, method: &str, params: &Value) {
        crate::util::timing::mark(&format!("notification {method}"));
        self.journal.observe(method, params);
        if method == "thread/settings/updated" {
            self.cache_thread_settings(params);
        }
        self.cancel_browser_calls(method, params);
        let trimmed = crate::codex::journal::trim_live_params(method, params);
        self.emit(method, trimmed.as_ref().unwrap_or(params));
    }

    fn on_server_request(&self, child: &Arc<CodexChild>, id: i64, method: &str, params: &Value) {
        // Requests the app answers on its own, without ever bothering the user.
        // These live in Rust rather than the webview for the same reason the
        // agent tools below do — a reply held by the webview does not survive a
        // reload — and because Codex blocks the turn behind any request it
        // never hears back about, so a method we cannot serve still has to be
        // refused rather than dropped.
        match method {
            "currentTime/read" => {
                let seconds = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|since_epoch| since_epoch.as_secs() as i64)
                    .unwrap_or_default();
                let _ = child.respond(id, json!({"currentTimeAt": seconds}));
                return;
            }
            // Dynamic tools (`pingex_browser`) run in Rust: they can wait on
            // the user for minutes and must survive a webview reload.
            "item/tool/call" => {
                crate::browser::commands::handle_tool_call(&self.app, child, id, params);
                return;
            }
            "attestation/generate" | "account/chatgptAuthTokens/refresh" => {
                let _ = child.respond_error(
                    id,
                    METHOD_NOT_FOUND,
                    &format!("{method} is not supported by this client"),
                );
                return;
            }
            _ => {}
        }
        let mut request = ServerRequest::decode(method, params);
        if let Some(message) = refusal_for(&request) {
            let _ = child.respond_error(id, METHOD_NOT_FOUND, &message);
            return;
        }
        if let ServerRequest::ToolRequestUserInput(question) = &mut request {
            if let (Some(turn_id), Some(item_id)) = (&question.turn_id, &question.item_id) {
                question.after_item_id = self.journal.anchor_and_advance(turn_id, item_id);
            }
        }
        let _ = CodexServerRequest {
            codex_home: self.home_key.clone(),
            request_id: id,
            request,
        }
        .emit(&self.app);
    }

    fn on_closed(&self) {
        // Carries the home so one account's child dying does not tear down a
        // window bound to another account.
        let _ = CodexDisconnected {
            codex_home: self.home_key.clone(),
        }
        .emit(&self.app);
    }
}

/// The message to refuse a server request with, when nothing in this client
/// can answer it. Codex blocks the raising turn until it hears back, so a
/// method we do not serve (or one whose params no longer decode) is refused
/// here instead of being handed to a webview that can only log it.
fn refusal_for(request: &ServerRequest) -> Option<String> {
    match request {
        ServerRequest::Unknown(unknown) => Some(format!(
            "{} is not supported by this client",
            unknown.method
        )),
        _ => None,
    }
}

async fn spawn_session(
    runtime: &RuntimeConfig,
    home_key: String,
    app: AppHandle,
    wire: Arc<WireLog>,
) -> Result<MainSession, String> {
    // Resolve to an absolute path: a Finder-launched bundle has a bare PATH, so
    // spawning bare `codex` would fail even though the CLI is installed; a
    // `wsl.exe` launch has no login PATH at all. Both this and the orphan
    // sweep run `ps`/login shells (through `wsl.exe` on WSL), so they go to
    // a blocking thread rather than stall an async worker.
    let (host, binary) = (runtime.host.clone(), runtime.codex_binary_str());
    let (program, installed) = tauri::async_runtime::spawn_blocking(move || {
        let t = crate::util::timing::phase("spawn.kill_orphaned_app_servers");
        crate::codex::child::kill_orphaned_app_servers(std::slice::from_ref(&host));
        drop(t);
        let _t = crate::util::timing::phase("spawn.resolve_binary");
        let program = host
            .resolve_binary(&binary)
            .ok_or_else(|| crate::codex::binary::missing_message_on(&host, &binary))?;
        let installed = crate::codex::binary::install_location(&host, &program);
        Ok::<_, String>((program, installed))
    })
    .await
    .map_err(|error| format!("Could not start Codex: {error}"))??;
    let sink = Arc::new(MainSessionSink::new(app.clone(), home_key));
    let _t = crate::util::timing::phase("spawn.child + initialize");
    let child = spawn_child(
        &runtime.host,
        &program,
        &runtime.codex_home_str(),
        "pingex",
        app,
        wire,
        sink.clone(),
    )
    .await?;
    Ok(MainSession {
        child,
        sink,
        installed,
        install_checked_at: Instant::now(),
        install_gone_warned: false,
    })
}

/// Send on the live session, and return the response together with the
/// session that answered it. One retry: if writing fails the request never
/// reached Codex, so it is safe to respawn and resend. Failures after a
/// successful write are surfaced as-is because the request may already be
/// executing. Callers keep per-session state (what is resumed) on the
/// returned session, never on whichever is live by the time they look.
async fn served_by<S, SessionFut, SendFut>(
    mut session: impl FnMut() -> SessionFut,
    send: impl Fn(S) -> SendFut,
) -> Result<(Value, S), String>
where
    S: Clone,
    SessionFut: std::future::Future<Output = Result<S, String>>,
    SendFut: std::future::Future<Output = Result<Value, RequestError>>,
{
    for attempt in 0..2 {
        let current = session().await?;
        match send(current.clone()).await {
            Ok(response) => return Ok((response, current)),
            Err(RequestError::NotSent(_)) if attempt == 0 => continue,
            Err(error) => return Err(error.into()),
        }
    }
    unreachable!()
}

impl CodexSession {
    pub(crate) fn new(runtime: SharedRuntime, home_key: String) -> Self {
        Self {
            runtime,
            home_key,
            inner: tokio::sync::Mutex::new(None),
            wire: Arc::new(WireLog::default()),
        }
    }

    /// The wire log shared by every app-server child this session spawns.
    pub(crate) fn wire(&self) -> &Arc<WireLog> {
        &self.wire
    }

    /// Kill the current app-server child (if any) and forget it so the next
    /// request spawns a fresh one — used when the active Codex home changes.
    pub(crate) async fn reset(&self) {
        let mut guard = self.inner.lock().await;
        if let Some(session) = guard.take() {
            session.child.kill();
        }
    }

    /// Kill the app-server child on app exit so it never outlives us holding
    /// the remote-control relay. Sync because Tauri's exit callback is not
    /// async; try_lock keeps it non-blocking on the off chance a request
    /// holds the session lock during shutdown.
    pub(crate) fn kill_child(&self) {
        if let Ok(inner) = self.inner.try_lock() {
            if let Some(session) = inner.as_ref() {
                session.child.kill();
            }
        }
    }

    /// Threads with a turn in flight on the live child. Does not spawn a child:
    /// with none running there is nothing in flight to report.
    pub(crate) async fn active_threads(&self) -> Vec<String> {
        let guard = self.inner.lock().await;
        guard
            .as_ref()
            .filter(|session| session.child.is_alive())
            .map(|session| session.sink.journal.open_threads())
            .unwrap_or_default()
    }

    async fn session(
        &self,
        app: &AppHandle,
    ) -> Result<(Arc<CodexChild>, Arc<MainSessionSink>), String> {
        let mut guard = self.inner.lock().await;
        if let Some(session) = guard.as_mut() {
            if session.child.is_alive() {
                if !session.must_restart_for_install() {
                    return Ok((session.child.clone(), session.sink.clone()));
                }
                // Its install was upgraded away and nothing is running on it.
                // Killing it reaches the frontend as a disconnect, the same
                // path a binary override takes.
                session.child.kill();
            }
        }
        let runtime = self.runtime.read().expect("runtime lock poisoned").clone();
        let session = spawn_session(
            &runtime,
            self.home_key.clone(),
            app.clone(),
            self.wire.clone(),
        )
        .await?;
        let pair = (session.child.clone(), session.sink.clone());
        *guard = Some(session);
        Ok(pair)
    }

    /// Send a prebuilt [`requests::Request`].
    pub(crate) async fn send(
        &self,
        app: &AppHandle,
        request: crate::codex::requests::Request,
    ) -> Result<Value, String> {
        self.request(app, request.method, request.params).await
    }

    pub(crate) async fn request(
        &self,
        app: &AppHandle,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        Ok(self.request_served(app, method, params).await?.0)
    }

    /// [`Self::request`], also naming the session that answered: a respawn
    /// can happen mid-call, and per-session state (what is resumed) belongs
    /// to the child that actually handled the request.
    async fn request_served(
        &self,
        app: &AppHandle,
        method: &str,
        params: Value,
    ) -> Result<(Value, Arc<MainSessionSink>), String> {
        let (response, (_, sink)) = served_by(
            || self.session(app),
            |(child, _): (Arc<CodexChild>, Arc<MainSessionSink>)| {
                let params = params.clone();
                async move { child.try_request(method, params).await }
            },
        )
        .await?;
        Ok((response, sink))
    }

    /// Answer a server-initiated request (e.g. an approval) by id.
    pub(crate) async fn respond(&self, request_id: i64, result: Value) -> Result<(), String> {
        let guard = self.inner.lock().await;
        let session = guard
            .as_ref()
            .filter(|session| session.child.is_alive())
            .ok_or("Codex is not running")?;
        session.child.respond(request_id, result)
    }

    /// Load a thread into the live session with `thread/resume` once per
    /// session lifetime; a respawned session starts with an empty set.
    pub(crate) async fn ensure_resumed(
        &self,
        app: &AppHandle,
        thread_id: &str,
    ) -> Result<Value, String> {
        let (_, sink) = self.session(app).await?;
        {
            let resumed = sink
                .resumed
                .lock()
                .map_err(|_| "Codex resumed lock was poisoned".to_string())?;
            if let Some(response) = resumed.get(thread_id) {
                return Ok(response.clone());
            }
        }
        let request = crate::codex::requests::thread_resume(thread_id);
        // Recorded on the session that served the resume, not whichever one
        // `session()` returns afterwards: a child respawned in between never
        // loaded this thread, and marking it resumed would fail the next turn.
        let (response, sink) = self
            .request_served(app, request.method, request.params)
            .await?;
        sink.resumed
            .lock()
            .map_err(|_| "Codex resumed lock was poisoned".to_string())?
            .insert(thread_id.to_string(), response.clone());
        Ok(response)
    }

    /// Why the live child refuses `feature`, if it has already said so.
    /// `None` means "not yet known to be unsupported" — worth trying.
    pub(crate) async fn unsupported(
        &self,
        app: &AppHandle,
        feature: Feature,
    ) -> Result<Option<String>, String> {
        let (_, sink) = self.session(app).await?;
        let reason = sink
            .unsupported
            .lock()
            .map_err(|_| "Codex feature support lock was poisoned".to_string())?
            .get(feature.method_prefix)
            .cloned();
        Ok(reason)
    }

    /// Remember that the live child lacks `feature`, so later calls can
    /// short-circuit instead of paying a round trip to be refused.
    pub(crate) async fn mark_unsupported(
        &self,
        app: &AppHandle,
        feature: Feature,
        reason: &str,
    ) -> Result<(), String> {
        let (_, sink) = self.session(app).await?;
        sink.unsupported
            .lock()
            .map_err(|_| "Codex feature support lock was poisoned".to_string())?
            .insert(feature.method_prefix, reason.to_string());
        Ok(())
    }

    /// Send a request belonging to an optional `feature`: short-circuit if this
    /// child already refused it, and on a first refusal remember that and
    /// report it under the feature's error prefix. `classify` lets a caller
    /// add feature-specific refusal shapes on top of the generic ones.
    pub(crate) async fn send_gated(
        &self,
        app: &AppHandle,
        feature: Feature,
        request: crate::codex::requests::Request,
        classify: impl Fn(&str) -> Option<String>,
    ) -> Result<Value, String> {
        if let Some(reason) = self.unsupported(app, feature).await? {
            return Err(feature.error(&reason));
        }
        match self.send(app, request).await {
            Ok(response) => Ok(response),
            Err(error) => {
                let reason = compat::method_unsupported(&error, feature.method_prefix)
                    .or_else(|| classify(&error));
                match reason {
                    Some(reason) => {
                        self.mark_unsupported(app, feature, &reason).await?;
                        Err(feature.error(&reason))
                    }
                    None => Err(error),
                }
            }
        }
    }

    /// What the live child said about itself in the `initialize` handshake
    /// (`userAgent`, `platformOs`, …), spawning it if needed.
    pub(crate) async fn server_info(&self, app: &AppHandle) -> Result<Value, String> {
        let (child, _) = self.session(app).await?;
        Ok(child.server_info())
    }

    /// Record that a thread is already live in the session (e.g. one we just
    /// created with `thread/start`).
    pub(crate) async fn mark_resumed(
        &self,
        app: &AppHandle,
        thread_id: &str,
        response: &Value,
    ) -> Result<(), String> {
        let (_, sink) = self.session(app).await?;
        sink.resumed
            .lock()
            .map_err(|_| "Codex resumed lock was poisoned".to_string())?
            .insert(thread_id.to_string(), response.clone());
        Ok(())
    }

    pub(crate) async fn cache_speed_tier(
        &self,
        app: &AppHandle,
        thread_id: &str,
        tier: &str,
    ) -> Result<(), String> {
        let (_, sink) = self.session(app).await?;
        let mut resumed = sink
            .resumed
            .lock()
            .map_err(|_| "Codex resumed lock was poisoned".to_string())?;
        let response = resumed
            .entry(thread_id.to_string())
            .or_insert_with(|| json!({}));
        if !response.is_object() {
            *response = json!({});
        }
        response["serviceTier"] = json!(tier);
        Ok(())
    }

    /// Refresh settings when opening a transcript, including changes made by another client.
    pub(crate) async fn refresh_resumed(
        &self,
        app: &AppHandle,
        thread_id: &str,
    ) -> Result<Value, String> {
        let response = self
            .send(app, crate::codex::requests::thread_resume(thread_id))
            .await?;
        self.mark_resumed(app, thread_id, &response).await?;
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_child_is_replaced_only_once_its_install_is_gone_and_idle() {
        use InstallAction::*;
        assert_eq!(install_action(false, false, false), Keep);
        assert_eq!(install_action(false, true, false), Keep);
        assert_eq!(install_action(true, false, false), Restart);
        assert_eq!(install_action(true, false, true), Restart);
        assert_eq!(install_action(true, true, false), Warn);
        assert_eq!(install_action(true, true, true), Keep);
    }

    #[test]
    fn unknown_server_requests_are_refused_rather_than_forwarded() {
        let unknown = ServerRequest::decode("item/someFutureThing", &json!({"threadId": "t"}));
        assert_eq!(
            refusal_for(&unknown).as_deref(),
            Some("item/someFutureThing is not supported by this client")
        );
        let approval = ServerRequest::decode(
            "item/commandExecution/requestApproval",
            &json!({"threadId": "t", "command": "ls"}),
        );
        assert_eq!(refusal_for(&approval), None);
    }

    /// Sessions are numbered; each call to `session()` is a (re)spawn.
    fn sessions() -> (
        Arc<AtomicUsize>,
        impl FnMut() -> std::future::Ready<Result<usize, String>>,
    ) {
        let spawned = Arc::new(AtomicUsize::new(0));
        let counter = spawned.clone();
        (spawned, move || {
            std::future::ready(Ok(counter.fetch_add(1, Ordering::SeqCst) + 1))
        })
    }

    #[tokio::test]
    async fn the_response_comes_with_the_session_that_answered() {
        let (spawned, session) = sessions();
        // Session 1 dies before the write; the respawned session 2 answers.
        let (response, served) = served_by(session, |current: usize| async move {
            if current == 1 {
                Err(RequestError::NotSent("pipe closed".into()))
            } else {
                Ok(json!({"served": current}))
            }
        })
        .await
        .unwrap();
        assert_eq!(served, 2);
        assert_eq!(response["served"], 2);
        assert_eq!(spawned.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_request_that_may_have_run_is_not_resent() {
        let (spawned, session) = sessions();
        let error = served_by(session, |_: usize| async {
            Err::<Value, _>(RequestError::Failed("lost after write".into()))
        })
        .await
        .unwrap_err();
        assert_eq!(error, "lost after write");
        assert_eq!(spawned.load(Ordering::SeqCst), 1);
    }
}
