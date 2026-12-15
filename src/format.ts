import type { Account, Stale, Usage, UsageLimit } from "./types";
import { TOOL_TEXT } from "./tools";

const DAY = 86_400_000;

export const HIDDEN = "********";

export function hideAccount(a: Account): Account {
  return { ...a, name: HIDDEN, email: HIDDEN, orgName: a.orgName && HIDDEN };
}

export function limitLabel(l: UsageLimit): string {
  switch (l.kind) {
    case "session":
      return "This session";
    case "weekly_all":
      return "This week";
    case "weekly_opus":
      return "Opus this week";
    case "weekly_sonnet":
      return "Sonnet this week";
    case "weekly_scoped":
      return "Model limit this week";
    case "grok_weekly":
      return "This week";
    case "grok_monthly":
      return "This month";
    case "grok_usage":
      return "Usage";
    case "codex_5h":
      return "5-hour";
    case "codex_weekly":
      return "Weekly";
    case "codex_monthly":
      return "Monthly";
    case "codex_usage":
      return "Usage";
    default:
      return l.kind.replace(/_/g, " ").replace(/^\w/, (c) => c.toUpperCase());
  }
}

export function resetText(iso?: string | null, now = Date.now()): string {
  if (!iso) return "";
  const t = new Date(iso).getTime();
  const ms = t - now;
  if (ms <= 0) return "resetting now";
  const mins = Math.round(ms / 60_000);
  if (mins < 60) return `resets in ${mins}m`;
  const h = Math.floor(mins / 60);
  if (h < 24) return `resets in ${h}h ${mins % 60}m`;
  const d = new Date(t);
  const day = d.toLocaleDateString(undefined, { weekday: "short" });
  const time = d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  return `resets ${day} ${time}`;
}

export type Health = "good" | "soon" | "expired";

export function loginHealth(a: Account, now = Date.now()): Health {
  const t = a.refreshExpiresAt;
  if (t == null) return "good";
  if (t <= now) return "expired";
  if (t - now < 5 * DAY) return "soon";
  return "good";
}

export function loginText(a: Account, now = Date.now()): string {
  if (a.tool === "antigravity" && !a.isLive) return "Saved in agy-auth";
  const t = a.refreshExpiresAt;
  if (t == null) return "Signed in";
  const days = (t - now) / DAY;
  if (days <= 0) return "Login expired. Sign in again to use it.";
  const date = new Date(t).toLocaleDateString(undefined, { month: "short", day: "numeric" });
  if (days < 1) return `Login expires today. Sign in again before ${date}.`;
  const n = Math.floor(days);
  return `Login good for ${n} ${n === 1 ? "day" : "days"} (until ${date})`;
}

export function mainLimits(a: Account): UsageLimit[] {
  const ls = a.lastUsage?.limits ?? [];
  if (a.tool === "grok") return ls.slice(0, 1);
  if (a.tool === "antigravity") return [...ls].sort((a, b) => b.percent - a.percent).slice(0, 2);
  if (a.tool === "codex") return ls.slice(0, 2);
  const session = ls.find((l) => l.kind === "session");
  const week = ls.find((l) => l.kind === "weekly_all");
  return [session, week].filter(Boolean) as UsageLimit[];
}

/** The tightest limit, used to rank accounts and to warn. */
export function peak(a: Account): number {
  return Math.max(0, ...(a.lastUsage?.limits ?? []).map((l) => l.percent));
}

export function dateText(ms: number): string {
  return new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
}

export function updatedText(ms: number, now = Date.now()): string {
  const mins = Math.floor((now - ms) / 60_000);
  if (mins < 1) return "Updated just now";
  if (mins < 60) return `Updated ${mins} min ago`;
  const h = Math.floor(mins / 60);
  return h < 24 ? `Updated ${h} h ago` : `Updated ${dateText(ms)}`;
}

export function groupLabel(group: string): string {
  if (group === "session") return "Session";
  if (group === "weekly") return "Weekly";
  if (group === "monthly") return "Monthly";
  return group.replace(/_/g, " ").replace(/^\w/, (c) => c.toUpperCase());
}

const plural = (n: number, one: string, many = `${one}s`) => (n === 1 ? one : many);

/** The meters a Codex reset puts back to 100%. */
const RESET_KINDS = ["codex_5h", "codex_weekly", "codex_monthly"];

/** "2 resets · next expires 20 Dec", or null when there are none. */
export function resetsText(u?: Usage | null): string | null {
  const r = u?.resetCredits;
  if (!r || r.available <= 0) return null;
  const count = `${r.available} ${plural(r.available, "reset")}`;
  const next = r.expires[0] ? new Date(r.expires[0]) : null;
  if (!next || Number.isNaN(next.getTime())) return count;
  const date = next.toLocaleDateString(undefined, { day: "numeric", month: "short" });
  return `${count} · ${r.available === 1 ? "expires" : "next expires"} ${date}`;
}

/** A reset only does something once a covered limit is more than 20% used. */
export function canUseReset(u?: Usage | null): boolean {
  if (!u || (u.resetCredits?.available ?? 0) <= 0) return false;
  return u.limits.some((l) => RESET_KINDS.includes(l.kind) && l.percent > 20);
}

/** What a running session of the tool is called: "Claude" sessions, "Grok Build" sessions. */
export function sessionName(tool: Account["tool"]): string {
  return TOOL_TEXT[tool].session;
}

/** The quiet line shown where an account has no meter. */
export function noMeterText(a: Account): string {
  return TOOL_TEXT[a.tool].noMeter(!!a.lastUsage, !!a.orgName);
}

/** "2 Claude sessions are still on Work (VS Code 2). Restart them to use Personal." */
export function staleText(st: Stale, live: Account, nameOf: (id: string) => string | undefined): string {
  const on = (st.accountId && nameOf(st.accountId)) || "the account from before";
  const where = st.apps.map((a) => (st.apps.length === 1 && a.count === 1 ? a.app : `${a.app} ${a.count}`)).join(", ");
  const n = st.count;
  return `${n} ${sessionName(live.tool)} ${plural(n, "session is", "sessions are")} still on ${on} (${where}). Restart ${plural(n, "it", "them")} to use ${live.name}.`;
}

/** An idle account worth switching to: the live one is nearly out and this one has room. */
export function betterAccount(live: Account | null, bench: Account[]): Account | null {
  if (!live || peak(live) < 85) return null;
  const best = bench.filter((a) => loginHealth(a) !== "expired" && a.lastUsage).sort((a, b) => peak(a) - peak(b))[0];
  return best && peak(best) < 60 ? best : null;
}
