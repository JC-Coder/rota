import type { Account, AccountColor, Importable, OldFolder, Settings, SetupIssue, Stale, SyncOutcome, Tool, ToolStatus, UpdateInfo } from "./types";

export interface RotaApi {
  list(): Promise<Account[]>;
  switchTo(id: string): Promise<Account>;
  addAccount(tool: Tool, name: string, color: AccountColor, email: string): Promise<Account>;
  importCurrent(tool: Tool, name: string, color: AccountColor): Promise<Account>;
  cancelSignIn(): Promise<void>;
  relink(id: string): Promise<Account>;
  update(id: string, name?: string, color?: AccountColor): Promise<Account>;
  remove(id: string, signOut: boolean): Promise<void>;
  refreshUsage(id: string): Promise<void>;
  /** Spends one of a Codex account's banked resets and resolves with what happened.
   * It can't be undone, so only call it after the person confirms. */
  useReset(id: string): Promise<string>;
  findImportable(): Promise<Importable[]>;
  /** Apps that won't follow a switch (pinned to one account's folder). */
  setupChecks(): Promise<SetupIssue[]>;
  fixSetup(id: string): Promise<void>;
  autostartEnabled(): Promise<boolean>;
  setAutostart(on: boolean): Promise<void>;
  claudeStatus(): Promise<ToolStatus>;
  grokStatus(): Promise<ToolStatus>;
  antigravityStatus(): Promise<ToolStatus>;
  codexStatus(): Promise<ToolStatus>;
  getSettings(): Promise<Settings>;
  /** Resolves with the settings as saved (values kept in range). */
  saveSettings(s: Settings): Promise<Settings>;
  testNotification(): Promise<void>;
  staleSessions(tool: Tool): Promise<Stale>;
  oldFolders(): Promise<OldFolder[]>;
  trashFolder(path: string): Promise<void>;
  /** Show the main window, optionally at "settings" or "account:<id>". */
  openMain(target?: string): Promise<void>;
  closePanel(): Promise<void>;
  fitPanel(height: number): Promise<void>;
  quit(): Promise<void>;
  /** Whether this window shows the system's translucent background. */
  windowGlass(): Promise<boolean>;
  appVersion(): Promise<string>;
  /** The update found by the last check, if any. No network. */
  updateStatus(): Promise<UpdateInfo | null>;
  /** Checks now. Rejects with a message when the check fails. */
  checkUpdate(): Promise<UpdateInfo | null>;
  /** Installs the update and restarts Rota. Only returns by rejecting. */
  installUpdate(): Promise<void>;
  /** The panel asked the main window to open a screen or an account. */
  onOpenTarget(cb: (target: string) => void): () => void;
  /** The tray panel was just opened. */
  onPanelShown(cb: () => void): () => void;
  /** Accounts changed in the background (usage refreshed, login renewed...). */
  onChange(cb: () => void): () => void;
  /** The live login changed outside Rota. */
  onSync(cb: (o: SyncOutcome) => void): () => void;
  /** A background check found a new version. */
  onUpdate(cb: (u: UpdateInfo) => void): () => void;
}

const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function tauriApi(): Promise<RotaApi> {
  const { invoke } = await import("@tauri-apps/api/core");
  const { listen } = await import("@tauri-apps/api/event");
  const on = <T,>(event: string, cb: (p: T) => void) => {
    let un: (() => void) | undefined;
    let dead = false;
    listen<T>(event, (e) => cb(e.payload)).then((u) => (dead ? u() : (un = u)));
    return () => {
      dead = true;
      un?.();
    };
  };
  return {
    list: () => invoke("list_accounts"),
    switchTo: (id) => invoke("switch_account", { id }),
    addAccount: (tool, name, color, email) => invoke("add_account", { tool, name, color, email }),
    importCurrent: (tool, name, color) => invoke("import_current", { tool, name, color }),
    cancelSignIn: () => invoke("cancel_sign_in"),
    relink: (id) => invoke("relink_account", { id }),
    update: (id, name, color) => invoke("update_account", { id, name, color }),
    remove: (id, signOut) => invoke("remove_account", { id, signOut }),
    refreshUsage: (id) => invoke("refresh_usage", { id }),
    useReset: (id) => invoke("use_reset", { id }),
    findImportable: () => invoke("find_importable"),
    setupChecks: () => invoke("setup_checks"),
    fixSetup: (id) => invoke("fix_setup", { id }),
    autostartEnabled: () => invoke("autostart_enabled"),
    setAutostart: (on) => invoke("set_autostart", { on }),
    claudeStatus: () => invoke("claude_status"),
    grokStatus: () => invoke("grok_status"),
    antigravityStatus: () => invoke("antigravity_status"),
    codexStatus: () => invoke("codex_status"),
    getSettings: () => invoke("get_settings"),
    saveSettings: (settings) => invoke("save_settings", { settings }),
    testNotification: () => invoke("test_notification"),
    staleSessions: (tool) => invoke("stale_sessions", { tool }),
    oldFolders: () => invoke("old_folders"),
    trashFolder: (path) => invoke("trash_folder", { path }),
    openMain: (target) => invoke("open_main", { target }),
    closePanel: () => invoke("close_panel"),
    fitPanel: (height) => invoke("fit_panel", { height }),
    quit: () => invoke("quit_app"),
    windowGlass: () => invoke("window_glass"),
    appVersion: () => invoke("app_version"),
    updateStatus: () => invoke("update_status"),
    checkUpdate: () => invoke("check_update"),
    installUpdate: () => invoke("install_update"),
    onOpenTarget: (cb) => on<string>("open-target", cb),
    onPanelShown: (cb) => on("panel-shown", () => cb()),
    onChange: (cb) => on("accounts-changed", () => cb()),
    onSync: (cb) => on<SyncOutcome>("live-sync", cb),
    onUpdate: (cb) => on<UpdateInfo>("update-available", cb),
  };
}

export const apiPromise: Promise<RotaApi> = inTauri
  ? tauriApi()
  : import("./mock").then((m) => m.mockApi);

/** Tauri rejects with the Rust error's message string. */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return "Something went wrong.";
}
