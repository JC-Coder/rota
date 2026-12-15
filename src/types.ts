export interface UsageLimit {
  kind: string;
  group: string;
  percent: number;
  severity?: string | null;
  resetsAt?: string | null;
}

export interface Usage {
  limits: UsageLimit[];
  extraUsageEnabled: boolean;
  fetchedAt: number;
  /** Codex's banked resets. Missing for other tools and older saved usage. */
  resetCredits?: ResetCredits | null;
}

export interface ResetCredits {
  available: number;
  /** When each available reset runs out, ISO 8601, soonest first. Can be empty. */
  expires: string[];
}

export type Tool = "claude" | "grok" | "codex" | "antigravity";
export const TOOLS: Tool[] = ["claude", "grok", "codex", "antigravity"];
export const TOOL_LABEL: Record<Tool, string> = { claude: "Claude Code", grok: "Grok Build", codex: "Codex", antigravity: "Antigravity" };

export interface Account {
  id: string;
  tool: Tool;
  name: string;
  color: AccountColor;
  accountUuid: string;
  email: string;
  orgName?: string | null;
  plan?: string | null;
  loginExpiresAt?: number | null;
  refreshExpiresAt?: number | null;
  lastUsage?: Usage | null;
  addedAt: number;
  isLive: boolean;
}

export const COLORS = ["teal", "violet", "amber", "rose", "sky", "lime", "orange", "fuchsia"] as const;
export type AccountColor = (typeof COLORS)[number];

export interface Importable {
  path: string;
  email: string;
  suggestedName: string;
  /** The login the tool uses now; added as is, without signing in. */
  current: boolean;
  tool: Tool;
}

export type SyncOutcome =
  | { kind: "unchanged" }
  | { kind: "saved"; accountId: string }
  | { kind: "restored"; fromId: string; toId: string }
  | { kind: "unknownLogin"; email: string; tool: Tool };

export interface SetupIssue {
  id: string;
  app: string;
  title: string;
  detail: string;
  fixable: boolean;
  ignorable: boolean;
}

export type Theme = "system" | "light" | "dark";

export interface Settings {
  theme: Theme;
  usageCheckMinutes: number;
  notifyUsage: boolean;
  usageThreshold: number;
  notifyLimit: boolean;
  notifyLogin: boolean;
  /** Accelerator such as "Alt+Shift+R"; empty means off. */
  shortcut: string;
  hideDetails: boolean;
  ignoreAccountDialogCheck: boolean;
}

export interface ToolStatus {
  /** Where the tool was found, or null when it isn't installed (or can't be found). */
  path: string | null;
}

export interface AppCount {
  app: string;
  count: number;
}

/** Sessions of one tool still on an account other than the one in use. */
export interface Stale {
  count: number;
  /** The account they're on, when they all share one. */
  accountId: string | null;
  apps: AppCount[];
}

/** A folder from the old one-folder-per-account setup (`~/.claude-acc-*`). */
export interface OldFolder {
  path: string;
  email: string | null;
  inRota: boolean;
  usedBy: string[];
  removable: boolean;
}

export interface UpdateInfo {
  version: string;
  notes: string | null;
}
