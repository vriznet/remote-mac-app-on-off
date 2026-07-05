use chrono::Utc;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    sync::Mutex,
    time::Duration,
};
use tauri::Manager;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ConnectionStatus {
    Unknown,
    Online,
    Offline,
    AuthFailed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AppStatus {
    Unknown,
    Running,
    NotRunning,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegisteredMac {
    id: String,
    name: String,
    host: String,
    port: u16,
    token: String,
    status: ConnectionStatus,
    last_checked_at: Option<String>,
    last_message: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MacDraft {
    id: Option<String>,
    name: String,
    host: String,
    port: u16,
    token: String,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
struct AgentHealth {
    ok: bool,
    name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CommandResult {
    ok: bool,
    message: String,
    app: Option<ManagedApp>,
}

#[derive(Default)]
struct RemoteStore {
    macs: Vec<RegisteredMac>,
}

struct AppState {
    store_path: PathBuf,
    store: Mutex<RemoteStore>,
    client: reqwest::Client,
}

fn data_path(app: &tauri::App) -> PathBuf {
    let base = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("remote-mac-remote"));
    let _ = fs::create_dir_all(&base);
    base.join("registered-macs.json")
}

fn load_store(path: &PathBuf) -> RemoteStore {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<RegisteredMac>>(&raw).ok())
        .map(|mut macs| {
            for mac in macs.iter_mut() {
                mac.host = normalize_host(&mac.host);
            }
            RemoteStore { macs }
        })
        .unwrap_or_default()
}

fn persist(path: &PathBuf, store: &RemoteStore) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(&store.macs).map_err(|error| error.to_string())?;
    fs::write(path, raw).map_err(|error| error.to_string())
}

fn normalize_host(host: &str) -> String {
    host.trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/')
        .split('/')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn base_url(mac: &RegisteredMac) -> String {
    format!("http://{}:{}", normalize_host(&mac.host), mac.port)
}

fn normalize_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "연결 시간이 초과되었습니다. 같은 Wi-Fi, Mac Agent 실행 상태, 방화벽 설정을 확인하세요.".to_string()
    } else if error.is_connect() {
        "Mac Agent에 연결할 수 없습니다. 주소, 포트, 같은 로컬 네트워크 여부를 확인하세요.".to_string()
    } else {
        error.to_string()
    }
}

async fn authed_get<T: for<'de> Deserialize<'de>>(client: &reqwest::Client, mac: &RegisteredMac, path: &str) -> Result<T, String> {
    let response = client
        .get(format!("{}{}", base_url(mac), path))
        .bearer_auth(&mac.token)
        .send()
        .await
        .map_err(normalize_error)?;

    if response.status() == StatusCode::UNAUTHORIZED {
        return Err("인증에 실패했습니다. Mac Agent의 연결 토큰을 다시 확인하세요.".to_string());
    }
    if !response.status().is_success() {
        return Err(format!("Agent 응답 오류: {}", response.status()));
    }
    response.json::<T>().await.map_err(|error| error.to_string())
}

fn find_mac(state: &AppState, id: &str) -> Result<RegisteredMac, String> {
    let store = state.store.lock().map_err(|_| "저장소 잠금 실패".to_string())?;
    store
        .macs
        .iter()
        .find(|mac| mac.id == id)
        .cloned()
        .ok_or_else(|| "등록된 Mac을 찾을 수 없습니다.".to_string())
}

fn update_mac_status(
    state: &AppState,
    id: &str,
    status: ConnectionStatus,
    message: String,
) -> Result<(), String> {
    let mut store = state.store.lock().map_err(|_| "저장소 잠금 실패".to_string())?;
    if let Some(existing) = store.macs.iter_mut().find(|item| item.id == id) {
        existing.host = normalize_host(&existing.host);
        existing.status = status;
        existing.last_checked_at = Some(Utc::now().to_rfc3339());
        existing.last_message = Some(message);
    }
    persist(&state.store_path, &store)
}

#[tauri::command]
fn list_macs(state: tauri::State<AppState>) -> Result<Vec<RegisteredMac>, String> {
    let store = state.store.lock().map_err(|_| "저장소 잠금 실패".to_string())?;
    Ok(store.macs.clone())
}

#[tauri::command]
fn save_mac(mac: MacDraft, state: tauri::State<AppState>) -> Result<RegisteredMac, String> {
    let host = normalize_host(&mac.host);
    if mac.name.trim().is_empty() || host.is_empty() || mac.token.trim().is_empty() {
        return Err("이름, 주소, 연결 토큰을 모두 입력하세요.".to_string());
    }

    let saved = RegisteredMac {
        id: mac.id.unwrap_or_else(|| Uuid::new_v4().to_string()),
        name: mac.name.trim().to_string(),
        host,
        port: mac.port,
        token: mac.token.trim().to_string(),
        status: ConnectionStatus::Unknown,
        last_checked_at: None,
        last_message: None,
    };

    let mut store = state.store.lock().map_err(|_| "저장소 잠금 실패".to_string())?;
    if let Some(existing) = store.macs.iter_mut().find(|item| item.id == saved.id) {
        *existing = saved.clone();
    } else {
        store.macs.push(saved.clone());
    }
    persist(&state.store_path, &store)?;
    Ok(saved)
}

#[tauri::command]
fn delete_mac(id: String, state: tauri::State<AppState>) -> Result<(), String> {
    let mut store = state.store.lock().map_err(|_| "저장소 잠금 실패".to_string())?;
    store.macs.retain(|mac| mac.id != id);
    persist(&state.store_path, &store)
}

#[tauri::command]
async fn test_connection(id: String, state: tauri::State<'_, AppState>) -> Result<RegisteredMac, String> {
    let mut mac = find_mac(&state, &id)?;
    let result = authed_get::<AgentHealth>(&state.client, &mac, "/health").await;

    mac.last_checked_at = Some(Utc::now().to_rfc3339());
    match result {
        Ok(health) if health.ok => {
            mac.status = ConnectionStatus::Online;
            mac.last_message = Some(format!("{} Agent online", health.name));
        }
        Err(message) if message.contains("인증") => {
            mac.status = ConnectionStatus::AuthFailed;
            mac.last_message = Some(message);
        }
        Err(message) => {
            mac.status = ConnectionStatus::Offline;
            mac.last_message = Some(message);
        }
        _ => {
            mac.status = ConnectionStatus::Offline;
            mac.last_message = Some("Agent가 정상 응답을 보내지 않았습니다.".to_string());
        }
    }

    let mut store = state.store.lock().map_err(|_| "저장소 잠금 실패".to_string())?;
    if let Some(existing) = store.macs.iter_mut().find(|item| item.id == id) {
        *existing = mac.clone();
    }
    persist(&state.store_path, &store)?;
    Ok(mac)
}

#[tauri::command]
async fn fetch_apps(id: String, state: tauri::State<'_, AppState>) -> Result<Vec<ManagedApp>, String> {
    let mac = find_mac(&state, &id)?;
    match authed_get::<Vec<ManagedApp>>(&state.client, &mac, "/apps").await {
        Ok(apps) => {
            let _ = update_mac_status(&state, &id, ConnectionStatus::Online, "Mac Agent online".to_string());
            Ok(apps)
        }
        Err(message) => {
            let status = if message.contains("인증") {
                ConnectionStatus::AuthFailed
            } else {
                ConnectionStatus::Offline
            };
            let _ = update_mac_status(&state, &id, status, message.clone());
            Err(message)
        }
    }
}

#[tauri::command]
async fn send_command(
    id: String,
    app_id: String,
    action: String,
    state: tauri::State<'_, AppState>,
) -> Result<CommandResult, String> {
    let mac = find_mac(&state, &id)?;
    let response = state
        .client
        .post(format!("{}/apps/{}/command", base_url(&mac), app_id))
        .bearer_auth(&mac.token)
        .json(&serde_json::json!({ "action": action }))
        .send()
        .await
        .map_err(normalize_error)?;

    if response.status() == StatusCode::UNAUTHORIZED {
        let message = "인증에 실패했습니다. Mac Agent의 연결 토큰을 다시 확인하세요.".to_string();
        let _ = update_mac_status(&state, &id, ConnectionStatus::AuthFailed, message.clone());
        return Err(message);
    }
    if !response.status().is_success() {
        let message = format!("Agent 명령 오류: {}", response.status());
        let _ = update_mac_status(&state, &id, ConnectionStatus::Offline, message.clone());
        return Err(message);
    }
    let result = response.json::<CommandResult>().await.map_err(|error| error.to_string())?;
    let _ = update_mac_status(&state, &id, ConnectionStatus::Online, "Mac Agent online".to_string());
    Ok(result)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let store_path = data_path(app);
            let store = load_store(&store_path);
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(6))
                .build()
                .map_err(|error| error.to_string())?;
            app.manage(AppState {
                store_path,
                store: Mutex::new(store),
                client,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_macs,
            save_mac,
            delete_mac,
            test_connection,
            fetch_apps,
            send_command
        ])
        .run(tauri::generate_context!())
        .expect("error while running remote app");
}
