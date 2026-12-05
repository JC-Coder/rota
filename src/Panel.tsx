import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { AppWindow, Power, RefreshCw, Settings2 } from "lucide-react";
import { apiPromise, errorText, type RotaApi } from "./api";
import type { Account, Settings, Stale } from "./types";
import { Avatar, Button, Meter } from "./components";
import { betterAccount, hideAccount, loginHealth, mainLimits, peak, resetText, staleText, updatedText } from "./format";

const DAY = 86_400_000;

interface Insight {
  text: string;
  tone: "info" | "warn";
  action?: { label: string; run(): void };
}

/** The small window that drops from the menu bar (or pops up from the Windows tray). */
export default function Panel() {
  const [api, setApi] = useState<RotaApi | null>(null);
  const [accounts, setAccounts] = useState<Account[] | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [stale, setStale] = useState<Stale | null>(null);
  const [busy, setBusy] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [, tick] = useState(0);
  const root = useRef<HTMLDivElement>(null);

  const load = useCallback(async (a: RotaApi) => {
    const [list, prefs, st] = await Promise.all([
      a.list().catch(() => null),
      a.getSettings().catch(() => null),
      a.staleSessions().catch(() => null),
    ]);
    if (list) setAccounts(list);
    if (prefs) setSettings(prefs);
    setStale(st);
    return list;
  }, []);

  const refresh = useCallback(async (a: RotaApi, id: string) => {
    setRefreshing(true);
    await a.refreshUsage(id).catch(() => {});
    await load(a);
    setRefreshing(false);
  }, [load]);

  useEffect(() => {
    apiPromise.then((a) => {
      setApi(a);
      load(a);
    });
  }, [load]);

  useEffect(() => {
    if (!api) return;
    const offChange = api.onChange(() => load(api));
    const offShown = api.onPanelShown(async () => {
      // Opening the window focuses its first button, which would draw a focus ring.
      root.current?.focus({ preventScroll: true });
      setError(null);
      tick((n) => n + 1);
      const list = await load(api);
      const live = list?.find((a) => a.isLive);
      if (live && Date.now() - (live.lastUsage?.fetchedAt ?? 0) > 2 * 60_000) refresh(api, live.id);
    });
    return () => {
      offChange();
      offShown();
    };
  }, [api, load, refresh]);

  useEffect(() => {
    const el = document.documentElement;
    if (settings && settings.theme !== "system") el.dataset.theme = settings.theme;
    else delete el.dataset.theme;
  }, [settings]);

  // The window is as tall as its content.
  useLayoutEffect(() => {
    if (!api || !root.current) return;
    const el = root.current;
    const fit = () => api.fitPanel(Math.ceil(el.getBoundingClientRect().height));
    const ro = new ResizeObserver(fit);
    ro.observe(el);
    fit();
    return () => ro.disconnect();
  }, [api]);

  const hidden = settings?.hideDetails ?? false;
  const shown = useMemo(() => (hidden && accounts ? accounts.map(hideAccount) : accounts), [accounts, hidden]);
  const live = shown?.find((a) => a.isLive) ?? null;
  const bench = useMemo(() => (shown ?? []).filter((a) => !a.isLive), [shown]);

  const switchTo = useCallback(async (a: Account) => {
    if (!api || busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.switchTo(a.id);
      await load(api);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }, [api, busy, load]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") api?.closePanel();
      const n = Number(e.key);
      if (!e.metaKey && !e.ctrlKey && n >= 1 && n <= 9 && bench[n - 1] && loginHealth(bench[n - 1]) !== "expired") switchTo(bench[n - 1]);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [api, bench, switchTo]);

  const insight = useMemo(
    () => pickInsight(live, bench, stale, (id) => shown?.find((a) => a.id === id)?.name, switchTo, (id) => api?.openMain(`account:${id}`)),
    [live, bench, stale, shown, switchTo, api],
  );

  return (
    <div ref={root} tabIndex={-1} className="panel flex w-[340px] flex-col overflow-hidden">
      {accounts === null ? (
        <div className="grid gap-3 p-4" aria-busy>
          <div className="h-32 animate-pulse rounded-xl bg-sunken" />
          <div className="h-10 animate-pulse rounded-xl bg-sunken" />
        </div>
      ) : accounts.length === 0 ? (
        <div className="grid gap-3 p-4 text-[13px]">
          <p className="font-semibold">No accounts yet</p>
          <p className="text-muted">Add your Claude accounts in Rota to switch between them from here.</p>
          <Button variant="solid" className="justify-self-start" onClick={() => api?.openMain()}>Open Rota</Button>
        </div>
      ) : (
        <>
          {live ? <LiveBlock account={live} onOpen={() => api?.openMain(`account:${live.id}`)} /> : (
            <p className="px-4 pb-2 pt-4 text-[13px] text-muted">No account is in use. Pick one below.</p>
          )}

          {insight && (
            <div className={`mx-3 mb-1 flex items-center gap-2 rounded-lg px-3 py-2 text-[12.5px] leading-snug ${insight.tone === "warn" ? "bg-soon/12 text-ink" : "bg-sunken/80"}`} role="status">
              <p className="flex-1">{insight.text}</p>
              {insight.action && (
                <button className="shrink-0 font-bold text-ink underline-offset-2 hover:underline disabled:opacity-50" disabled={busy} onClick={insight.action.run}>
                  {insight.action.label}
                </button>
              )}
            </div>
          )}

          {error && <p className="mx-3 mb-1 rounded-lg bg-alert/10 px-3 py-2 text-[12.5px] text-alert" role="alert">{error}</p>}

          {bench.length > 0 && (
            <ul className="grid max-h-[300px] gap-0.5 overflow-y-auto px-2 pb-1 pt-1">
              {bench.map((a, i) => (
                <BenchItem key={a.id} account={a} index={i} busy={busy} onSwitch={() => switchTo(a)} onOpen={() => api?.openMain(`account:${a.id}`)} />
              ))}
            </ul>
          )}
        </>
      )}

      <footer className="mt-1 flex items-center gap-1 border-t border-line/70 px-2 py-1.5">
        {live?.lastUsage ? (
          <button
            className="flex min-w-0 flex-1 items-center gap-1.5 rounded-md px-2 py-1 text-left text-[11.5px] text-muted hover:text-ink"
            onClick={() => api && live && refresh(api, live.id)}
            title="Check usage now"
          >
            <RefreshCw size={12} className={refreshing ? "animate-spin" : ""} />
            <span className="truncate">{refreshing ? "Checking…" : updatedText(live.lastUsage.fetchedAt)}</span>
          </button>
        ) : (
          <span className="flex-1" />
        )}
        <IconButton label="Settings" onClick={() => api?.openMain("settings")}><Settings2 size={15} /></IconButton>
        <IconButton label="Quit Rota" onClick={() => api?.quit()}><Power size={15} /></IconButton>
        <Button variant="solid" className="ml-1 h-7 px-2.5 text-[12.5px]" icon={<AppWindow size={14} />} onClick={() => api?.openMain()}>
          Open Rota
        </Button>
      </footer>
    </div>
  );
}

function LiveBlock({ account, onOpen }: { account: Account; onOpen(): void }) {
  const main = mainLimits(account);
  const limits = main.length > 0 ? main : (account.lastUsage?.limits ?? []).slice(0, 2);
  return (
    <section data-color={account.color} className="grid gap-3.5 px-4 pb-3 pt-4">
      <button className="flex min-w-0 items-center gap-2.5 text-left" onClick={onOpen} title="Details">
        <Avatar account={account} size={32} />
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-2">
            <span className="truncate text-[15px] font-bold tracking-tight">{account.name}</span>
            <span className="shrink-0 rounded-full bg-acc-soft px-1.5 py-px text-[10.5px] font-semibold text-acc">In use</span>
          </span>
          <span className="block truncate text-xs text-muted">
            {account.email}
            {account.plan ? `, ${account.plan}` : ""}
          </span>
        </span>
      </button>
      {limits.length > 0 ? (
        <div className="grid gap-3">
          {limits.map((l) => <Meter key={l.kind} limit={l} />)}
        </div>
      ) : (
        <p className="text-xs text-muted">Usage shows up once Claude Code has renewed this login.</p>
      )}
    </section>
  );
}

function BenchItem({ account, index, busy, onSwitch, onOpen }: { account: Account; index: number; busy: boolean; onSwitch(): void; onOpen(): void }) {
  const health = loginHealth(account);
  const [session, week] = mainLimits(account);
  return (
    <li data-color={account.color} className="flex items-center gap-2.5 rounded-lg px-2 py-1.5 hover:bg-sunken/70">
      <button className="flex min-w-0 flex-1 items-center gap-2.5 text-left" onClick={onOpen} title="Details">
        <Avatar account={account} size={24} />
        <span className="min-w-0 flex-1 truncate text-[13px] font-semibold">{account.name}</span>
        {health === "expired" ? (
          <span className="shrink-0 text-[11.5px] font-semibold text-alert">Signed out</span>
        ) : (
          <span className="grid w-16 shrink-0 gap-1" aria-label="Usage">
            {session && <Meter limit={session} size="sm" />}
            {week && <Meter limit={week} size="sm" />}
          </span>
        )}
      </button>
      {health === "expired" ? (
        <Button className="h-7 px-2.5 text-[12px]" onClick={onOpen}>Sign in</Button>
      ) : (
        <Button variant="outline" className="h-7 px-2.5 text-[12px]" disabled={busy} onClick={onSwitch} title={index < 9 ? `Switch (${index + 1})` : "Switch"}>
          Switch
        </Button>
      )}
    </li>
  );
}

function IconButton({ label, onClick, children }: { label: string; onClick(): void; children: React.ReactNode }) {
  return (
    <button onClick={onClick} aria-label={label} title={label} className="grid size-7 place-items-center rounded-md text-muted hover:bg-sunken hover:text-ink">
      {children}
    </button>
  );
}

/** The one thing most worth knowing right now, most urgent first. */
function pickInsight(
  live: Account | null,
  bench: Account[],
  stale: Stale | null,
  nameOf: (id: string) => string | undefined,
  switchTo: (a: Account) => void,
  open: (id: string) => void,
): Insight | null {
  if (live && stale && stale.count > 0) return { text: staleText(stale, live, nameOf), tone: "warn" };
  const better = betterAccount(live, bench);
  if (live && better) {
    return {
      text: `${live.name} is at ${Math.round(peak(live))}%. ${better.name} has more room.`,
      tone: "warn",
      action: { label: "Switch", run: () => switchTo(better) },
    };
  }
  const session = live && mainLimits(live).find((l) => l.kind === "session");
  if (live && session && session.percent >= 100) {
    return { text: `${live.name} has used its whole session. It ${resetText(session.resetsAt)}.`, tone: "warn" };
  }
  const all = live ? [live, ...bench] : bench;
  const expired = all.find((a) => loginHealth(a) === "expired");
  if (expired) {
    return { text: `${expired.name} is signed out.`, tone: "warn", action: { label: "Sign in", run: () => open(expired.id) } };
  }
  const soon = all.find((a) => loginHealth(a) === "soon");
  if (soon?.refreshExpiresAt) {
    const days = Math.max(1, Math.ceil((soon.refreshExpiresAt - Date.now()) / DAY));
    return {
      text: `${soon.name} needs a new sign-in within ${days} ${days === 1 ? "day" : "days"}.`,
      tone: "info",
      action: { label: "Sign in", run: () => open(soon.id) },
    };
  }
  const roomiest = bench.filter((a) => loginHealth(a) === "good" && a.lastUsage).sort((a, b) => peak(a) - peak(b))[0];
  if (live && roomiest && peak(roomiest) < peak(live)) {
    return { text: `If you need to switch, ${roomiest.name} has the most room (${Math.round(peak(roomiest))}% used).`, tone: "info" };
  }
  return null;
}
