// Fake data so the UI runs in a plain browser for design review (`pnpm dev`).
import type { RotaApi } from "./api";
import type { Account, OldFolder, Settings, SetupIssue, SyncOutcome, Tool } from "./types";

const now = Date.now();
const H = 3_600_000;
const D = 24 * H;
const iso = (ms: number) => new Date(ms).toISOString();
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

const PLAN: Record<Tool, string> = { claude: "Pro", grok: "SuperGrok", codex: "Plus", antigravity: "Google" };

let accounts: Account[] = [
  {
    id: "a1", tool: "claude", name: "Work", color: "teal", accountUuid: "4f6d2a1e-8c3b-4e57-9a0d-2b7c5e19f3a8", email: "sam@northwind.dev",
    orgName: "Northwind", plan: "Team Premium", loginExpiresAt: now + 7 * H,
    refreshExpiresAt: now + 25 * D, addedAt: now - 5 * D, isLive: true,
    lastUsage: { extraUsageEnabled: false, fetchedAt: now, limits: [
      { kind: "session", group: "session", percent: 64, resetsAt: iso(now + 2.2 * H) },
      { kind: "weekly_all", group: "weekly", percent: 37, resetsAt: iso(now + 4.1 * D) },
      { kind: "weekly_scoped", group: "weekly", percent: 17, resetsAt: iso(now + 4.1 * D) },
    ] },
  },
  {
    id: "a2", tool: "claude", name: "Personal", color: "violet", accountUuid: "bd0941ad-c75c-4044-9b24-b907059e5beb", email: "sam.lee@gmail.com",
    orgName: null, plan: "Team", loginExpiresAt: now + 7.5 * H, refreshExpiresAt: now + 18.8 * D,
    addedAt: now - 4 * D, isLive: false,
    lastUsage: { extraUsageEnabled: false, fetchedAt: now, limits: [
      { kind: "session", group: "session", percent: 0, resetsAt: iso(now + 3.4 * H) },
      { kind: "weekly_all", group: "weekly", percent: 12, resetsAt: iso(now + 6.9 * D) },
    ] },
  },
  {
    id: "a3", tool: "claude", name: "Side projects", color: "amber", accountUuid: "7a2e9c44-1f0b-4d3e-8e6a-55c1d0b2a9f7", email: "joe.builds@gmail.com",
    orgName: null, plan: "Max 20x", loginExpiresAt: now - H, refreshExpiresAt: now + 3 * D,
    addedAt: now - 27 * D, isLive: false,
    lastUsage: { extraUsageEnabled: true, fetchedAt: now, limits: [
      { kind: "session", group: "session", percent: 93, resetsAt: iso(now + 0.6 * H) },
      { kind: "weekly_all", group: "weekly", percent: 71, resetsAt: iso(now + 1.5 * D) },
    ] },
  },
  {
    id: "x1", tool: "codex", name: "Codex work", color: "lime", accountUuid: "5c1d8e93-2a47-4b60-9f3e-71d0a8b4c256", email: "sam@northwind.dev",
    orgName: "Northwind", plan: "Plus", loginExpiresAt: now + 6 * H, refreshExpiresAt: now + 8 * D,
    addedAt: now - 2 * D, isLive: true,
    lastUsage: { extraUsageEnabled: false, fetchedAt: now, resetCredits: { available: 2, expires: [iso(now + 6 * D), iso(now + 20 * D)] }, limits: [
      { kind: "codex_5h", group: "session", percent: 58, resetsAt: iso(now + 3.1 * H) },
      { kind: "codex_weekly", group: "weekly", percent: 24, resetsAt: iso(now + 5.2 * D) },
    ] },
  },
  {
    id: "x2", tool: "codex", name: "Codex personal", color: "orange", accountUuid: "a97f0b36-4d18-4e2c-8b55-c3e6120d9f47", email: "sam.lee@gmail.com",
    orgName: null, plan: "Go", loginExpiresAt: now + 5 * H, refreshExpiresAt: now + 9 * D,
    addedAt: now - D, isLive: false,
    lastUsage: { extraUsageEnabled: false, fetchedAt: now, limits: [
      { kind: "codex_monthly", group: "monthly", percent: 31, resetsAt: iso(now + 19 * D) },
    ] },
  },
  {
    id: "g1", tool: "grok", name: "Grok work", color: "sky", accountUuid: "0b6e3f52-71d4-4c8a-b1e9-3a5d7c902e14", email: "sam@northwind.dev",
    orgName: "Northwind", plan: "SuperGrok", loginExpiresAt: now + 0.9 * H, refreshExpiresAt: null,
    addedAt: now - 3 * D, isLive: true,
    lastUsage: { extraUsageEnabled: true, fetchedAt: now, limits: [
      { kind: "grok_weekly", group: "weekly", percent: 46, resetsAt: iso(now + 3.2 * D) },
    ] },
  },
  {
    id: "g2", tool: "grok", name: "Grok personal", color: "rose", accountUuid: "e8a41c07-5b92-4f36-8d70-b2c6a9f1d385", email: "sam.lee@gmail.com",
    orgName: null, plan: "SuperGrok", loginExpiresAt: now + 0.4 * H, refreshExpiresAt: null,
    addedAt: now - 2 * D, isLive: false,
    lastUsage: { extraUsageEnabled: false, fetchedAt: now, limits: [
      { kind: "grok_weekly", group: "weekly", percent: 12, resetsAt: iso(now + 5.6 * D) },
    ] },
  },
  {
    id: "ag1", tool: "antigravity", name: "Work", color: "teal", accountUuid: "ag1", email: "sam@northwind.dev",
    orgName: null, plan: "Google", loginExpiresAt: null, refreshExpiresAt: null, addedAt: now - 3 * D, isLive: true,
    lastUsage: { extraUsageEnabled: false, fetchedAt: now, limits: [
      { kind: "Gemini 4 Carbon (High)", group: "All Models", percent: 63 },
      { kind: "Claude Opus 5.5 (High)", group: "All Models", percent: 38 },
      { kind: "Gemini 4 Neon (Medium)", group: "All Models", percent: 19 },
    ] },
  },
  {
    id: "ag2", tool: "antigravity", name: "Personal", color: "violet", accountUuid: "ag2", email: "sam@example.com",
    orgName: null, plan: "Google", loginExpiresAt: null, refreshExpiresAt: null, addedAt: now - D, isLive: false,
    lastUsage: { extraUsageEnabled: false, fetchedAt: now, limits: [
      { kind: "Gemini 4 Carbon (High)", group: "All Models", percent: 12 },
      { kind: "Claude Opus 5.5 (High)", group: "All Models", percent: 8 },
    ] },
  },
];

let issues: SetupIssue[] = [
  { id: "editor:Code", app: "VS Code", title: "VS Code is pinned to one account", fixable: true, ignorable: false,
    detail: "Its Claude extension uses C:\\Users\\you\\.claude-acc-work instead of the default folder. Fixing removes that setting (a backup is kept). Reload the window afterwards." },
  { id: "t3", app: "T3 Code", title: "T3 Code has its own per-account Claude providers", fixable: false, ignorable: false,
    detail: "Claude Work keeps its own login and won't follow Rota. Pick the plain Claude provider in T3 Code to use whichever account Rota has switched to." },
  { id: "claude:account-dialog", app: "Claude Code", title: "Claude Code stops open conversations after a switch", fixable: true, ignorable: true,
    detail: "Claude Code won't continue a conversation that started on another account. Fixing adds CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG to ~/.claude/settings.json (a backup is kept), so conversations carry on after a switch and their earlier messages are sent under the account in use. It applies to sessions started afterwards, so reload VS Code windows." },
];

let folders: OldFolder[] = [
  { path: "C:\\Users\\you\\.claude-acc-work", email: "sam@northwind.dev", inRota: true, usedBy: [], removable: true },
  { path: "C:\\Users\\you\\.claude-acc-client", email: "you@client.com", inRota: false, usedBy: [], removable: false },
  { path: "C:\\Users\\you\\.claude-acc-personal", email: "sam.lee@gmail.com", inRota: true, usedBy: ["VS Code"], removable: false },
];
let switchedAway = false;

const changeSubs = new Set<() => void>();
const syncSubs = new Set<(o: SyncOutcome) => void>();
const notify = () => changeSubs.forEach((f) => f());
let cancelled = false;
let autostart = false;
let settings: Settings = {
  theme: "system", usageCheckMinutes: 5, notifyUsage: true, usageThreshold: 80,
  notifyLimit: true, notifyLogin: true, shortcut: "", hideDetails: false,
  ignoreAccountDialogCheck: false,
};

export const mockApi: RotaApi = {
  async list() {
    await wait(150);
    return structuredClone(accounts);
  },
  async switchTo(id) {
    await wait(120);
    const tool = accounts.find((a) => a.id === id)!.tool;
    const from = accounts.find((a) => a.isLive && a.tool === tool)?.id;
    accounts = accounts.map((a) => (a.tool === tool ? { ...a, isLive: a.id === id } : a));
    switchedAway = tool === "claude" && from !== undefined && from !== id ? true : switchedAway;
    return structuredClone(accounts.find((a) => a.id === id)!);
  },
  async addAccount(tool, name, color, email) {
    cancelled = false;
    await wait(2600);
    if (cancelled) throw "sign-in didn't finish: cancelled";
    const a: Account = {
      id: crypto.randomUUID(), tool, name: name || email.split("@")[0] || "New account", color,
      accountUuid: crypto.randomUUID(), email: email || "new.person@example.com", plan: PLAN[tool],
      orgName: null, loginExpiresAt: Date.now() + 8 * H, refreshExpiresAt: Date.now() + 30 * D,
      addedAt: Date.now(), isLive: false, lastUsage: null,
    };
    if (tool === "antigravity") {
      accounts = accounts.map((x) => x.tool === tool ? { ...x, isLive: false } : x);
      a.isLive = true;
      a.refreshExpiresAt = null;
    }
    accounts = [...accounts, a];
    return a;
  },
  async importCurrent(tool, name, color) {
    await wait(300);
    const email = "sam.k@outlook.com";
    const a: Account = {
      id: crypto.randomUUID(), tool, name: name || email.split("@")[0], color, accountUuid: crypto.randomUUID(),
      email, plan: PLAN[tool], orgName: null, loginExpiresAt: Date.now() + 8 * H, refreshExpiresAt: Date.now() + 30 * D,
      addedAt: Date.now(), isLive: true, lastUsage: null,
    };
    accounts = [...accounts.map((x) => (x.tool === tool ? { ...x, isLive: false } : x)), a];
    return a;
  },
  async cancelSignIn() {
    cancelled = true;
  },
  async relink(id) {
    await wait(2000);
    accounts = accounts.map((a) => (a.id === id ? { ...a, refreshExpiresAt: a.tool === "grok" ? null : Date.now() + 30 * D } : a));
    return structuredClone(accounts.find((a) => a.id === id)!);
  },
  async update(id, name, color) {
    accounts = accounts.map((a) => (a.id === id ? { ...a, name: name ?? a.name, color: color ?? a.color } : a));
    return structuredClone(accounts.find((a) => a.id === id)!);
  },
  async remove(id, signOut) {
    if (signOut && !accounts.find((a) => a.id === id)?.isLive) throw new Error("The active login changed.");
    accounts = accounts.filter((a) => a.id !== id);
  },
  async refreshUsage() {
    await wait(400);
    notify();
  },
  async useReset(id) {
    await wait(600);
    const u = accounts.find((a) => a.id === id)?.lastUsage;
    const r = u?.resetCredits;
    if (!u || !r || r.available <= 0) return "No resets left";
    const left = r.available - 1;
    u.resetCredits = left > 0 ? { available: left, expires: r.expires.slice(1) } : null;
    u.limits = u.limits.map((l) => ({ ...l, percent: 0 }));
    notify();
    return "Limits back to 100%";
  },
  async findImportable() {
    return [
      { path: "C:\\Users\\you\\.claude", email: "sam.k@outlook.com", suggestedName: "", current: true, tool: "claude" },
      { path: "C:\\Users\\you\\.claude-acc-client", email: "you@client.com", suggestedName: "client", current: false, tool: "claude" },
    ];
  },
  async setupChecks() {
    const hasClaude = accounts.some((a) => a.tool === "claude");
    return settings.ignoreAccountDialogCheck || !hasClaude
      ? issues.filter((i) => i.id !== "claude:account-dialog")
      : issues;
  },
  async fixSetup(id) {
    await wait(300);
    issues = issues.filter((i) => i.id !== id);
  },
  async autostartEnabled() {
    return autostart;
  },
  async setAutostart(on) {
    autostart = on;
  },
  async claudeStatus() {
    return { path: new URLSearchParams(location.search).has("noclaude") ? null : "/opt/homebrew/bin/claude" };
  },
  async grokStatus() {
    return { path: new URLSearchParams(location.search).has("nogrok") ? null : "/Users/you/.grok/bin/grok" };
  },
  async antigravityStatus() {
    return { path: "/usr/local/bin/agy" };
  },
  async codexStatus() {
    return { path: new URLSearchParams(location.search).has("nocodex") ? null : "/opt/homebrew/bin/codex" };
  },
  async getSettings() {
    return { ...settings };
  },
  async saveSettings(s) {
    settings = { ...s };
    return { ...settings };
  },
  async testNotification() {},
  async staleSessions(tool: Tool) {
    const live = accounts.find((a) => a.isLive && a.tool === tool);
    if (tool !== "claude" || !switchedAway || !live) return { count: 0, accountId: null, apps: [] };
    const other = accounts.find((a) => !a.isLive && a.tool === tool)!;
    return { count: 3, accountId: other.id, apps: [{ app: "VS Code", count: 2 }, { app: "Terminal", count: 1 }] };
  },
  async oldFolders() {
    await wait(200);
    return structuredClone(folders);
  },
  async trashFolder(path) {
    await wait(300);
    folders = folders.filter((f) => f.path !== path);
  },
  async openMain(target) {
    if (target) sessionStorage.setItem("rota.openTarget", target);
    location.assign("/");
  },
  async closePanel() {},
  async fitPanel() {},
  async quit() {},
  async windowGlass() {
    return false;
  },
  async appVersion() {
    return "0.6.0";
  },
  async updateStatus() {
    return null;
  },
  async checkUpdate() {
    await wait(800);
    return null;
  },
  async installUpdate() {
    await wait(1500);
  },
  onUpdate() {
    return () => {};
  },
  onOpenTarget(cb) {
    const target = sessionStorage.getItem("rota.openTarget");
    if (target) {
      sessionStorage.removeItem("rota.openTarget");
      cb(target);
    }
    return () => {};
  },
  onPanelShown() {
    return () => {};
  },
  onChange(cb) {
    changeSubs.add(cb);
    return () => changeSubs.delete(cb);
  },
  onSync(cb) {
    syncSubs.add(cb);
    // Show the "old session switched back" notice once, a few seconds in.
    const t = setTimeout(() => cb({ kind: "restored", fromId: "a2", toId: "a1" }), 6000);
    return () => {
      clearTimeout(t);
      syncSubs.delete(cb);
    };
  },
};
