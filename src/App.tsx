import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, LayoutGroup, motion } from "motion/react";
import { Eye, EyeOff, Plus, Settings2, X } from "lucide-react";
import { apiPromise, errorText, type RotaApi } from "./api";
import type { Account, AccountColor, Importable, OldFolder, Settings, SetupIssue, Stale, SyncOutcome, Tool, ToolStatus, UpdateInfo } from "./types";
import { COLORS, TOOLS, TOOL_LABEL } from "./types";
import { BenchRow, Button, OnShift, type ActionHandlers } from "./components";
import { ProviderLogo, Providers, useProviders } from "./Providers";
import { AddSheet, type Prefill } from "./AddSheet";
import { SettingsSheet } from "./SettingsSheet";
import { DetailSheet } from "./DetailSheet";
import { ToolMissing } from "./ToolMissing";
import { TOOL_NAMES } from "./tools";
import { HIDDEN, betterAccount, hideAccount, peak, sessionName, staleText } from "./format";

interface Toast {
  id: number;
  text: string;
  undo?: () => void;
  tone?: "info" | "alert";
}

const STATUS_CALL: Record<Tool, (a: RotaApi) => Promise<ToolStatus>> = {
  claude: (a) => a.claudeStatus(),
  grok: (a) => a.grokStatus(),
  antigravity: (a) => a.antigravityStatus(),
  codex: (a) => a.codexStatus(),
};

const loadStatus = (a: RotaApi, t: Tool) => STATUS_CALL[t](a).catch((): ToolStatus => ({ path: null }));

const perTool = <T,>(value: T) => Object.fromEntries(TOOLS.map((t) => [t, value])) as Record<Tool, T>;

const COLLAPSED_KEY = "rota.liveCollapsed";

export default function App() {
  const [api, setApi] = useState<RotaApi | null>(null);
  const [accounts, setAccounts] = useState<Account[] | null>(null);
  const [importable, setImportable] = useState<Importable[]>([]);
  const [adding, setAdding] = useState(false);
  const [prefill, setPrefill] = useState<Prefill | null>(null);
  const [setupOpen, setSetupOpen] = useState(false);
  const [issues, setIssues] = useState<SetupIssue[]>([]);
  const [autostart, setAutostart] = useState<boolean | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [status, setStatus] = useState<Record<Tool, ToolStatus | undefined>>(() => perTool(undefined));
  const [showInstall, setShowInstall] = useState<Tool | null>(null);
  const [detailId, setDetailId] = useState<string | null>(null);
  const [liveCollapsed, setLiveCollapsed] = useState<Record<Tool, boolean>>(() => {
    try {
      const raw = localStorage.getItem(COLLAPSED_KEY);
      if (raw === "1") return perTool(true);
      if (raw && raw.startsWith("{")) {
        const saved = JSON.parse(raw) as Partial<Record<Tool, boolean>>;
        return Object.fromEntries(TOOLS.map((t) => [t, !!saved[t]])) as Record<Tool, boolean>;
      }
    } catch {
      // Ignore unreadable storage and start expanded.
    }
    return perTool(false);
  });
  const [busy, setBusy] = useState(false);
  const [refreshing, setRefreshing] = useState<Tool | null>(null);
  const [toast, setToast] = useState<Toast | null>(null);
  const [notice, setNotice] = useState<Extract<SyncOutcome, { kind: "restored" | "unknownLogin" }> | null>(null);
  const [switchedAt, setSwitchedAt] = useState(0);
  const [stale, setStale] = useState<Record<Tool, Stale | null>>(() => perTool(null));
  const [staleDismissed, setStaleDismissed] = useState<Record<Tool, boolean>>(() => perTool(false));
  const [folders, setFolders] = useState<OldFolder[]>([]);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [installing, setInstalling] = useState(false);
  const [updateError, setUpdateError] = useState<string | null>(null);
  const [version, setVersion] = useState("");
  const [, tick] = useState(0);
  const toastTimer = useRef<number | undefined>(undefined);

  const showToast = useCallback((t: Omit<Toast, "id">) => {
    window.clearTimeout(toastTimer.current);
    setToast({ ...t, id: Date.now() });
    toastTimer.current = window.setTimeout(() => setToast(null), t.undo ? 6000 : 4000);
  }, []);

  const reload = useCallback(async (a: RotaApi) => {
    try {
      setAccounts(await a.list());
    } catch (e) {
      showToast({ text: errorText(e), tone: "alert" });
    }
  }, [showToast]);

  const checkStale = useCallback(async (a: RotaApi) => {
    const found = await Promise.all(TOOLS.map((t) => a.staleSessions(t).catch(() => null)));
    const st = Object.fromEntries(TOOLS.map((t, i) => [t, found[i]])) as Record<Tool, Stale | null>;
    setStale(st);
    return st;
  }, []);

  useEffect(() => {
    apiPromise.then((a) => {
      setApi(a);
      // Settings first, so hidden names never flash on screen at launch.
      a.getSettings().then(setSettings).catch(() => {}).finally(() => reload(a));
      a.findImportable().then(setImportable).catch(() => {});
      a.setupChecks().then(setIssues).catch(() => {});
      a.autostartEnabled().then(setAutostart).catch(() => {});
      for (const t of TOOLS) {
        loadStatus(a, t).then((s) => setStatus((cur) => ({ ...cur, [t]: s })));
      }
      a.updateStatus().then(setUpdate).catch(() => {});
      a.appVersion().then(setVersion).catch(() => {});
      checkStale(a);
    });
  }, [reload, checkStale]);

  // The current login may have changed since startup or a previous switch.
  useEffect(() => {
    if (adding && api) api.findImportable().then(setImportable).catch(() => {});
  }, [adding, api]);

  // Sessions get restarted outside Rota, so look again now and then while any are left.
  const anyStale = TOOLS.some((t) => stale[t]?.count);
  useEffect(() => {
    if (!api || !anyStale) return;
    const t = window.setInterval(() => document.visibilityState === "visible" && checkStale(api), 10_000);
    return () => window.clearInterval(t);
  }, [api, anyStale, checkStale]);

  const hasClaude = (accounts ?? []).some((a) => a.tool === "claude");
  useEffect(() => {
    if (!api || accounts === null) return;
    api.setupChecks().then(setIssues).catch(() => {});
  }, [api, hasClaude]);

  useEffect(() => {
    if (setupOpen) api?.oldFolders().then(setFolders).catch(() => {});
  }, [api, setupOpen]);

  useEffect(() => {
    const root = document.documentElement;
    if (settings && settings.theme !== "system") root.dataset.theme = settings.theme;
    else delete root.dataset.theme;
  }, [settings]);

  const checkTool = async (tool: Tool) => {
    if (!api) return;
    const found = await loadStatus(api, tool);
    setStatus((cur) => ({ ...cur, [tool]: found }));
    if (found.path) {
      setShowInstall((t) => (t === tool ? null : t));
      showToast({ text: `Found ${TOOL_LABEL[tool]}. You're all set.` });
    } else {
      showToast({ text: `Still can't find ${TOOL_LABEL[tool]}.`, tone: "alert" });
    }
  };

  const checkAllTools = async () => {
    if (!api) return;
    const found = await Promise.all(TOOLS.map((t) => loadStatus(api, t)));
    setStatus(Object.fromEntries(TOOLS.map((t, i) => [t, found[i]])) as Record<Tool, ToolStatus>);
    showToast(
      found.some((s) => s.path)
        ? { text: "Found it. You're all set." }
        : { text: `Still can't find ${TOOL_NAMES}.`, tone: "alert" },
    );
  };

  // Background updates from the app core.
  useEffect(() => {
    if (!api) return;
    const offChange = api.onChange(() => {
      reload(api);
      checkStale(api);
    });
    const offSync = api.onSync((o: SyncOutcome) => {
      reload(api);
      if (o.kind === "restored" || o.kind === "unknownLogin") setNotice(o);
    });
    const offUpdate = api.onUpdate(setUpdate);
    const offTarget = api.onOpenTarget((t) => {
      setAdding(false);
      const tool = TOOLS.find((tool) => t === `add:${tool}`);
      if (tool) {
        setSetupOpen(false);
        setDetailId(null);
        setPrefill({ tool, name: "", email: "" });
        setAdding(true);
      } else if (t === "settings") {
        setDetailId(null);
        setSetupOpen(true);
      } else if (t.startsWith("account:")) {
        setSetupOpen(false);
        setDetailId(t.slice("account:".length));
      }
    });
    // Keep "resets in" countdowns fresh.
    const t = window.setInterval(() => tick((n) => n + 1), 30_000);
    return () => {
      offChange();
      offSync();
      offUpdate();
      offTarget();
      window.clearInterval(t);
    };
  }, [api, reload, checkStale]);

  const installUpdate = async () => {
    if (!api) return;
    setInstalling(true);
    setUpdateError(null);
    try {
      await api.installUpdate();
    } catch (e) {
      setUpdateError(errorText(e));
    }
    setInstalling(false);
  };

  const hidden = settings?.hideDetails ?? false;
  const shown = useMemo(() => (hidden && accounts ? accounts.map(hideAccount) : accounts), [accounts, hidden]);
  const providers = useProviders(shown);
  const { selected } = providers;
  const { tool, live, bench } = selected ?? { tool: TOOLS[0], live: null, bench: [] };
  const toolStale = stale[tool];
  const suggestion = selected && betterAccount(live, bench);

  const nameOf = (id: string) => shown?.find((a) => a.id === id)?.name;
  const noticeText =
    notice?.kind === "restored"
      ? `A ${sessionName(shown?.find((a) => a.id === notice.toId)?.tool ?? "claude")} session still running as ${nameOf(notice.fromId) ?? "another account"} tried to switch back. Rota kept ${nameOf(notice.toId) ?? "your account"}. Restart that session to stop it.`
      : notice?.kind === "unknownLogin"
        ? `${TOOL_LABEL[notice.tool ?? "claude"]} is now signed in as ${hidden ? HIDDEN : notice.email}, which isn't in Rota. Add it so its login is kept.`
        : null;

  const toggleHidden = () => {
    if (!api || !settings) return;
    const next = { ...settings, hideDetails: !settings.hideDetails };
    setSettings(next);
    api.saveSettings(next).then(setSettings).catch((e) => {
      setSettings(settings);
      showToast({ text: errorText(e), tone: "alert" });
    });
  };

  const switchTo = useCallback(
    async (target: Account) => {
      if (!api || busy) return;
      const previous = shown?.find((a) => a.tool === target.tool && a.isLive) ?? null;
      setBusy(true);
      try {
        await api.switchTo(target.id);
        setSwitchedAt(Date.now());
        setStaleDismissed((d) => ({ ...d, [target.tool]: false }));
        const [, st] = await Promise.all([reload(api), checkStale(api)]);
        const n = st[target.tool]?.count ?? 0;
        const what = sessionName(target.tool);
        showToast({
          text: n
            ? `Switched to ${target.name}. Restart ${n === 1 ? `the ${what} session` : `the ${n} ${what} sessions`} still open from before to use it.`
            : `Switched to ${target.name}.`,
          undo: previous
            ? async () => {
                try {
                  await api.switchTo(previous.id);
                } catch (e) {
                  showToast({ text: errorText(e), tone: "alert" });
                  return;
                }
                setSwitchedAt(Date.now());
                await Promise.all([reload(api), checkStale(api)]);
                showToast({ text: `Back on ${previous.name}.` });
              }
            : undefined,
        });
      } catch (e) {
        showToast({ text: errorText(e), tone: "alert" });
      } finally {
        setBusy(false);
      }
    },
    [api, busy, shown, reload, showToast, checkStale],
  );

  const openAdd = (p: Prefill | null) => {
    setPrefill(p);
    setAdding(true);
  };

  const handlers: ActionHandlers = {
    async onRelink(a) {
      if (!api) return;
      showToast({ text: `Opening your browser. Sign in as ${a.email}.` });
      try {
        await api.relink(a.id);
        await reload(api);
        showToast({ text: `${a.name} is signed in again.` });
      } catch (e) {
        showToast({ text: errorText(e), tone: "alert" });
      }
    },
    async onRename(a, name, color) {
      if (!api) return;
      await api.update(a.id, name === HIDDEN ? undefined : name, color).catch((e) => showToast({ text: errorText(e), tone: "alert" }));
      reload(api);
    },
    async onRemove(a, signOut) {
      if (!api || busy) return;
      setBusy(true);
      setDetailId((id) => (id === a.id ? null : id));
      try {
        await api.remove(a.id, signOut);
        showToast({ text: signOut ? `Removed ${a.name} and signed out locally.` : `Removed ${a.name}.` });
      } catch (e) {
        showToast({ text: errorText(e), tone: "alert" });
      } finally {
        await reload(api);
        setBusy(false);
      }
    },
  };

  // Keyboard: 1-9 switch, N adds.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (adding || setupOpen || detailId || e.metaKey || e.ctrlKey || e.altKey) return;
      if ((e.target as HTMLElement)?.tagName === "INPUT") return;
      if (e.key.toLowerCase() === "n") {
        e.preventDefault();
        openAdd(null);
      }
      const n = Number(e.key);
      if (n >= 1 && n <= 9 && bench[n - 1]) switchTo(bench[n - 1]);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [adding, setupOpen, detailId, bench, switchTo]);

  const nextColor: AccountColor =
    COLORS.find((c) => !(accounts ?? []).some((a) => a.color === c)) ?? COLORS[(accounts?.length ?? 0) % COLORS.length];


  return (
    <div className="mx-auto flex min-h-full max-w-2xl flex-col px-5 pb-20 pt-4 sm:px-6">
      <header className="flex items-center justify-between border-b border-line pb-4">
        <h1 className="flex items-center gap-2 text-xl font-bold tracking-[-0.03em]">
          <RotaMark />
          Rota
        </h1>
        <div className="flex items-center gap-1.5">
          <button
            onClick={toggleHidden}
            disabled={!settings}
            className="grid size-8 place-items-center rounded-lg text-muted hover:bg-sunken hover:text-ink"
            aria-label={hidden ? "Show names and emails" : "Hide names and emails"}
            title={hidden ? "Show names and emails" : "Hide names and emails"}
          >
            {hidden ? <EyeOff size={16} /> : <Eye size={16} />}
          </button>
          <button
            onClick={() => setSetupOpen(true)}
            className="relative grid size-8 place-items-center rounded-lg text-muted hover:bg-sunken hover:text-ink"
            aria-label="Settings"
            title="Settings"
          >
            <Settings2 size={16} />
            {issues.length > 0 && <span className="absolute right-1.5 top-1.5 size-1.5 rounded-full bg-soon" />}
          </button>
          <Button onClick={() => openAdd(null)} icon={<Plus size={17} />} title="Add account (N)">
            Add account
          </Button>
        </div>
      </header>

      {issues.some((i) => i.fixable && !i.ignorable) && !notice && (
        <button
          onClick={() => setSetupOpen(true)}
          className="w-full border-b border-line py-3 text-left text-xs hover:bg-sunken"
        >
          <span className="font-semibold">{issues.filter((i) => i.fixable && !i.ignorable).map((i) => i.app).join(" and ")} won't follow your switches yet.</span>{" "}
          <span className="text-muted">Fix it in Settings</span>
        </button>
      )}

      {!issues.some((i) => i.fixable && !i.ignorable) && issues.some((i) => i.ignorable) && !notice && (
        <button
          onClick={() => setSetupOpen(true)}
          className="w-full border-b border-line py-3 text-left text-xs hover:bg-sunken"
        >
          <span className="font-semibold">Claude Code will stop open conversations after a switch.</span>{" "}
          <span className="text-muted">Fix it in Settings</span>
        </button>
      )}

      <AnimatePresence>
        {notice && (
          <motion.div
            initial={{ opacity: 0, y: -6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -6 }}
            className="my-4 flex items-start gap-3 rounded-xl border border-soon/40 bg-soon/10 px-4 py-3 text-[13px]"
            role="status"
          >
            <p className="flex-1">{noticeText}</p>
            <button onClick={() => setNotice(null)} aria-label="Dismiss" className="text-muted hover:text-ink">
              <X size={15} />
            </button>
          </motion.div>
        )}
      </AnimatePresence>

      {update && (
        <div className="mb-4 flex items-center gap-3 rounded-xl border border-line bg-surface px-4 py-3 text-[13px]" role="status">
          <p className="flex-1">
            <span className="font-semibold">Rota {update.version} is ready.</span>
            {updateError && <span className="text-alert"> {updateError}</span>}
          </p>
          <Button variant="solid" onClick={installUpdate} disabled={installing}>
            {installing ? "Updating…" : "Restart to update"}
          </Button>
        </div>
      )}

      {selected && status[tool] && !status[tool].path && (
        <div className="my-4 grid gap-3">
          <div className="flex items-center gap-3 rounded-xl border border-soon/40 bg-soon/10 px-4 py-3 text-[13px]">
            <p className="flex-1">Rota can't find {TOOL_LABEL[tool]}. Switching still works, but adding accounts and signing in again need it.</p>
            <button className="font-semibold underline-offset-2 hover:underline" onClick={() => setShowInstall((v) => (v === tool ? null : tool))}>
              {showInstall === tool ? "Hide" : "How to install"}
            </button>
          </div>
          {showInstall === tool && <ToolMissing tools={[tool]} compact onCheck={() => checkTool(tool)} />}
        </div>
      )}

      {accounts === null ? (
        <Skeleton />
      ) : accounts.length === 0 && TOOLS.every((t) => status[t] && !status[t]?.path) ? (
        <ToolMissing tools={TOOLS} onCheck={checkAllTools} />
      ) : accounts.length === 0 ? (
        <Empty
          importable={importable}
          hidden={hidden}
          mixed={TOOLS.some((t) => t !== "claude" && status[t]?.path) || importable.some((i) => i.tool !== "claude")}
          onAdd={() => openAdd(null)}
          onAddFound={(i) => openAdd({ name: i.suggestedName, email: i.email, current: i.current, tool: i.tool })}
        />
      ) : (
        <div className="flex flex-col items-start sm:flex-row sm:gap-5">
          <Providers {...providers} threshold={settings?.usageThreshold} />
          <LayoutGroup>
            <section key={selected.tool} className="w-full min-w-0 flex-1">
              {live ? (
                <OnShift
                  account={live}
                  onOpen={() => setDetailId(live.id)}
                  collapsed={liveCollapsed[tool]}
                  onToggle={() =>
                    setLiveCollapsed((cur) => {
                      const next = { ...cur, [tool]: !cur[tool] };
                      try {
                        localStorage.setItem(COLLAPSED_KEY, JSON.stringify(next));
                      } catch {
                        // Not remembered; the card still toggles.
                      }
                      return next;
                    })
                  }
                  refreshing={refreshing === tool}
                  switchedAt={switchedAt}
                  onRefresh={async () => {
                    if (!api) return;
                    setRefreshing(tool);
                    await api.refreshUsage(live.id).catch((e) => showToast({ text: errorText(e), tone: "alert" }));
                    await reload(api);
                    setRefreshing(null);
                  }}
                />
              ) : (
                <div className="rounded-2xl border border-dashed border-line p-5 text-[13px] text-muted">
                  {tool === "antigravity" ? "Choose a saved Google account below or add the current account." : `No account is in use right now. Pick one below and ${TOOL_LABEL[tool]} will use it everywhere.`}
                </div>
              )}

              <AnimatePresence>
                {live && toolStale && toolStale.count > 0 && !staleDismissed[tool] && (
                  <motion.div
                    initial={{ opacity: 0, y: -4 }}
                    animate={{ opacity: 1, y: 0 }}
                    exit={{ opacity: 0, y: -4 }}
                    className="mt-3 flex items-start gap-3 rounded-xl border border-line bg-surface px-4 py-3 text-[13px]"
                    role="status"
                  >
                    <p className="flex-1">{staleText(toolStale, live, nameOf)}</p>
                    <button onClick={() => setStaleDismissed((d) => ({ ...d, [tool]: true }))} aria-label="Hide until the next switch" title="Hide until the next switch" className="text-muted hover:text-ink">
                      <X size={15} />
                    </button>
                  </motion.div>
                )}
              </AnimatePresence>

              {suggestion && live && (
                <div data-color={suggestion.color} className="mt-3 flex items-center gap-3 rounded-xl bg-acc-soft px-4 py-3 text-[13px]">
                  <p className="flex-1">
                    {live.name} is at {Math.round(peak(live))}%. {suggestion.name} has more room.
                  </p>
                  <Button variant="outline" onClick={() => switchTo(suggestion)}>Switch to {suggestion.name}</Button>
                </div>
              )}

              {bench.length > 0 && (
                <>
                  <h2 className="border-t border-line pb-1 pt-5 text-sm font-bold">Ready to switch</h2>
                  <ul className="grid">
                    {bench.map((a, i) => (
                      <BenchRow key={a.id} account={a} index={i} h={handlers} busy={busy} onSwitch={() => switchTo(a)} onOpen={() => setDetailId(a.id)} />
                    ))}
                  </ul>
                </>
              )}
            </section>
          </LayoutGroup>
        </div>
      )}

      <AddSheet
        open={adding}
        onOpenChange={setAdding}
        defaultColor={nextColor}
        prefill={prefill}
        status={status}
        accounts={accounts ?? []}
        importable={importable}
        hidden={hidden}
        onCheckTool={checkTool}
        onCancel={() => api?.cancelSignIn()}
        onSignIn={async (tool, name, color, email, current) => {
          if (!api) return;
          try {
            const a = current ? await api.importCurrent(tool, name, color) : await api.addAccount(tool, name, color, email);
            await reload(api);
            providers.select(a.tool);
            setImportable((l) => l.filter((x) => x.tool !== a.tool || x.email.toLowerCase() !== a.email.toLowerCase()));
            const s = hidden ? hideAccount(a) : a;
            showToast({ text: tool === "antigravity" && !current ? `Added ${s.name}. Restart open Antigravity apps and sessions.` : `Added ${s.name} (${s.email}).` });
          } catch (e) {
            throw errorText(e);
          }
        }}
      />

      <DetailSheet
        account={shown?.find((a) => a.id === detailId) ?? null}
        onClose={() => setDetailId(null)}
        h={handlers}
        busy={busy}
        onSwitch={(a) => {
          setDetailId(null);
          switchTo(a);
        }}
        onRefresh={async (a) => {
          if (!api) return;
          await api.refreshUsage(a.id).catch((e) => showToast({ text: errorText(e), tone: "alert" }));
          await reload(api);
        }}
        onUseReset={async (a) => {
          if (!api) return;
          try {
            showToast({ text: await api.useReset(a.id) });
          } catch (e) {
            showToast({ text: errorText(e), tone: "alert" });
          }
          await reload(api);
        }}
      />

      <SettingsSheet
        open={setupOpen}
        onOpenChange={setSetupOpen}
        settings={settings}
        onSave={async (next) => {
          if (!api) return;
          const saved = await api.saveSettings(next).catch((e) => {
            throw errorText(e);
          });
          setSettings(saved);
          setIssues(await api.setupChecks().catch(() => issues));
        }}
        onTestNotification={async () => {
          await api?.testNotification().catch((e) => {
            throw errorText(e);
          });
        }}
        version={version}
        update={update}
        installing={installing}
        updateError={updateError}
        onCheckUpdate={async () => {
          if (!api) return null;
          const found = await api.checkUpdate().catch((e) => {
            throw errorText(e);
          });
          setUpdate(found);
          return found;
        }}
        onInstallUpdate={installUpdate}
        status={status}
        issues={issues}
        autostart={autostart}
        onAutostart={async (on) => {
          if (!api) return;
          await api.setAutostart(on).catch((e) => {
            throw errorText(e);
          });
          setAutostart(on);
        }}
        folders={folders}
        onTrash={async (path) => {
          if (!api) return;
          await api.trashFolder(path).catch((e) => {
            throw errorText(e);
          });
          setFolders(await api.oldFolders().catch(() => folders.filter((f) => f.path !== path)));
          api.findImportable().then(setImportable).catch(() => {});
        }}
        importable={importable.filter((i) => !(accounts ?? []).some((a) => a.tool === i.tool && a.email.toLowerCase() === i.email.toLowerCase()))}
        onFix={async (id) => {
          if (!api) return;
          await api.fixSetup(id).catch((e) => {
            throw errorText(e);
          });
          setIssues(await api.setupChecks());
        }}
        onAddFound={(i) => {
          setSetupOpen(false);
          openAdd({ name: i.suggestedName, email: i.email, current: i.current, tool: i.tool });
        }}
      />

      <AnimatePresence>
        {toast && (
          <motion.div
            key={toast.id}
            initial={{ opacity: 0, y: 16 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: 16 }}
            transition={{ duration: 0.18 }}
            className={`fixed inset-x-4 bottom-4 mx-auto flex max-w-md items-center gap-3 rounded-xl px-4 py-3 text-[13px] shadow-lg ${
              toast.tone === "alert" ? "bg-alert text-white" : "bg-ink text-paper"
            }`}
            role="status"
          >
            <p className="flex-1">{toast.text}</p>
            {toast.undo && (
              <button className="font-bold underline-offset-2 hover:underline" onClick={() => { setToast(null); toast.undo?.(); }}>
                Undo
              </button>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

/** Two arcs chasing each other: turns being taken. */
function RotaMark() {
  return (
    <svg width="22" height="22" viewBox="0 0 24 24" fill="none" aria-hidden>
      <path d="M4 12a8 8 0 0 1 13.7-5.6" stroke="currentColor" strokeWidth="3" strokeLinecap="round" />
      <path d="M20 12a8 8 0 0 1-13.7 5.6" stroke="var(--acc-teal)" strokeWidth="3" strokeLinecap="round" />
    </svg>
  );
}

function Skeleton() {
  return (
    <div className="grid gap-3" aria-busy>
      <div className="h-56 animate-pulse rounded-2xl bg-sunken" />
      <div className="h-14 animate-pulse rounded-xl bg-sunken" />
      <div className="h-14 animate-pulse rounded-xl bg-sunken" />
    </div>
  );
}

function Empty({ importable, hidden, mixed, onAdd, onAddFound }: { importable: Importable[]; hidden: boolean; mixed: boolean; onAdd(): void; onAddFound(i: Importable): void }) {
  return (
    <div className="grid gap-5 py-6">
      <div>
        <h2 className="text-lg font-bold tracking-tight">{mixed ? "Add your first account" : "Add your first Claude account"}</h2>
        <p className="mt-1 text-[13px] text-muted">
          {mixed
            ? `Manage accounts for ${TOOL_NAMES}. The bundled agy-auth helper manages Antigravity sessions.`
            : "Rota keeps a login for each account and switches the one Claude Code uses, in the terminal, VS Code and T3 Code alike."}{" "}
          Your history, skills and settings stay shared.
        </p>
      </div>
      {importable.length > 0 && (
        <div className="grid gap-2">
          <p className="text-[13px] font-semibold">Found on this computer</p>
          <p className="text-[13px] text-muted">Your current login is added as is. Others sign in fresh, so their folder keeps working on its own.</p>
          {importable.map((i) => (
            <div key={i.path} className="flex items-center gap-3 border-b border-line py-3">
              <ProviderLogo tool={i.tool} />
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm font-semibold">{hidden ? HIDDEN : i.email}</span>
                <span className="block truncate text-xs text-muted">
                  {mixed ? `${TOOL_LABEL[i.tool]} · ` : ""}
                  {i.current ? "In use now · no sign-in needed" : i.path}
                </span>
              </span>
              <Button variant="outline" onClick={() => onAddFound(i)}>Add</Button>
            </div>
          ))}
        </div>
      )}
      <Button variant="solid" onClick={onAdd} icon={<Plus size={15} />} className="h-10 justify-self-start">
        Add account
      </Button>
    </div>
  );
}
