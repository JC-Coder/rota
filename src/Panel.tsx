import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ArrowUpRight, Plus, Power, RefreshCw, Settings2 } from "lucide-react";
import { apiPromise, errorText, type RotaApi } from "./api";
import type { Account, Settings, Stale, Tool } from "./types";
import { Providers, useProviders, ProviderLogo } from "./Providers";
import { TOOLS, TOOL_LABEL } from "./types";
import { Avatar, Button, InUse, Meter } from "./components";
import { betterAccount, hideAccount, loginHealth, mainLimits, noMeterText, peak, resetText, resetsText, staleText, updatedText } from "./format";

const DAY = 86_400_000;

const SPENT: Record<string, string> = {
  session: "session",
  codex_5h: "session",
  grok_weekly: "week",
  codex_weekly: "week",
  grok_monthly: "month",
  codex_monthly: "month",
};

interface Section {
  tool: Tool;
  live: Account | null;
  bench: Account[];
}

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
  const [stale, setStale] = useState<Record<Tool, Stale | null>>(Object.fromEntries(TOOLS.map((t) => [t, null])) as Record<Tool, Stale | null>);
  const [busy, setBusy] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [, tick] = useState(0);
  const root = useRef<HTMLDivElement>(null);

  const load = useCallback(async (a: RotaApi) => {
    const [list, prefs, ...found] = await Promise.all([
      a.list().catch(() => null),
      a.getSettings().catch(() => null),
      ...TOOLS.map((t) => a.staleSessions(t).catch(() => null)),
    ]);
    if (list) setAccounts(list);
    if (prefs) setSettings(prefs);
    setStale(Object.fromEntries(TOOLS.map((t, i) => [t, found[i]])) as Record<Tool, Stale | null>);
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
      for (const live of list?.filter((a) => a.isLive) ?? []) {
        if (Date.now() - (live.lastUsage?.fetchedAt ?? 0) > 2 * 60_000) refresh(api, live.id);
      }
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
  const providers = useProviders(shown);
  const { selected } = providers;
  const live = selected?.live;
  const switchable = selected?.bench ?? [];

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
      if (!e.metaKey && !e.ctrlKey && n >= 1 && n <= 9 && switchable[n - 1] && loginHealth(switchable[n - 1]) !== "expired") switchTo(switchable[n - 1]);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [api, switchable, switchTo]);

  const insight = useMemo(
    () => selected && pickInsight(selected, stale, (id) => shown?.find((a) => a.id === id)?.name, switchTo, (id) => api?.openMain(`account:${id}`)),
    [selected, stale, shown, switchTo, api],
  );

  const notes = (
    <>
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
    </>
  );
  const fetchedAt = live?.lastUsage?.fetchedAt;

  return (
    <div ref={root} tabIndex={-1} className="panel flex max-h-[720px] w-[340px] flex-col overflow-hidden">
      {accounts === null ? (
        <div className="grid gap-3 p-4" aria-busy>
          <div className="h-32 animate-pulse rounded-xl bg-sunken" />
          <div className="h-10 animate-pulse rounded-xl bg-sunken" />
        </div>
      ) : accounts.length === 0 ? (
        <div className="grid gap-3 p-4 text-[13px]">
          <p className="font-semibold">No accounts yet</p>
          <p className="text-muted">Add your accounts in Rota to switch between them from here.</p>
          <Button variant="solid" className="justify-self-start" onClick={() => api?.openMain()}>Open Rota</Button>
        </div>
      ) : (
        <>
          <header className="mx-4 flex items-center justify-between gap-7 border-b border-line py-4">
            <Providers {...providers} threshold={settings?.usageThreshold} panel />
            {providers.sections.length === 1 && (
              <span className="flex items-center gap-2 px-1 text-xs font-bold"><ProviderLogo tool={selected.tool} />{TOOL_LABEL[selected.tool]}</span>
            )}
            <IconButton label={`Add ${TOOL_LABEL[selected.tool]} account`} onClick={() => api?.openMain(`add:${selected.tool}`)}><Plus size={17} /></IconButton>
          </header>
          {live ? <LiveBlock account={live} onOpen={() => api?.openMain(`account:${live.id}`)} /> : (
            <p className="px-4 pb-2 pt-4 text-[13px] text-muted">No account is in use. Pick one below.</p>
          )}
          {notes}
          {switchable.length > 0 && (
            <ul key={selected.tool} className="grid max-h-[300px] overflow-y-auto px-2 py-1">
              {switchable.map((a, i) => (
                <BenchItem key={a.id} account={a} index={i} busy={busy} onSwitch={() => switchTo(a)} onOpen={() => api?.openMain(`account:${a.id}`)} />
              ))}
            </ul>
          )}
        </>
      )}

      <footer className="group mx-4 mt-1 flex shrink-0 items-center gap-1 border-t border-line py-2">
        {live && fetchedAt ? (
          <button
            className="flex min-w-0 flex-1 items-center gap-2.5 rounded-md py-1 text-left text-[11.5px] text-muted hover:text-ink"
            onClick={() => api && refresh(api, live.id)}
            title="Check usage now"
          >
            <RefreshCw size={12} className={refreshing ? "animate-spin" : ""} />
            <span className="truncate">{refreshing ? "Checking…" : updatedText(fetchedAt)}</span>
          </button>
        ) : (
          <span className="flex-1" />
        )}
        <div className="pointer-events-none flex opacity-0 transition-opacity focus-within:pointer-events-auto focus-within:opacity-100 group-hover:pointer-events-auto group-hover:opacity-100">
          <IconButton label="Settings" onClick={() => api?.openMain("settings")}><Settings2 size={15} /></IconButton>
          <IconButton label="Quit Rota" onClick={() => api?.quit()}><Power size={15} /></IconButton>
        </div>
        <button className="flex items-center gap-1 py-1 text-[13px] font-bold hover:underline" onClick={() => api?.openMain()}>
          Open Rota <ArrowUpRight size={14} strokeWidth={2.5} />
        </button>
      </footer>
    </div>
  );
}

function LiveBlock({ account, onOpen }: { account: Account; onOpen(): void }) {
  const main = mainLimits(account);
  const limits = main.length > 0 ? main : (account.lastUsage?.limits ?? []).slice(0, 2);
  const resets = resetsText(account.lastUsage);
  return (
    <section data-color={account.color} className="grid gap-4 px-4 pb-4 pt-5">
      <button className="flex min-w-0 items-center gap-2.5 text-left" onClick={onOpen} title="Details">
        <Avatar account={account} size={33} />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-[15px] font-bold">{account.name}</span>
          {account.plan && <span className="block truncate text-xs text-muted">{account.plan}</span>}
        </span>
        <InUse />
      </button>
      {limits.length > 0 ? (
        <div className="grid gap-4">
          {limits.map((l) => <Meter key={l.kind} limit={l} />)}
        </div>
      ) : (
        <p className="text-xs text-muted">
          {noMeterText(account)}
        </p>
      )}
      {resets && <p className="text-xs text-muted">{resets}</p>}
    </section>
  );
}

function BenchItem({ account, index, busy, onSwitch, onOpen }: { account: Account; index: number; busy: boolean; onSwitch(): void; onOpen(): void }) {
  const health = loginHealth(account);
  return (
    <li className="flex items-center gap-2.5 rounded-lg px-2 py-1 hover:bg-sunken/70">
      <button className="flex min-w-0 flex-1 items-center gap-2.5 text-left" onClick={onOpen} title="Details">
        <Avatar account={account} size={33} />
        <span className="flex-1 truncate text-[13px]">{account.name}</span>
        {health === "expired" && <span className="shrink-0 text-xs text-alert">Signed out</span>}
      </button>
      {health === "expired" ? (
        <button className="px-3 py-1.5 text-[13px] hover:underline" onClick={onOpen}>Sign in</button>
      ) : (
        <button className="px-3 py-1.5 text-[13px] hover:underline disabled:opacity-50" disabled={busy} onClick={onSwitch} title={index < 9 ? `Switch (${index + 1})` : "Switch"}>
          Switch
        </button>
      )}
    </li>
  );
}

function IconButton({ label, onClick, children }: { label: string; onClick(): void; children: React.ReactNode }) {
  return (
    <button onClick={onClick} aria-label={label} title={label} className="grid size-7 place-items-center rounded-md hover:bg-sunken">
      {children}
    </button>
  );
}

/** The one thing most worth knowing right now, most urgent first. */
function pickInsight(
  { tool, live, bench }: Section,
  stale: Record<Tool, Stale | null>,
  nameOf: (id: string) => string | undefined,
  switchTo: (a: Account) => void,
  open: (id: string) => void,
): Insight | null {
  const st = stale[tool];
  if (live && st && st.count > 0) return { text: staleText(st, live, nameOf), tone: "warn" };
  const better = betterAccount(live, bench);
  if (live && better) {
    return {
      text: `${live.name} is at ${Math.round(peak(live))}%. ${better.name} has more room.`,
      tone: "warn",
      action: { label: "Switch", run: () => switchTo(better) },
    };
  }
  const full = live && mainLimits(live).find((l) => l.percent >= 100 && (live.tool !== "claude" || l.kind === "session"));
  if (live && full) {
    const spent = SPENT[full.kind] ?? "allowance";
    return { text: `${live.name} has used its whole ${spent}. It ${resetText(full.resetsAt)}.`, tone: "warn" };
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
  return null;
}
