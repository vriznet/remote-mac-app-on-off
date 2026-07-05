use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use local_ip_address::local_ip;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    net::SocketAddr,
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::Manager;
use tokio::{net::TcpListener, process::Command, time::sleep};
use uuid::Uuid;

const DEFAULT_PORT: u16 = 47177;
const MAX_LOGS: usize = 80;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AppStatus {
    Unknown,
    Running,
    NotRunning,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManagedApp {
    id: String,
    display_name: String,
    bundle_id: Option<String>,
    app_name: Option<String>,
    enabled: bool,
    status: AppStatus,
    last_command: Option<String>,
    last_command_at: Option<String>,
    last_result: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManagedAppDraft {
    id: Option<String>,
    display_name: String,
    bundle_id: Option<String>,
    app_name: Option<String>,
    enabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommandLog {
    id: String,
    timestamp: String,
    app_id: Option<String>,
    action: Option<String>,
    ok: bool,
    message: String,
    auth_failed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentConfig {
    mac_name: String,
    port: u16,
    token: String,
    apps: Vec<ManagedApp>,
    logs: Vec<CommandLog>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentSnapshot {
    mac_name: String,
    host: String,
    port: u16,
    token: String,
    listening: bool,
    apps: Vec<ManagedApp>,
    logs: Vec<CommandLog>,
}

#[derive(Clone, Debug, Serialize)]
struct AgentHealth {
    ok: bool,
    name: String,
}

#[derive(Clone, Debug, Deserialize)]
struct CommandRequest {
    action: String,
}

#[derive(Clone, Debug, Serialize)]
struct CommandResult {
    ok: bool,
    message: String,
    app: Option<ManagedApp>,
}

struct AgentState {
    config_path: PathBuf,
    config: Mutex<AgentConfig>,
    listening: Mutex<bool>,
}

type SharedState = Arc<AgentState>;

fn default_apps() -> Vec<ManagedApp> {
    [
        ("safari", "Safari", "com.apple.Safari", "Safari"),
        ("notion", "Notion", "notion.id", "Notion"),
        ("vscode", "Visual Studio Code", "com.microsoft.VSCode", "Visual Studio Code"),
        ("claude", "Claude", "com.anthropic.claudefordesktop", "Claude"),
        ("terminal", "Terminal", "com.apple.Terminal", "Terminal"),
    ]
    .into_iter()
    .map(|(id, display_name, bundle_id, app_name)| ManagedApp {
        id: id.to_string(),
        display_name: display_name.to_string(),
        bundle_id: Some(bundle_id.to_string()),
        app_name: Some(app_name.to_string()),
        enabled: true,
        status: AppStatus::Unknown,
        last_command: None,
        last_command_at: None,
        last_result: None,
    })
    .collect()
}

fn mac_name() -> String {
    hostname::get()
        .ok()
        .and_then(|name| name.into_string().ok())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "Mac Agent".to_string())
}

fn data_path(app: &tauri::App) -> PathBuf {
    let base = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("remote-mac-agent"));
    let _ = fs::create_dir_all(&base);
    base.join("agent-config.json")
}

fn load_config(path: &PathBuf) -> AgentConfig {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<AgentConfig>(&raw).ok())
        .unwrap_or_else(|| AgentConfig {
            mac_name: mac_name(),
            port: DEFAULT_PORT,
            token: Uuid::new_v4().to_string(),
            apps: default_apps(),
            logs: Vec::new(),
        })
}

fn persist(state: &AgentState) -> Result<(), String> {
    let config = state.config.lock().map_err(|_| "설정 잠금 실패".to_string())?;
    let raw = serde_json::to_string_pretty(&*config).map_err(|error| error.to_string())?;
    fs::write(&state.config_path, raw).map_err(|error| error.to_string())
}

fn host_ip() -> String {
    local_ip().map(|ip| ip.to_string()).unwrap_or_else(|_| "127.0.0.1".to_string())
}

fn add_log(state: &AgentState, app_id: Option<String>, action: Option<String>, ok: bool, message: String, auth_failed: bool) {
    if let Ok(mut config) = state.config.lock() {
        config.logs.insert(
            0,
            CommandLog {
                id: Uuid::new_v4().to_string(),
                timestamp: Utc::now().to_rfc3339(),
                app_id,
                action,
                ok,
                message,
                auth_failed,
            },
        );
        config.logs.truncate(MAX_LOGS);
    }
    let _ = persist(state);
}

fn is_authorized(headers: &HeaderMap, state: &AgentState) -> bool {
    let expected = state
        .config
        .lock()
        .map(|config| config.token.clone())
        .unwrap_or_default();
    headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .map(|value| value == format!("Bearer {}", expected))
        .unwrap_or(false)
}

fn unauthorized(state: &AgentState) -> (StatusCode, Json<CommandResult>) {
    add_log(
        state,
        None,
        None,
        false,
        "인증되지 않은 요청을 거부했습니다.".to_string(),
        true,
    );
    (
        StatusCode::UNAUTHORIZED,
        Json(CommandResult {
            ok: false,
            message: "인증에 실패했습니다.".to_string(),
            app: None,
        }),
    )
}

async fn run_process(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|error| format!("{} 실행 실패: {}", program, error))?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if stderr.is_empty() {
            format!("{} 종료 코드: {}", program, output.status)
        } else {
            stderr
        })
    }
}

fn app_target(app: &ManagedApp) -> Result<(&str, &str), String> {
    if let Some(bundle_id) = app.bundle_id.as_deref().filter(|value| !value.trim().is_empty()) {
        Ok(("-b", bundle_id))
    } else if let Some(app_name) = app.app_name.as_deref().filter(|value| !value.trim().is_empty()) {
        Ok(("-a", app_name))
    } else {
        Err("앱 이름 또는 bundle identifier가 필요합니다.".to_string())
    }
}

async fn launch_app(app: &ManagedApp) -> Result<String, String> {
    let (flag, value) = app_target(app)?;
    run_process("open", &[flag, value])
        .await
        .map(|_| format!("{} 실행 명령을 보냈습니다.", app.display_name))
}

async fn quit_app(app: &ManagedApp) -> Result<String, String> {
    let name = app
        .app_name
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(app.display_name.as_str());
    let script = format!("tell application {:?} to if it is running then quit", name);
    run_process("osascript", &["-e", &script])
        .await
        .map(|_| format!("{} 종료 명령을 보냈습니다.", app.display_name))
}

async fn refresh_status(app: &ManagedApp) -> AppStatus {
    let name = app
        .app_name
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(app.display_name.as_str());
    let script = format!("application {:?} is running", name);
    match run_process("osascript", &["-e", &script]).await {
        Ok(value) if value == "true" => AppStatus::Running,
        Ok(value) if value == "false" => AppStatus::NotRunning,
        _ => AppStatus::Unknown,
    }
}

async fn execute_command(state: &AgentState, app_id: &str, action: &str) -> CommandResult {
    let app = {
        let config = match state.config.lock() {
            Ok(config) => config,
            Err(_) => {
                return CommandResult { ok: false, message: "설정 잠금 실패".to_string(), app: None };
            }
        };
        match config.apps.iter().find(|app| app.id == app_id && app.enabled).cloned() {
            Some(app) => app,
            None => {
                let message = "등록되어 있지 않거나 비활성화된 앱입니다.".to_string();
                add_log(state, Some(app_id.to_string()), Some(action.to_string()), false, message.clone(), false);
                return CommandResult { ok: false, message, app: None };
            }
        }
    };

    let result = match action {
        "launch" => launch_app(&app).await,
        "quit" => quit_app(&app).await,
        "restart" => {
            let quit_result = quit_app(&app).await;
            sleep(Duration::from_millis(900)).await;
            match launch_app(&app).await {
                Ok(message) => Ok(match quit_result {
                    Ok(quit_message) => format!("{} {}", quit_message, message),
                    Err(quit_error) => format!("종료 확인은 실패했지만 실행을 시도했습니다. {}", quit_error),
                }),
                Err(error) => Err(format!("재실행 중 실행 단계 실패: {}", error)),
            }
        }
        _ => Err("지원하지 않는 명령입니다.".to_string()),
    };

    let ok = result.is_ok();
    let message = result.unwrap_or_else(|error| error);
    let mut updated_app = {
        let mut config = match state.config.lock() {
            Ok(config) => config,
            Err(_) => return CommandResult { ok: false, message: "설정 잠금 실패".to_string(), app: None },
        };
        if let Some(stored) = config.apps.iter_mut().find(|item| item.id == app_id) {
            stored.last_command = Some(action.to_string());
            stored.last_command_at = Some(Utc::now().to_rfc3339());
            stored.last_result = Some(message.clone());
            Some(stored.clone())
        } else {
            None
        }
    };
    if let Some(mut app) = updated_app.clone() {
        app.status = refresh_status(&app).await;
        if let Ok(mut config) = state.config.lock() {
            if let Some(stored) = config.apps.iter_mut().find(|item| item.id == app_id) {
                stored.status = app.status.clone();
                updated_app = Some(stored.clone());
            }
        }
    }
    add_log(state, Some(app_id.to_string()), Some(action.to_string()), ok, message.clone(), false);
    CommandResult { ok, message, app: updated_app }
}

async fn health(headers: HeaderMap, State(state): State<SharedState>) -> impl IntoResponse {
    if !is_authorized(&headers, &state) {
        return unauthorized(&state).into_response();
    }
    let name = state
        .config
        .lock()
        .map(|config| config.mac_name.clone())
        .unwrap_or_else(|_| "Mac Agent".to_string());
    Json(AgentHealth { ok: true, name }).into_response()
}

async fn list_apps(headers: HeaderMap, State(state): State<SharedState>) -> impl IntoResponse {
    if !is_authorized(&headers, &state) {
        return unauthorized(&state).into_response();
    }
    let apps = state
        .config
        .lock()
        .map(|config| config.apps.iter().filter(|app| app.enabled).cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    Json(apps).into_response()
}

async fn command_app(
    headers: HeaderMap,
    State(state): State<SharedState>,
    Path(app_id): Path<String>,
    Json(request): Json<CommandRequest>,
) -> impl IntoResponse {
    if !is_authorized(&headers, &state) {
        return unauthorized(&state).into_response();
    }
    Json(execute_command(&state, &app_id, &request.action).await).into_response()
}

async fn start_server(state: SharedState) {
    let port = state.config.lock().map(|config| config.port).unwrap_or(DEFAULT_PORT);
    let router = Router::new()
        .route("/health", get(health))
        .route("/apps", get(list_apps))
        .route("/apps/:id/command", post(command_app))
        .with_state(state.clone());

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    match TcpListener::bind(addr).await {
        Ok(listener) => {
            if let Ok(mut listening) = state.listening.lock() {
                *listening = true;
            }
            if let Err(error) = axum::serve(listener, router).await {
                add_log(&state, None, None, false, format!("서버 오류: {}", error), false);
            }
        }
        Err(error) => {
            add_log(&state, None, None, false, format!("포트 {} 수신 실패: {}", port, error), false);
        }
    }
}

#[tauri::command]
fn get_snapshot(state: tauri::State<SharedState>) -> Result<AgentSnapshot, String> {
    let config = state.config.lock().map_err(|_| "설정 잠금 실패".to_string())?;
    let listening = state.listening.lock().map(|value| *value).unwrap_or(false);
    Ok(AgentSnapshot {
        mac_name: config.mac_name.clone(),
        host: host_ip(),
        port: config.port,
        token: config.token.clone(),
        listening,
        apps: config.apps.clone(),
        logs: config.logs.clone(),
    })
}

#[tauri::command]
fn regenerate_token(state: tauri::State<SharedState>) -> Result<(), String> {
    {
        let mut config = state.config.lock().map_err(|_| "설정 잠금 실패".to_string())?;
        config.token = Uuid::new_v4().to_string();
    }
    persist(&state)
}

#[tauri::command]
fn save_managed_app(app: ManagedAppDraft, state: tauri::State<SharedState>) -> Result<(), String> {
    if app.display_name.trim().is_empty() {
        return Err("앱 표시 이름을 입력하세요.".to_string());
    }
    if app.bundle_id.as_deref().unwrap_or("").trim().is_empty() && app.app_name.as_deref().unwrap_or("").trim().is_empty() {
        return Err("앱 이름 또는 bundle identifier 중 하나는 필요합니다.".to_string());
    }

    let saved = ManagedApp {
        id: app.id.unwrap_or_else(|| Uuid::new_v4().to_string()),
        display_name: app.display_name.trim().to_string(),
        bundle_id: app.bundle_id.filter(|value| !value.trim().is_empty()).map(|value| value.trim().to_string()),
        app_name: app.app_name.filter(|value| !value.trim().is_empty()).map(|value| value.trim().to_string()),
        enabled: app.enabled,
        status: AppStatus::Unknown,
        last_command: None,
        last_command_at: None,
        last_result: None,
    };

    {
        let mut config = state.config.lock().map_err(|_| "설정 잠금 실패".to_string())?;
        if let Some(existing) = config.apps.iter_mut().find(|item| item.id == saved.id) {
            *existing = saved;
        } else {
            config.apps.push(saved);
        }
    }
    persist(&state)
}

#[tauri::command]
fn delete_managed_app(id: String, state: tauri::State<SharedState>) -> Result<(), String> {
    {
        let mut config = state.config.lock().map_err(|_| "설정 잠금 실패".to_string())?;
        config.apps.retain(|app| app.id != id);
    }
    persist(&state)
}

#[tauri::command]
async fn run_local_command(app_id: String, action: String, state: tauri::State<'_, SharedState>) -> Result<CommandResult, String> {
    Ok(execute_command(&state, &app_id, &action).await)
}

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let config_path = data_path(app);
            let config = load_config(&config_path);
            let state = Arc::new(AgentState {
                config_path,
                config: Mutex::new(config),
                listening: Mutex::new(false),
            });
            app.manage(state.clone());
            tauri::async_runtime::spawn(start_server(state));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            regenerate_token,
            save_managed_app,
            delete_managed_app,
            run_local_command
        ])
        .run(tauri::generate_context!())
        .expect("error while running agent app");
}
