import React, { useEffect, useMemo, useState } from "react";
import ReactDOM from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import {
  Activity,
  CheckCircle2,
  Copy,
  Eye,
  EyeOff,
  ListPlus,
  Power,
  RefreshCw,
  RotateCcw,
  Server,
  Trash2,
} from "lucide-react";
import "./styles.css";

type AppStatus = "unknown" | "running" | "not_running";

type ManagedApp = {
  id: string;
  displayName: string;
  bundleId?: string;
  appName?: string;
  enabled: boolean;
  status: AppStatus;
  lastCommand?: string;
  lastCommandAt?: string;
  lastResult?: string;
};

type CommandLog = {
  id: string;
  timestamp: string;
  appId?: string;
  action?: string;
  ok: boolean;
  message: string;
  authFailed: boolean;
};

type AgentSnapshot = {
  macName: string;
  host: string;
  port: number;
  token: string;
  listening: boolean;
  apps: ManagedApp[];
  logs: CommandLog[];
};

type AppDraft = {
  id?: string;
  displayName: string;
  bundleId: string;
  appName: string;
  enabled: boolean;
};

const blankApp: AppDraft = { displayName: "", bundleId: "", appName: "", enabled: true };

function App() {
  const [snapshot, setSnapshot] = useState<AgentSnapshot | null>(null);
  const [draft, setDraft] = useState<AppDraft | null>(null);
  const [showToken, setShowToken] = useState(false);
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState<string | null>(null);

  const connectionUrl = useMemo(
    () => (snapshot ? `http://${snapshot.host}:${snapshot.port}` : ""),
    [snapshot],
  );

  useEffect(() => {
    void load();
  }, []);

  async function load() {
    const next = await invoke<AgentSnapshot>("get_snapshot");
    setSnapshot(next);
  }

  async function copy(value: string, label: string) {
    await navigator.clipboard.writeText(value);
    setNotice(`${label}을 클립보드에 복사했습니다.`);
  }

  async function regenerateToken() {
    if (!confirm("연결 토큰을 재생성하면 기존 iPhone 등록 정보는 다시 수정해야 합니다.")) return;
    await invoke("regenerate_token");
    setNotice("새 연결 토큰을 만들었습니다.");
    await load();
  }

  async function saveApp() {
    if (!draft) return;
    setBusy("save-app");
    try {
      await invoke("save_managed_app", { app: draft });
      setDraft(null);
      setNotice("앱 설정을 저장했습니다.");
      await load();
    } catch (error) {
      setNotice(String(error));
    } finally {
      setBusy(null);
    }
  }

  async function deleteApp(id: string) {
    if (!confirm("이 앱을 제어 목록에서 삭제할까요?")) return;
    await invoke("delete_managed_app", { id });
    await load();
  }

  async function testLocal(appId: string, action: "launch" | "quit" | "restart") {
    setBusy(`${action}:${appId}`);
    try {
      const result = await invoke<{ ok: boolean; message: string }>("run_local_command", { appId, action });
      setNotice(result.message);
      await load();
    } catch (error) {
      setNotice(String(error));
    } finally {
      setBusy(null);
    }
  }

  if (!snapshot) return <main className="shell"><p>Loading Agent...</p></main>;

  return (
    <main className="shell">
      <section className="hero">
        <div>
          <p className="eyebrow">Mac Agent</p>
          <h1>{snapshot.macName}</h1>
          <p>{snapshot.listening ? "iPhone 명령을 받을 준비가 되었습니다." : "수신 서버를 시작하는 중입니다."}</p>
        </div>
        <div className={`server-badge ${snapshot.listening ? "on" : ""}`}>
          <Server size={22} />
          {snapshot.listening ? "Listening" : "Starting"}
        </div>
      </section>

      {notice && <div className="notice">{notice}</div>}

      <section className="grid two">
        <article className="panel">
          <div className="panel-heading">
            <h2>연결 정보</h2>
            <button onClick={load} title="Refresh"><RefreshCw size={18} /></button>
          </div>
          <div className="info-row">
            <span>Address</span>
            <strong>{connectionUrl}</strong>
            <button onClick={() => copy(connectionUrl, "주소")} title="Copy address"><Copy size={16} /></button>
          </div>
          <div className="info-row">
            <span>Token</span>
            <strong>{showToken ? snapshot.token : "••••••••••••••••"}</strong>
            <button onClick={() => setShowToken((value) => !value)} title="Show token">
              {showToken ? <EyeOff size={16} /> : <Eye size={16} />}
            </button>
            <button onClick={() => copy(snapshot.token, "토큰")} title="Copy token"><Copy size={16} /></button>
          </div>
          <button className="secondary full" onClick={regenerateToken}>
            <RotateCcw size={17} /> 토큰 재생성
          </button>
        </article>

        <article className="panel">
          <div className="panel-heading">
            <h2>상태</h2>
            <Activity size={20} />
          </div>
          <p>iPhone Remote에는 같은 Wi-Fi에서 보이는 Mac 주소와 포트 {snapshot.port}를 등록하세요.</p>
          <p>인증 실패 명령은 실행하지 않고 로그에 남깁니다.</p>
        </article>
      </section>

      <section className="panel">
        <div className="panel-heading">
          <h2>제어 가능한 앱</h2>
          <button onClick={() => setDraft(blankApp)}>
            <ListPlus size={18} /> 추가
          </button>
        </div>
        {draft && (
          <div className="editor">
            <input value={draft.displayName} onChange={(event) => setDraft({ ...draft, displayName: event.target.value })} placeholder="Display name" />
            <input value={draft.appName} onChange={(event) => setDraft({ ...draft, appName: event.target.value })} placeholder="macOS app name, e.g. Safari" />
            <input value={draft.bundleId} onChange={(event) => setDraft({ ...draft, bundleId: event.target.value })} placeholder="Bundle ID, e.g. com.apple.Safari" />
            <label className="toggle">
              <input type="checkbox" checked={draft.enabled} onChange={(event) => setDraft({ ...draft, enabled: event.target.checked })} />
              Enabled
            </label>
            <button className="primary" disabled={busy === "save-app"} onClick={saveApp}>
              <CheckCircle2 size={18} /> 저장
            </button>
            <button onClick={() => setDraft(null)}>취소</button>
          </div>
        )}
        <div className="app-table">
          {snapshot.apps.map((app) => (
            <article key={app.id} className="app-row">
              <div>
                <h3>{app.displayName}</h3>
                <p>{app.bundleId || app.appName || app.id}</p>
                <small>Status: {app.status} {app.lastResult ? `· ${app.lastResult}` : ""}</small>
              </div>
              <div className="row-actions">
                <button onClick={() => testLocal(app.id, "launch")} disabled={busy === `launch:${app.id}`} title="Launch"><Power size={17} /></button>
                <button onClick={() => testLocal(app.id, "quit")} disabled={busy === `quit:${app.id}`} title="Quit"><Power size={17} className="quit" /></button>
                <button onClick={() => testLocal(app.id, "restart")} disabled={busy === `restart:${app.id}`} title="Restart"><RefreshCw size={17} /></button>
                <button onClick={() => setDraft({ id: app.id, displayName: app.displayName, bundleId: app.bundleId || "", appName: app.appName || "", enabled: app.enabled })} title="Edit">수정</button>
                <button className="danger" onClick={() => deleteApp(app.id)} title="Delete"><Trash2 size={17} /></button>
              </div>
            </article>
          ))}
        </div>
      </section>

      <section className="panel">
        <div className="panel-heading">
          <h2>최근 명령 로그</h2>
        </div>
        <div className="logs">
          {snapshot.logs.map((log) => (
            <article className={`log ${log.ok ? "ok" : "fail"}`} key={log.id}>
              <span>{new Date(log.timestamp).toLocaleString()}</span>
              <strong>{log.authFailed ? "Auth rejected" : `${log.action || "request"} ${log.appId || ""}`}</strong>
              <p>{log.message}</p>
            </article>
          ))}
          {snapshot.logs.length === 0 && <p className="muted">아직 받은 명령이 없습니다.</p>}
        </div>
      </section>
    </main>
  );
}

ReactDOM.createRoot(document.getElementById("root")!).render(<App />);
