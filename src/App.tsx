import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, LayoutGroup, motion } from "motion/react";
import { Eye, EyeOff, Plus, Settings2, X } from "lucide-react";
import { apiPromise, errorText, type RotaApi } from "./api";
import type { Account, AccountColor, ClaudeStatus, Importable, OldFolder, Settings, SetupIssue, Stale, SyncOutcome } from "./types";
import { COLORS } from "./types";
import { BenchRow, Button, OnShift, type ActionHandlers } from "./components";
import { AddSheet, type Prefill } from "./AddSheet";
import { SettingsSheet } from "./SettingsSheet";
import { DetailSheet } from "./DetailSheet";
import { ClaudeMissing } from "./ClaudeMissing";
import { HIDDEN, betterAccount, hideAccount, peak, staleText } from "./format";

interface Toast {
  id: number;
  text: string;
  undo?: () => void;
  tone?: "info" | "alert";
}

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
  const [claude, setClaude] = useState<ClaudeStatus | undefined>(undefined);
  const [showInstall, setShowInstall] = useState(false);
  const [detailId, setDetailId] = useState<string | null>(null);
  const [liveCollapsed, setLiveCollapsed] = useState(() => {
    try {
      return localStorage.getItem(COLLAPSED_KEY) === "1";
    } catch {
      return false;
    }
  });
  const [busy, setBusy] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [toast, setToast] = useState<Toast | null>(null);
  const [notice, setNotice] = useState<Extract<SyncOutcome, { kind: "restored" | "unknownLogin" }> | null>(null);
  const [switchedAt, setSwitchedAt] = useState(0);
  const [stale, setStale] = useState<Stale | null>(null);
  const [staleDismissed, setStaleDismissed] = useState(false);
  const [folders, setFolders] = useState<OldFolder[]>([]);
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
    const st = await a.staleSessions().catch(() => null);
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
      a.claudeStatus().then(setClaude).catch(() => setClaude({ path: null }));
      checkStale(a);
    });
  }, [reload, checkStale]);

  // Sessions get restarted outside Rota, so look again now and then while any are left.
  useEffect(() => {
    if (!api || !stale?.count) return;
    const t = window.setInterval(() => document.visibilityState === "visible" && checkStale(api), 10_000);
    return () => window.clearInterval(t);
  }, [api, stale?.count, checkStale]);

  useEffect(() => {
    if (setupOpen) api?.oldFolders().then(setFolders).catch(() => {});
  }, [api, setupOpen]);

  useEffect(() => {
    const root = document.documentElement;
    if (settings && settings.theme !== "system") root.dataset.theme = settings.theme;
    else delete root.dataset.theme;
  }, [settings]);

  const checkClaude = async () => {
    if (!api) return;
    const status = await api.claudeStatus();
    setClaude(status);
    if (status.path) {
      setShowInstall(false);
      showToast({ text: "Found Claude Code. You're all set." });
    } else {
      showToast({ text: "Still can't find Claude Code.", tone: "alert" });
    }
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
    const offTarget = api.onOpenTarget((t) => {
      setAdding(false);
      if (t === "settings") {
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
      offTarget();
      window.clearInterval(t);
    };
  }, [api, reload, checkStale]);

  const hidden = settings?.hideDetails ?? false;
  const shown = useMemo(() => (hidden && accounts ? accounts.map(hideAccount) : accounts), [accounts, hidden]);
  const live = shown?.find((a) => a.isLive) ?? null;
  const bench = useMemo(() => (shown ?? []).filter((a) => !a.isLive), [shown]);

  const nameOf = (id: string) => shown?.find((a) => a.id === id)?.name;
  const noticeText =
    notice?.kind === "restored"
      ? `A Claude session still running as ${nameOf(notice.fromId) ?? "another account"} tried to switch back. Rota kept ${nameOf(notice.toId) ?? "your account"}. Restart that session to stop it.`
      : notice?.kind === "unknownLogin"
        ? `Claude Code is now signed in as ${hidden ? HIDDEN : notice.email}, which isn't in Rota. Add it so its login is kept.`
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
      const previous = live;
      setBusy(true);
      try {
        await api.switchTo(target.id);
        setSwitchedAt(Date.now());
        setStaleDismissed(false);
        const [, st] = await Promise.all([reload(api), checkStale(api)]);
        const n = st?.count ?? 0;
        showToast({
          text: n
            ? `Switched to ${target.name}. Restart ${n === 1 ? "the Claude session" : `the ${n} Claude sessions`} still open from before to use it.`
            : `Switched to ${target.name}.`,
          undo: previous
            ? async () => {
                await api.switchTo(previous.id);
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
    [api, busy, live, reload, showToast, checkStale],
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
    async onRemove(a) {
      if (!api) return;
      setDetailId((id) => (id === a.id ? null : id));
      await api.remove(a.id).catch((e) => showToast({ text: errorText(e), tone: "alert" }));
      reload(api);
      showToast({ text: `Removed ${a.name}.` });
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

  const suggestion = useMemo(() => betterAccount(live, bench), [live, bench]);

  return (
    <div className="mx-auto flex min-h-full max-w-xl flex-col px-4 pb-24 pt-5 sm:px-6">
      <header className="mb-5 flex items-center justify-between">
        <h1 className="flex items-center gap-2 text-[22px] font-extrabold tracking-[-0.03em]">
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
          <Button variant="solid" onClick={() => openAdd(null)} icon={<Plus size={15} />} title="Add account (N)">
            Add account
          </Button>
        </div>
      </header>

      {issues.some((i) => i.fixable) && !notice && (
        <button
          onClick={() => setSetupOpen(true)}
          className="mb-4 w-full rounded-xl border border-line bg-surface px-4 py-3 text-left text-[13px] hover:border-ink/30"
        >
          <span className="font-semibold">{issues.filter((i) => i.fixable).map((i) => i.app).join(" and ")} won't follow your switches yet.</span>{" "}
          <span className="text-muted">Fix it in Settings</span>
        </button>
      )}

      <AnimatePresence>
        {notice && (
          <motion.div
            initial={{ opacity: 0, y: -6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -6 }}
            className="mb-4 flex items-start gap-3 rounded-xl border border-soon/40 bg-soon/10 px-4 py-3 text-[13px]"
            role="status"
          >
            <p className="flex-1">{noticeText}</p>
            <button onClick={() => setNotice(null)} aria-label="Dismiss" className="text-muted hover:text-ink">
              <X size={15} />
            </button>
          </motion.div>
        )}
      </AnimatePresence>

      {claude && !claude.path && accounts && accounts.length > 0 && (
        <div className="mb-4 grid gap-3">
          <div className="flex items-center gap-3 rounded-xl border border-soon/40 bg-soon/10 px-4 py-3 text-[13px]">
            <p className="flex-1">Rota can't find Claude Code. Switching still works, but adding accounts and signing in again need it.</p>
            <button className="font-semibold underline-offset-2 hover:underline" onClick={() => setShowInstall((v) => !v)}>
              {showInstall ? "Hide" : "How to install"}
            </button>
          </div>
          {showInstall && <ClaudeMissing compact onCheck={checkClaude} />}
        </div>
      )}

      {accounts === null ? (
        <Skeleton />
      ) : accounts.length === 0 && claude && !claude.path ? (
        <ClaudeMissing onCheck={checkClaude} />
      ) : accounts.length === 0 ? (
        <Empty importable={importable} hidden={hidden} onAdd={() => openAdd(null)} onAddFound={(i) => openAdd({ name: i.suggestedName, email: i.email, current: i.current })} />
      ) : (
        <LayoutGroup>
          {live ? (
            <OnShift
              account={live}
              onOpen={() => setDetailId(live.id)}
              collapsed={liveCollapsed}
              onToggle={() =>
                setLiveCollapsed((c) => {
                  try {
                    localStorage.setItem(COLLAPSED_KEY, c ? "0" : "1");
                  } catch {
                    // Not remembered; the card still toggles.
                  }
                  return !c;
                })
              }
              refreshing={refreshing}
              switchedAt={switchedAt}
              onRefresh={async () => {
                if (!api) return;
                setRefreshing(true);
                await api.refreshUsage(live.id).catch((e) => showToast({ text: errorText(e), tone: "alert" }));
                await reload(api);
                setRefreshing(false);
              }}
            />
          ) : (
            <div className="rounded-2xl border border-dashed border-line p-5 text-[13px] text-muted">
              No account is in use right now. Pick one below and Claude Code will use it everywhere.
            </div>
          )}

          <AnimatePresence>
            {live && stale && stale.count > 0 && !staleDismissed && (
              <motion.div
                initial={{ opacity: 0, y: -4 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: -4 }}
                className="mt-3 flex items-start gap-3 rounded-xl border border-line bg-surface px-4 py-3 text-[13px]"
                role="status"
              >
                <p className="flex-1">{staleText(stale, live, nameOf)}</p>
                <button onClick={() => setStaleDismissed(true)} aria-label="Hide until the next switch" title="Hide until the next switch" className="text-muted hover:text-ink">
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
              <h2 className="mb-2 mt-7 px-1 text-[13px] font-semibold text-muted">Ready to switch</h2>
              <ul className="grid gap-1.5">
                {bench.map((a, i) => (
                  <BenchRow key={a.id} account={a} index={i} h={handlers} busy={busy} onSwitch={() => switchTo(a)} onOpen={() => setDetailId(a.id)} />
                ))}
              </ul>
            </>
          )}
        </LayoutGroup>
      )}

      <AddSheet
        open={adding}
        onOpenChange={setAdding}
        defaultColor={nextColor}
        prefill={prefill}
        onCancel={() => api?.cancelSignIn()}
        onSignIn={async (name, color, email) => {
          if (!api) return;
          try {
            const a = prefill?.current ? await api.importCurrent(name, color) : await api.addAccount(name, color, email);
            await reload(api);
            setImportable((l) => l.filter((x) => x.email.toLowerCase() !== a.email.toLowerCase()));
            const s = hidden ? hideAccount(a) : a;
            showToast({ text: `Added ${s.name} (${s.email}).` });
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
        }}
        onTestNotification={async () => {
          await api?.testNotification().catch((e) => {
            throw errorText(e);
          });
        }}
        claudePath={claude === undefined ? undefined : claude.path}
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
        importable={importable.filter((i) => !(accounts ?? []).some((a) => a.email.toLowerCase() === i.email.toLowerCase()))}
        onFix={async (id) => {
          if (!api) return;
          await api.fixSetup(id).catch((e) => {
            throw errorText(e);
          });
          setIssues(await api.setupChecks());
        }}
        onAddFound={(i) => {
          setSetupOpen(false);
          openAdd({ name: i.suggestedName, email: i.email, current: i.current });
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

function Empty({ importable, hidden, onAdd, onAddFound }: { importable: Importable[]; hidden: boolean; onAdd(): void; onAddFound(i: Importable): void }) {
  return (
    <div className="grid gap-5 rounded-2xl border border-line bg-surface p-6">
      <div>
        <h2 className="text-lg font-bold tracking-tight">Add your first Claude account</h2>
        <p className="mt-1 text-[13px] text-muted">
          Rota keeps a login for each account and switches the one Claude Code uses, in the terminal, VS Code and T3 Code alike.
          Your history, skills and settings stay shared.
        </p>
      </div>
      {importable.length > 0 && (
        <div className="grid gap-2">
          <p className="text-[13px] font-semibold">Found on this computer</p>
          <p className="text-[13px] text-muted">Your current login is added as is. Others sign in fresh, so their folder keeps working on its own.</p>
          {importable.map((i) => (
            <div key={i.path} className="flex items-center gap-3 rounded-xl bg-sunken px-3 py-2.5">
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm font-semibold">{hidden ? HIDDEN : i.email}</span>
                <span className="block truncate text-xs text-muted">{i.current ? "In use now · no sign-in needed" : i.path}</span>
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
