import React, { useEffect, useMemo, useState } from "react";
import ReactDOM from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import {
  Activity,
  CheckCircle2,
  Edit3,
  Loader2,
  Plus,
  Power,
  RefreshCw,
  Router,
  Trash2,
  WifiOff,
  XCircle,
} from "lucide-react";
import "./styles.css";

type ConnectionStatus = "unknown" | "online" | "offline" | "auth_failed";
type AppStatus = "unknown" | "running" | "not_running";
type CommandAction = "launch" | "quit" | "restart";

type RegisteredMac = {
  id: string;
  name: string;
  host: string;
  port: number;
  token: string;
  status: ConnectionStatus;
  lastCheckedAt?: string;
  lastMessage?: string;
};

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

type MacDraft = Omit<RegisteredMac, "id" | "status" | "lastCheckedAt" | "lastMessage"> & {
  id?: string;
};

type CommandResult = {
  ok: boolean;
  message: string;
  app?: ManagedApp;
};

const emptyDraft: MacDraft = {
  name: "",
  host: "",
  port: 47177,
  token: "",
};

const viewportContent = "width=device-width, initial-scale=1.0, maximum-scale=1.0, viewport-fit=cover";

function resetViewportScale() {
  const viewport = document.querySelector<HTMLMetaElement>('meta[name="viewport"]');
  if (viewport) {
    viewport.setAttribute("content", viewportContent);
  }
}

function statusLabel(status: ConnectionStatus) {
  if (status === "online") return "Online";
  if (status === "offline") return "Offline";
  if (status === "auth_failed") return "Auth failed";
  return "Unknown";
}

function friendlyNetworkHint(message?: string) {
  return (
    message ||
    "Mac Agent가 실행 중인지, iPhone과 Mac이 같은 로컬 네트워크에 있는지, 주소와 인증 토큰이 올바른지 확인하세요."
  );
}

function markMacStatus(
  macs: RegisteredMac[],
  id: string,
  status: ConnectionStatus,
  message?: string,
) {
  return macs.map((mac) =>
    mac.id === id
      ? {
          ...mac,
          status,
          lastCheckedAt: new Date().toISOString(),
          lastMessage: message,
        }
      : mac,
  );
}

function App() {
  const [macs, setMacs] = useState<RegisteredMac[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [draft, setDraft] = useState<MacDraft | null>(null);
  const [apps, setApps] = useState<ManagedApp[]>([]);
  const [notice, setNotice] = useState<string>("");
  const [busy, setBusy] = useState<string | null>(null);

  const selectedMac = useMemo(
    () => macs.find((mac) => mac.id === selectedId) || null,
    [macs, selectedId],
  );

  useEffect(() => {
    void refreshMacs();
  }, []);

  useEffect(() => {
    const handleFocusOut = () => window.setTimeout(resetViewportScale, 0);
    window.addEventListener("focusout", handleFocusOut);
    return () => window.removeEventListener("focusout", handleFocusOut);
  }, []);

  useEffect(() => {
    if (selectedMac) {
      void loadApps(selectedMac);
    } else {
      setApps([]);
    }
  }, [selectedMac?.id]);

  async function refreshMacs() {
    const loaded = await invoke<RegisteredMac[]>("list_macs");
    setMacs(loaded);
    if (!selectedId && loaded.length > 0) setSelectedId(loaded[0].id);
  }

  async function saveDraft() {
    if (!draft) return;
    (document.activeElement as HTMLElement | null)?.blur?.();
    resetViewportScale();
    setBusy("save");
    try {
      const saved = await invoke<RegisteredMac>("save_mac", { mac: draft });
      await refreshMacs();
      setSelectedId(saved.id);
      setDraft(null);
      setNotice(`${saved.name} 등록 정보를 저장했습니다.`);
    } catch (error) {
      setNotice(String(error));
    } finally {
      setBusy(null);
    }
  }

  async function deleteMac(mac: RegisteredMac) {
    if (!confirm(`${mac.name} 등록을 삭제할까요?`)) return;
    await invoke("delete_mac", { id: mac.id });
    setNotice(`${mac.name} 등록을 삭제했습니다.`);
    setSelectedId(null);
    await refreshMacs();
  }

  async function testConnection(mac: RegisteredMac) {
    setBusy(`test:${mac.id}`);
    try {
      const updated = await invoke<RegisteredMac>("test_connection", { id: mac.id });
      setMacs((current) => current.map((item) => (item.id === updated.id ? updated : item)));
      setNotice(updated.status === "online" ? `${updated.name} 연결 성공` : friendlyNetworkHint(updated.lastMessage));
    } catch (error) {
      setNotice(friendlyNetworkHint(String(error)));
    } finally {
      setBusy(null);
    }
  }

  async function loadApps(mac: RegisteredMac) {
    setBusy(`apps:${mac.id}`);
    try {
      const list = await invoke<ManagedApp[]>("fetch_apps", { id: mac.id });
      setApps(list);
      setMacs((current) => markMacStatus(current, mac.id, "online", "Mac Agent online"));
      setNotice("");
    } catch (error) {
      setApps([]);
      const message = friendlyNetworkHint(String(error));
      const status = message.includes("인증") ? "auth_failed" : "offline";
      setMacs((current) => markMacStatus(current, mac.id, status, message));
      setNotice(friendlyNetworkHint(String(error)));
    } finally {
      setBusy(null);
    }
  }

  async function runCommand(app: ManagedApp, action: CommandAction) {
    if (!selectedMac) return;
    setBusy(`${action}:${app.id}`);
    try {
      const result = await invoke<CommandResult>("send_command", {
        id: selectedMac.id,
        appId: app.id,
        action,
      });
      setMacs((current) => markMacStatus(current, selectedMac.id, "online", "Mac Agent online"));
      setNotice(result.message);
      if (result.app) setApps((current) => current.map((item) => (item.id === result.app!.id ? result.app! : item)));
    } catch (error) {
      const message = friendlyNetworkHint(String(error));
      const status = message.includes("인증") ? "auth_failed" : "offline";
      setMacs((current) => markMacStatus(current, selectedMac.id, status, message));
      setNotice(friendlyNetworkHint(String(error)));
    } finally {
      setBusy(null);
    }
  }

  return (
    <main className="app-shell">
      <section className="topbar">
        <div>
          <p className="eyebrow">Remote Mac App On Off</p>
          <h1>Mac Remote</h1>
          {selectedMac && (
            <p className="current-target">
              <span className={`status-dot inline ${selectedMac.status}`} />
              {selectedMac.name}
            </p>
          )}
        </div>
        <button className="icon-button" onClick={() => setDraft(emptyDraft)} title="Add Mac">
          <Plus size={22} />
        </button>
      </section>

      {notice && <div className="notice">{notice}</div>}

      {macs.length === 0 && !draft && (
        <section className="empty-state">
          <Router size={36} />
          <h2>등록된 Mac이 없습니다</h2>
          <p>Mac Agent 화면에 표시된 주소, 포트, 연결 토큰을 입력해 첫 번째 Mac을 추가하세요.</p>
          <button className="primary" onClick={() => setDraft(emptyDraft)}>
            <Plus size={18} /> Mac 추가
          </button>
        </section>
      )}

      {draft && (
        <section className="panel">
          <div className="panel-title">
            <h2>{draft.id ? "Mac 수정" : "Mac 추가"}</h2>
            <button className="text-button" onClick={() => setDraft(null)}>닫기</button>
          </div>
          <label>
            이름
            <input value={draft.name} onChange={(event) => setDraft({ ...draft, name: event.target.value })} placeholder="Studio Mac" />
          </label>
          <label>
            주소
            <input value={draft.host} onChange={(event) => setDraft({ ...draft, host: event.target.value })} placeholder="192.168.0.24" />
          </label>
          <label>
            포트
            <input
              type="number"
              value={draft.port}
              onChange={(event) => setDraft({ ...draft, port: Number(event.target.value) })}
            />
          </label>
          <label>
            연결 토큰
            <input
              type="password"
              value={draft.token}
              onChange={(event) => setDraft({ ...draft, token: event.target.value })}
              placeholder="Mac Agent token"
            />
          </label>
          <button className="primary full" disabled={busy === "save"} onClick={saveDraft}>
            {busy === "save" ? <Loader2 className="spin" size={18} /> : <CheckCircle2 size={18} />} 저장
          </button>
        </section>
      )}

      {macs.length > 0 && (
        <section className="mac-strip">
          {macs.map((mac) => (
            <button key={mac.id} className={`mac-card ${mac.id === selectedId ? "active" : ""}`} onClick={() => setSelectedId(mac.id)}>
              <span className={`status-dot ${mac.status}`} />
              <strong>{mac.name}</strong>
              <small>{mac.host}:{mac.port}</small>
              <span>{statusLabel(mac.status)}</span>
            </button>
          ))}
        </section>
      )}

      {selectedMac && (
        <>
          <section className="control-row">
            <button onClick={() => testConnection(selectedMac)} disabled={busy === `test:${selectedMac.id}`}>
              {busy === `test:${selectedMac.id}` ? <Loader2 className="spin" size={17} /> : <Activity size={17} />}
              연결 테스트
            </button>
            <button onClick={() => loadApps(selectedMac)} disabled={busy === `apps:${selectedMac.id}`}>
              <RefreshCw size={17} /> 앱 새로고침
            </button>
            <button onClick={() => setDraft(selectedMac)}>
              <Edit3 size={17} /> 수정
            </button>
            <button className="danger" onClick={() => deleteMac(selectedMac)}>
              <Trash2 size={17} /> 삭제
            </button>
          </section>

          <section className="apps-list">
            {apps.map((app) => (
              <article className="app-card" key={app.id}>
                <div>
                  <h2>{app.displayName}</h2>
                  <p>{app.bundleId || app.appName || app.id}</p>
                  <small>Status: {app.status} {app.lastResult ? `· ${app.lastResult}` : ""}</small>
                </div>
                <div className="actions">
                  <button disabled={busy === `launch:${app.id}`} onClick={() => runCommand(app, "launch")} title="Launch">
                    <Power size={18} /> 실행
                  </button>
                  <button disabled={busy === `quit:${app.id}`} onClick={() => runCommand(app, "quit")} title="Quit">
                    <XCircle size={18} /> 종료
                  </button>
                  <button disabled={busy === `restart:${app.id}`} onClick={() => runCommand(app, "restart")} title="Restart">
                    <RefreshCw size={18} /> 재실행
                  </button>
                </div>
              </article>
            ))}
            {apps.length === 0 && selectedMac.status !== "online" && (
              <div className="empty-inline">
                <WifiOff size={28} />
                <p>{friendlyNetworkHint(selectedMac.lastMessage)}</p>
              </div>
            )}
          </section>
        </>
      )}
    </main>
  );
}

ReactDOM.createRoot(document.getElementById("root")!).render(<App />);
