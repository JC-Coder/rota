import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { AppWindow, Power, RefreshCw, Settings2 } from "lucide-react";
import { apiPromise, errorText, type RotaApi } from "./api";
import type { Account, Settings, Stale, Tool } from "./types";
import { TOOLS, TOOL_LABEL } from "./types";
import { Avatar, Button, Meter } from "./components";
import { betterAccount, hideAccount, loginHealth, mainLimits, noMeterText, peak, resetText, staleText, updatedText } from "./format";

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
  const sections = useMemo<Section[]>(
    () =>
      TOOLS.filter((t) => (shown ?? []).some((a) => a.tool === t)).map((tool) => ({
        tool,
        live: (shown ?? []).find((a) => a.tool === tool && a.isLive) ?? null,
        bench: (shown ?? []).filter((a) => a.tool === tool && !a.isLive),
      })),
    [shown],
  );
  const mixed = sections.length > 1;
  const lives = sections.flatMap((s) => (s.live ? [s.live] : []));
  const switchable = useMemo(() => sections.flatMap((s) => s.bench), [sections]);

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
    () => pickInsight(sections, stale, (id) => shown?.find((a) => a.id === id)?.name, switchTo, (id) => api?.openMain(`account:${id}`)),
    [sections, stale, shown, switchTo, api],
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
  const freshest = lives.map((a) => a.lastUsage?.fetchedAt).filter((t): t is number => t !== undefined);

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
          <p className="text-muted">Add your accounts in Rota to switch between them from here.</p>
          <Button variant="solid" className="justify-self-start" onClick={() => api?.openMain()}>Open Rota</Button>
        </div>
      ) : (
        <>
          {mixed && notes}
          {sections.map(({ tool, live, bench }, idx) => {
            const offset = sections.slice(0, idx).reduce((n, s) => n + s.bench.length, 0);
            return (
              <div key={tool} className={mixed && idx > 0 ? "mt-1 border-t border-line/70" : undefined}>
                {mixed && <p className="px-4 pt-3 text-[11.5px] font-semibold text-muted">{TOOL_LABEL[tool]}</p>}
                {live ? <LiveBlock account={live} onOpen={() => api?.openMain(`account:${live.id}`)} /> : (
                  <p className="px-4 pb-2 pt-4 text-[13px] text-muted">No account is in use. Pick one below.</p>
                )}

                {!mixed && notes}

                {bench.length > 0 && (
                  <ul className="grid max-h-[300px] gap-0.5 overflow-y-auto px-2 pb-1 pt-1">
                    {bench.map((a, i) => (
                      <BenchItem key={a.id} account={a} index={offset + i} busy={busy} onSwitch={() => switchTo(a)} onOpen={() => api?.openMain(`account:${a.id}`)} />
                    ))}
                  </ul>
                )}
              </div>
            );
          })}
        </>
      )}

      <footer className="mt-1 flex items-center gap-1 border-t border-line/70 px-2 py-1.5">
        {freshest.length > 0 ? (
          <button
            className="flex min-w-0 flex-1 items-center gap-1.5 rounded-md px-2 py-1 text-left text-[11.5px] text-muted hover:text-ink"
            onClick={() => api && lives.forEach((a) => refresh(api, a.id))}
            title="Check usage now"
          >
            <RefreshCw size={12} className={refreshing ? "animate-spin" : ""} />
            <span className="truncate">{refreshing ? "Checking…" : updatedText(Math.min(...freshest))}</span>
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
        <p className="text-xs text-muted">
          {noMeterText(account)}
        </p>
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
  sections: Section[],
  stale: Record<Tool, Stale | null>,
  nameOf: (id: string) => string | undefined,
  switchTo: (a: Account) => void,
  open: (id: string) => void,
): Insight | null {
  for (const { tool, live } of sections) {
    const st = stale[tool];
    if (live && st && st.count > 0) return { text: staleText(st, live, nameOf), tone: "warn" };
  }
  for (const { live, bench } of sections) {
    const better = betterAccount(live, bench);
    if (live && better) {
      return {
        text: `${live.name} is at ${Math.round(peak(live))}%. ${better.name} has more room.`,
        tone: "warn",
        action: { label: "Switch", run: () => switchTo(better) },
      };
    }
  }
  for (const { live } of sections) {
    const full = live && mainLimits(live).find((l) => l.percent >= 100 && (live.tool !== "claude" || l.kind === "session"));
    if (live && full) {
      const spent = SPENT[full.kind] ?? "allowance";
      return { text: `${live.name} has used its whole ${spent}. It ${resetText(full.resetsAt)}.`, tone: "warn" };
    }
  }
  const all = sections.flatMap((s) => (s.live ? [s.live, ...s.bench] : s.bench));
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
  for (const { live, bench } of sections) {
    const roomiest = bench.filter((a) => loginHealth(a) === "good" && a.lastUsage).sort((a, b) => peak(a) - peak(b))[0];
    if (live && roomiest && peak(roomiest) < peak(live)) {
      return { text: `If you need to switch, ${roomiest.name} has the most room (${Math.round(peak(roomiest))}% used).`, tone: "info" };
    }
  }
  return null;
}
