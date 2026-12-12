import { useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { AnimatePresence, motion } from "motion/react";
import { Check, Trash2, X } from "lucide-react";
import type { Importable, OldFolder, Settings, SetupIssue, Theme, Tool, ToolStatus, UpdateInfo } from "./types";
import { TOOLS, TOOL_LABEL } from "./types";
import { Button, Toggle } from "./components";
import { isMac, shortcutLabel, toAccelerator } from "./shortcut";
import { HIDDEN } from "./format";

const CHECK_EVERY = [2, 5, 10, 15, 30];
const THRESHOLDS = [70, 75, 80, 85, 90, 95];
const THEMES: { value: Theme; label: string }[] = [
  { value: "system", label: "System" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

export function SettingsSheet(p: {
  open: boolean;
  onOpenChange(o: boolean): void;
  settings: Settings | null;
  /** Rejects with a message when the change can't be applied (e.g. a shortcut in use). */
  onSave(s: Settings): Promise<void>;
  onTestNotification(): Promise<void>;
  /** Whether Rota starts at login; null when that can't be read. */
  autostart: boolean | null;
  onAutostart(on: boolean): Promise<void>;
  version: string;
  update: UpdateInfo | null;
  installing: boolean;
  updateError: string | null;
  /** Rejects with a message when the check fails. */
  onCheckUpdate(): Promise<UpdateInfo | null>;
  onInstallUpdate(): void;
  status: Record<Tool, ToolStatus | undefined>;
  issues: SetupIssue[];
  importable: Importable[];
  folders: OldFolder[];
  /** Rejects with a message when the folder can't be moved. */
  onTrash(path: string): Promise<void>;
  onFix(id: string): Promise<void>;
  onAddFound(i: Importable): void;
}) {
  const [fixed, setFixed] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [recording, setRecording] = useState(false);
  const [tested, setTested] = useState(false);
  const [checking, setChecking] = useState(false);
  const [upToDate, setUpToDate] = useState(false);
  const [updateCheckError, setUpdateCheckError] = useState<string | null>(null);
  const s = p.settings;

  const save = (patch: Partial<Settings>) => {
    if (!s) return;
    setError(null);
    p.onSave({ ...s, ...patch }).catch((e) => setError(String(e)));
  };

  return (
    <Dialog.Root
      open={p.open}
      onOpenChange={(o) => {
        setRecording(false);
        p.onOpenChange(o);
      }}
    >
      <AnimatePresence>
        {p.open && (
          <Dialog.Portal forceMount>
            <Dialog.Overlay asChild forceMount>
              <motion.div className="fixed inset-0 bg-black/30" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} />
            </Dialog.Overlay>
            <Dialog.Content asChild forceMount onEscapeKeyDown={(e) => recording && e.preventDefault()}>
              <motion.div
                className="fixed inset-x-0 bottom-0 mx-auto max-h-[88vh] max-w-md overflow-y-auto rounded-t-2xl border border-line bg-surface p-6 shadow-[0_-8px_40px_rgba(15,23,35,0.18)] focus:outline-none sm:bottom-auto sm:top-[6vh] sm:rounded-2xl"
                initial={{ y: 40, opacity: 0 }}
                animate={{ y: 0, opacity: 1 }}
                exit={{ y: 40, opacity: 0 }}
                transition={{ type: "spring", stiffness: 380, damping: 34 }}
              >
                <div className="mb-2 flex items-start justify-between gap-4">
                  <Dialog.Title className="text-lg font-bold tracking-tight">Settings</Dialog.Title>
                  <Dialog.Description className="sr-only">Rota preferences, notifications and app setup.</Dialog.Description>
                  <Dialog.Close className="grid size-8 place-items-center rounded-lg text-muted hover:bg-sunken hover:text-ink" aria-label="Close">
                    <X size={16} />
                  </Dialog.Close>
                </div>

                {error && <p className="mb-3 rounded-lg bg-alert/10 px-3 py-2 text-[13px] text-alert" role="alert">{error}</p>}

                {s && (
                  <>
                    <Section title="General">
                      {p.autostart !== null && (
                        <Row label="Start Rota when you log in" hint={`It waits in the ${isMac ? "menu bar" : "system tray"} and keeps your saved logins up to date.`}>
                          <Toggle label="Start Rota when you log in" on={p.autostart} onChange={(on) => p.onAutostart(on).catch((e) => setError(String(e)))} />
                        </Row>
                      )}
                      <Row
                        label="Updates"
                        hint={
                          updateCheckError ? (
                            <span className="text-alert">{updateCheckError}</span>
                          ) : p.update ? (
                            <>
                              Rota {p.update.version} is ready.
                              {p.updateError && <span className="text-alert"> {p.updateError}</span>}
                            </>
                          ) : upToDate ? (
                            "You're up to date."
                          ) : (
                            p.version && `Version ${p.version}`
                          )
                        }
                      >
                        {p.update ? (
                          <Button variant="solid" onClick={p.onInstallUpdate} disabled={p.installing}>
                            {p.installing ? "Updating…" : "Restart to update"}
                          </Button>
                        ) : (
                          <Button
                            disabled={checking}
                            onClick={() => {
                              setChecking(true);
                              setUpToDate(false);
                              setUpdateCheckError(null);
                              p.onCheckUpdate().then(
                                (u) => setUpToDate(!u),
                                (e) => setUpdateCheckError(String(e)),
                              ).finally(() => setChecking(false));
                            }}
                          >
                            {checking ? "Checking…" : "Check for updates"}
                          </Button>
                        )}
                      </Row>
                      <Row label="Theme">
                        <div className="flex rounded-lg bg-sunken p-0.5" role="radiogroup" aria-label="Theme">
                          {THEMES.map((t) => (
                            <button
                              key={t.value}
                              role="radio"
                              aria-checked={s.theme === t.value}
                              onClick={() => save({ theme: t.value })}
                              className={`h-7 rounded-md px-2.5 text-[13px] font-semibold ${s.theme === t.value ? "bg-surface text-ink shadow-sm" : "text-muted hover:text-ink"}`}
                            >
                              {t.label}
                            </button>
                          ))}
                        </div>
                      </Row>
                      <Row label="Check usage every">
                        <Select
                          label="Check usage every"
                          value={s.usageCheckMinutes}
                          options={CHECK_EVERY.map((m) => [m, `${m} minutes`])}
                          onChange={(v) => save({ usageCheckMinutes: v })}
                        />
                      </Row>
                      <Row label="Shortcut to open Rota" hint={recording ? "Press the keys you want, or Esc to cancel." : "Works from any app."}>
                        <div className="flex items-center gap-1.5">
                          <button
                            onClick={() => setRecording(true)}
                            onBlur={() => setRecording(false)}
                            onKeyDown={(e) => {
                              if (!recording) return;
                              e.preventDefault();
                              e.stopPropagation();
                              if (e.key === "Escape") return setRecording(false);
                              const acc = toAccelerator(e);
                              if (acc) {
                                setRecording(false);
                                save({ shortcut: acc });
                              }
                            }}
                            className={`h-8 min-w-24 rounded-lg border px-3 text-[13px] font-semibold ${recording ? "border-[var(--acc-teal)] text-[var(--acc-teal)]" : "border-line hover:border-ink/30"}`}
                          >
                            {recording ? "Recording…" : s.shortcut ? shortcutLabel(s.shortcut) : "Set shortcut"}
                          </button>
                          {s.shortcut && !recording && (
                            <button onClick={() => save({ shortcut: "" })} className="grid size-8 place-items-center rounded-lg text-muted hover:bg-sunken hover:text-ink" aria-label="Turn off shortcut" title="Turn off">
                              <X size={14} />
                            </button>
                          )}
                        </div>
                      </Row>
                    </Section>

                    <Section title="Notifications">
                      <Row
                        label="Usage warnings"
                        hint={
                          <span className="flex flex-wrap items-center gap-1">
                            When the account in use passes
                            <Select
                              small
                              label="Warning threshold"
                              value={s.usageThreshold}
                              options={THRESHOLDS.map((t) => [t, `${t}%`])}
                              onChange={(v) => save({ usageThreshold: v })}
                            />
                            of a limit.
                          </span>
                        }
                      >
                        <Toggle label="Usage warnings" on={s.notifyUsage} onChange={(on) => save({ notifyUsage: on })} />
                      </Row>
                      <Row label="Limit reached" hint="Names the account with the most room left.">
                        <Toggle label="Limit reached" on={s.notifyLimit} onChange={(on) => save({ notifyLimit: on })} />
                      </Row>
                      <Row label="Logins that need a new sign-in" hint="5 days and 1 day ahead, and when one runs out.">
                        <Toggle label="Logins that need a new sign-in" on={s.notifyLogin} onChange={(on) => save({ notifyLogin: on })} />
                      </Row>
                      <button
                        className="justify-self-start text-[13px] font-semibold text-muted hover:text-ink"
                        onClick={() =>
                          p.onTestNotification().then(() => setTested(true), (e) => setError(String(e)))
                        }
                      >
                        {tested ? "Sent. If nothing showed up, allow Rota in your system's notification settings." : "Send a test notification"}
                      </button>
                    </Section>
                  </>
                )}

                <Section title="Make every app follow Rota">
                  {p.issues.length === 0 && fixed.length === 0 ? (
                    <p className="flex items-center gap-2 rounded-xl bg-sunken px-4 py-3 text-[13px]">
                      <Check size={15} className="text-[var(--acc-lime)]" />
                      Every app Rota knows about follows your switches.
                    </p>
                  ) : (
                    <ul className="grid gap-3">
                      {p.issues.map((i) => (
                        <li key={i.id} className="grid gap-2 rounded-xl border border-line p-4">
                          <p className="text-sm font-semibold">{i.title}</p>
                          <p className="text-[13px] text-muted">{i.detail}</p>
                          {(i.fixable || i.ignorable) && (
                            <div className="flex flex-wrap gap-2">
                              {i.fixable && (
                            <Button
                              variant="solid"
                              className="justify-self-start"
                              onClick={async () => {
                                setError(null);
                                try {
                                  await p.onFix(i.id);
                                  setFixed((f) => [...f, i.app]);
                                } catch (e) {
                                  setError(String(e));
                                }
                              }}
                            >
                              Fix {i.app}
                            </Button>
                              )}
                              {i.ignorable && (
                                <Button variant="outline" className="justify-self-start" onClick={() => save({ ignoreAccountDialogCheck: true })}>
                                  Ignore
                                </Button>
                              )}
                            </div>
                          )}
                        </li>
                      ))}
                      {fixed.map((app) => (
                        <li key={app} className="flex items-center gap-2 rounded-xl bg-sunken px-4 py-3 text-[13px]">
                          <Check size={15} className="text-[var(--acc-lime)]" />
                          {app} now follows Rota. Reload its window to pick it up.
                        </li>
                      ))}
                    </ul>
                  )}
                </Section>

                {p.importable.length > 0 && (
                  <Section title={p.importable.some((i) => i.tool !== "claude") ? "Logins found on this computer" : "Claude logins found on this computer"}>
                    <p className="text-[13px] text-muted">
                      Your current login is added as is. Others sign in fresh, so their folder keeps working on its own.
                    </p>
                    {p.importable.map((i) => (
                      <div key={i.path} className="flex items-center gap-3 rounded-xl bg-sunken px-3 py-2.5">
                        <span className="min-w-0 flex-1">
                          <span className="block truncate text-sm font-semibold">{s?.hideDetails ? HIDDEN : i.email}</span>
                          <span className="block truncate text-xs text-muted">
                            {i.tool !== "claude" ? `${TOOL_LABEL[i.tool]} · ` : ""}
                            {i.current ? "In use now · no sign-in needed" : i.path}
                          </span>
                        </span>
                        <Button variant="outline" onClick={() => p.onAddFound(i)}>Add</Button>
                      </div>
                    ))}
                  </Section>
                )}

                {p.folders.length > 0 && (
                  <Section title="Old account folders">
                    <p className="text-[13px] text-muted">
                      Left over from one folder per account. Once an account is in Rota and nothing uses its folder, the folder can go to the {BIN}.
                    </p>
                    {p.folders.map((f) => (
                      <FolderRow key={f.path} folder={f} hidden={s?.hideDetails ?? false} onTrash={p.onTrash} onError={setError} />
                    ))}
                  </Section>
                )}

                <p className="mt-6 truncate text-xs text-muted" title={p.status.claude?.path ?? undefined}>
                  {p.status.claude === undefined
                    ? "Looking for Claude Code…"
                    : p.status.claude.path
                      ? `Claude Code: ${p.status.claude.path}`
                      : "Claude Code isn't installed, or Rota can't find it."}
                </p>
                {TOOLS.filter((t) => t !== "claude" && p.status[t]?.path).map((t) => (
                  <p key={t} className="mt-1 truncate text-xs text-muted" title={p.status[t]?.path ?? undefined}>
                    {TOOL_LABEL[t]}: {p.status[t]?.path}
                  </p>
                ))}
              </motion.div>
            </Dialog.Content>
          </Dialog.Portal>
        )}
      </AnimatePresence>
    </Dialog.Root>
  );
}

const BIN = navigator.userAgent.includes("Windows") ? "Recycle Bin" : "Trash";

function FolderRow({ folder: f, hidden, onTrash, onError }: {
  folder: OldFolder;
  hidden: boolean;
  onTrash(path: string): Promise<void>;
  onError(e: string | null): void;
}) {
  const [confirm, setConfirm] = useState(false);
  const [working, setWorking] = useState(false);
  const status = f.usedBy.length
    ? `Still used by ${f.usedBy.join(" and ")}.`
    : f.removable
      ? f.inRota
        ? "Its account is in Rota and nothing uses this folder."
        : "No Claude login in it, and nothing uses it."
      : "Its account isn't in Rota yet. Add it first so its login isn't lost.";
  return (
    <div className="grid gap-2 rounded-xl bg-sunken px-3 py-2.5">
      <div className="flex items-center gap-3">
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm font-semibold" title={f.path}>{f.path.split(/[\\/]/).pop()}</span>
          <span className="block truncate text-xs text-muted">{f.email ? (hidden ? HIDDEN : f.email) : f.path}</span>
        </span>
        {f.removable && !confirm && (
          <Button variant="outline" icon={<Trash2 size={14} />} onClick={() => setConfirm(true)}>
            Move to {BIN}
          </Button>
        )}
      </div>
      <p className="text-xs text-muted">{status}</p>
      {confirm && (
        <div className="flex flex-wrap items-center gap-2 text-[13px]">
          <span className="flex-1">Move it to the {BIN}? You can put it back from there.</span>
          <Button
            variant="danger"
            disabled={working}
            onClick={async () => {
              onError(null);
              setWorking(true);
              try {
                await onTrash(f.path);
              } catch (e) {
                onError(String(e));
                setConfirm(false);
              } finally {
                setWorking(false);
              }
            }}
          >
            Move
          </Button>
          <Button onClick={() => setConfirm(false)}>Keep it</Button>
        </div>
      )}
    </div>
  );
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="mt-5 grid gap-3">
      <h3 className="text-[13px] font-semibold text-muted">{title}</h3>
      {children}
    </section>
  );
}

function Row({ label, hint, children }: { label: string; hint?: React.ReactNode; children: React.ReactNode }) {
  return (
    <div className="flex items-center gap-3 rounded-xl border border-line px-4 py-3">
      <div className="min-w-0 flex-1">
        <p className="text-sm font-semibold">{label}</p>
        {hint && <div className="mt-0.5 text-[13px] text-muted">{hint}</div>}
      </div>
      {children}
    </div>
  );
}

function Select({ label, value, options, onChange, small }: {
  label: string;
  value: number;
  options: [number, string][];
  onChange(v: number): void;
  small?: boolean;
}) {
  return (
    <select
      aria-label={label}
      value={value}
      onChange={(e) => onChange(Number(e.target.value))}
      className={`rounded-lg border border-line bg-surface font-semibold text-ink outline-none focus:border-ink ${small ? "h-6 px-1 text-[12px]" : "h-8 px-2 text-[13px]"}`}
    >
      {options.map(([v, text]) => (
        <option key={v} value={v}>{text}</option>
      ))}
    </select>
  );
}
