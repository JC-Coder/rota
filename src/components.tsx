import { useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Check, ChevronDown, ChevronRight, KeyRound, Pencil, RefreshCw, Trash2 } from "lucide-react";
import type { Account, AccountColor, UsageLimit } from "./types";
import { COLORS } from "./types";
import { limitLabel, loginHealth, loginText, mainLimits, noMeterText, resetText, resetsText } from "./format";

export function Meter({ limit, size = "lg", animateKey }: { limit: UsageLimit; size?: "lg" | "sm"; animateKey?: string }) {
  const label = limitLabel(limit);
  const percent = Math.round(limit.percent);
  return (
    <div className="grid gap-1.5">
      {size === "lg" && (
        <div className="flex justify-between gap-3 text-[13px]">
          <span>{label}</span>
          <span className={percent >= 90 ? "text-alert" : undefined}>{percent}% used</span>
        </div>
      )}
      <div role="meter" aria-label={label} aria-valuenow={percent} aria-valuemin={0} aria-valuemax={100}
        title={`${label}: ${percent}% used`} className={size === "lg" ? "h-1.5 overflow-hidden" : "h-1 overflow-hidden bg-cell"}>
        <motion.div key={animateKey} className="h-full origin-left bg-acc" style={{ width: `${limit.percent}%` }}
          initial={animateKey ? { scaleX: 0 } : false} animate={{ scaleX: 1 }} transition={{ duration: 0.25 }} />
      </div>
      {size === "lg" && limit.resetsAt && <span className="text-xs text-muted first-letter:uppercase">{resetText(limit.resetsAt)}</span>}
    </div>
  );
}

export function InUse() {
  return <span className="flex shrink-0 items-center gap-1 text-xs text-active"><Check size={13} />In use</span>;
}

export function Avatar({ account, size = 36 }: { account: Account; size?: number }) {
  return (
    <span
      data-color={account.color}
      className="grid shrink-0 place-items-center rounded-full bg-acc-soft font-bold text-acc"
      style={{ width: size, height: size, fontSize: size * 0.42 }}
      aria-hidden
    >
      {account.name.trim().charAt(0).toUpperCase() || "?"}
    </span>
  );
}

export function HealthLine({ account }: { account: Account }) {
  const h = loginHealth(account);
  return (
    <p className={`flex items-center gap-2 text-xs ${h === "good" ? "text-muted" : h === "soon" ? "text-soon" : "text-alert"}`}>
      <span className={`size-1.5 rounded-full ${h === "good" ? "bg-[var(--acc-lime)]" : h === "soon" ? "bg-soon" : "bg-alert"}`} />
      {loginText(account)}
    </p>
  );
}

export interface ActionHandlers {
  onRelink(a: Account): void;
  onRename(a: Account, name: string, color: AccountColor): void;
  onRemove(a: Account, signOut: boolean): void;
}

export function Actions({ account, h }: { account: Account; h: ActionHandlers }) {
  const [editing, setEditing] = useState(false);
  const [name, setName] = useState(account.name);
  const [color, setColor] = useState<AccountColor>(account.color);
  const [confirmRemove, setConfirmRemove] = useState(false);

  if (editing) {
    return (
      <form
        className="grid gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          h.onRename(account, name, color);
          setEditing(false);
        }}
      >
        <input
          autoFocus
          value={name}
          onChange={(e) => setName(e.target.value)}
          className="h-9 rounded-lg border border-line bg-surface px-3 text-sm outline-none focus:border-ink"
          aria-label="Account name"
        />
        <ColorPicker value={color} onChange={setColor} />
        <div className="flex gap-2">
          <Button type="submit" variant="solid">Save changes</Button>
          <Button type="button" onClick={() => setEditing(false)}>Cancel</Button>
        </div>
      </form>
    );
  }
  if (confirmRemove) {
    return (
      <div className="grid gap-2 text-[13px]">
        <p>Remove {account.name} from Rota?</p>
        {account.isLive && (
          <p className="text-muted">Removing alone keeps you signed in. Signing out also clears the CLI login on this computer. Open sessions may need a restart.</p>
        )}
        {account.tool === "antigravity" && <p className="text-muted">The saved session stays in agy-auth.</p>}
        <Button variant="outline" className="justify-center" onClick={() => h.onRemove(account, false)}>Remove from Rota</Button>
        {account.isLive && (
          <Button variant="danger" className="justify-center" onClick={() => h.onRemove(account, true)}>Remove and sign out</Button>
        )}
        <Button className="justify-center" onClick={() => setConfirmRemove(false)}>Keep it</Button>
      </div>
    );
  }
  return (
    <div className="grid gap-1">
      <Button onClick={() => h.onRelink(account)} icon={<KeyRound size={14} />}>Sign in again</Button>
      <Button onClick={() => setEditing(true)} icon={<Pencil size={14} />}>Rename</Button>
      <Button className="text-alert" onClick={() => setConfirmRemove(true)} icon={<Trash2 size={14} />}>Remove</Button>
    </div>
  );
}

/** The account its tool is using right now. */
export function OnShift({ account, onOpen, onRefresh, refreshing, switchedAt, collapsed, onToggle }: {
  account: Account;
  onOpen(): void;
  onRefresh(): void;
  refreshing: boolean;
  switchedAt: number;
  collapsed: boolean;
  onToggle(): void;
}) {
  const main = mainLimits(account);
  const limits = main.length > 0 ? main : (account.lastUsage?.limits ?? []);
  const resets = resetsText(account.lastUsage);
  return (
    <motion.section
      layout
      layoutId={account.id}
      data-color={account.color}
      className="min-w-0"
      transition={{ type: "spring", stiffness: 420, damping: 38 }}
      aria-label={`${account.name}, in use`}
    >
      <div className="py-5">
        <header className="flex items-center gap-3">
          <button className="flex min-w-0 flex-1 items-center gap-3 text-left" onClick={onOpen} title="Details">
            <Avatar account={account} size={38} />
            <span className="min-w-0 flex-1">
              <span className="block truncate text-base font-bold">{account.name}</span>
              <span className="block truncate text-[13px] text-muted">{account.email}</span>
            </span>
            <InUse />
          </button>
          {collapsed && limits.length > 0 && (
            <span className="grid w-20 shrink-0 gap-1" aria-label="Usage">
              {limits.slice(0, 2).map((l) => (
                <span key={l.kind} className="flex items-center gap-2" title={`${limitLabel(l)}: ${Math.round(l.percent)}% used`}>
                  <span className="flex-1"><Meter limit={l} size="sm" /></span>
                  <span className={`w-7 text-right text-[11px] font-semibold ${l.percent >= 90 ? "text-alert" : "text-muted"}`}>{Math.round(l.percent)}%</span>
                </span>
              ))}
            </span>
          )}
          <div className="flex shrink-0 items-center">
            {!collapsed && <button
              onClick={onRefresh}
              className="grid size-8 place-items-center rounded-lg text-muted hover:bg-sunken hover:text-ink"
              aria-label="Refresh usage"
              title="Refresh usage"
            >
              <RefreshCw size={15} className={refreshing ? "animate-spin" : ""} />
            </button>}
            <button
              onClick={onToggle}
              className="grid size-8 place-items-center rounded-lg text-muted hover:bg-sunken hover:text-ink"
              aria-expanded={!collapsed}
              aria-label={collapsed ? "Show usage" : "Collapse"}
              title={collapsed ? "Show usage" : "Collapse"}
            >
              <ChevronDown size={16} className={`transition-transform duration-200 ${collapsed ? "" : "rotate-180"}`} />
            </button>
          </div>
        </header>

        <AnimatePresence initial={false}>
          {!collapsed && (
            <motion.div
              key="body"
              className="overflow-hidden"
              initial={{ height: 0, opacity: 0 }}
              animate={{ height: "auto", opacity: 1 }}
              exit={{ height: 0, opacity: 0 }}
              transition={{ duration: 0.2, ease: "easeOut" }}
            >
              <div className="grid gap-5 pt-5">
                {limits.length > 0 ? (
                  <div className="grid gap-4">
                    {limits.map((l) => (
                      <Meter key={l.kind} limit={l} animateKey={`${account.id}-${switchedAt}`} />
                    ))}
                  </div>
                ) : (
                  <p className="text-[13px] text-muted">
                    {noMeterText(account)}
                  </p>
                )}

                <div className="flex items-center justify-between gap-3">
                  <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
                    {account.plan && <span className="truncate text-xs text-muted">{account.plan}</span>}
                    <HealthLine account={account} />
                    {resets && <span className="text-xs text-muted">{resets}</span>}
                  </div>
                  <button className="flex shrink-0 items-center gap-0.5 text-xs font-semibold text-muted hover:text-ink" onClick={onOpen}>
                    Details
                    <ChevronRight size={14} />
                  </button>
                </div>
              </div>
            </motion.div>
          )}
        </AnimatePresence>
      </div>
    </motion.section>
  );
}

/** An account that's waiting its turn. */
export function BenchRow({ account, index, h, onSwitch, onOpen, busy }: {
  account: Account;
  index: number;
  h: ActionHandlers;
  onSwitch(): void;
  onOpen(): void;
  busy: boolean;
}) {
  const health = loginHealth(account);
  const [session, week] = mainLimits(account);
  return (
    <motion.li
      layout
      layoutId={account.id}
      data-color={account.color}
      className="border-b border-line last:border-0"
      transition={{ type: "spring", stiffness: 420, damping: 38 }}
    >
      <div className="flex items-center gap-3 py-3">
        <button className="flex min-w-0 flex-1 items-center gap-3 text-left" onClick={onOpen} title="Details">
          <Avatar account={account} size={34} />
          <span className="min-w-0 flex-1">
            <span className="block truncate text-sm font-semibold">{account.name}</span>
            <span className="block truncate text-xs text-muted">{account.email}</span>
          </span>
          {health === "good" ? (
            <span className="grid w-14 shrink-0 gap-1 sm:w-20" aria-label="Usage">
              {session && <Meter limit={session} size="sm" />}
              {week && <Meter limit={week} size="sm" />}
            </span>
          ) : (
            <span className={`shrink-0 text-xs font-semibold ${health === "soon" ? "text-soon" : "text-alert"}`}>
              {health === "soon" ? "Login expiring" : "Signed out"}
            </span>
          )}
        </button>
        {health === "expired" ? (
          <Button onClick={() => h.onRelink(account)}>Sign in</Button>
        ) : (
          <Button onClick={onSwitch} disabled={busy} title={index < 9 ? `Switch (${index + 1})` : "Switch"}>
            Switch
          </Button>
        )}
      </div>
    </motion.li>
  );
}

export function ColorPicker({ value, onChange }: { value: AccountColor; onChange(c: AccountColor): void }) {
  return (
    <div className="flex flex-wrap gap-2" role="radiogroup" aria-label="Colour">
      {COLORS.map((c) => (
        <button
          key={c}
          type="button"
          role="radio"
          aria-checked={value === c}
          aria-label={c}
          data-color={c}
          onClick={() => onChange(c)}
          className={`size-6 rounded-full bg-acc transition-transform ${value === c ? "scale-110 ring-2 ring-ink ring-offset-2 ring-offset-surface" : "hover:scale-110"}`}
        />
      ))}
    </div>
  );
}

export function Button({ variant = "ghost", icon, children, className = "", ...rest }: React.ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "ghost" | "outline" | "solid" | "danger";
  icon?: React.ReactNode;
}) {
  const styles = {
    ghost: "text-ink hover:bg-sunken",
    outline: "border border-line text-ink hover:bg-sunken",
    solid: "bg-ink text-paper hover:opacity-90",
    danger: "bg-alert text-white hover:opacity-90",
  }[variant];
  return (
    <button
      {...rest}
      className={`inline-flex h-8 shrink-0 items-center gap-1.5 rounded-lg px-3 text-[13px] font-semibold transition-colors disabled:opacity-50 ${styles} ${className}`}
    >
      {icon}
      {children}
    </button>
  );
}

export function Toggle({ on, onChange, label }: { on: boolean; onChange(on: boolean): void; label: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      onClick={() => onChange(!on)}
      className={`relative h-6 w-10 shrink-0 rounded-full transition-colors ${on ? "bg-[var(--acc-teal)]" : "bg-cell"}`}
    >
      <span className={`absolute top-0.5 size-5 rounded-full bg-white shadow transition-[left] ${on ? "left-[18px]" : "left-0.5"}`} />
    </button>
  );
}
