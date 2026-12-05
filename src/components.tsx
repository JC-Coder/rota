import { useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { ChevronDown, ChevronRight, KeyRound, Pencil, RefreshCw, Trash2 } from "lucide-react";
import type { Account, AccountColor, UsageLimit } from "./types";
import { COLORS } from "./types";
import { limitLabel, loginHealth, loginText, mainLimits, noMeterText, resetText } from "./format";

const CELLS = 20;

/** A rota-sheet style meter: 20 cells, 5% each. */
export function Meter({ limit, size = "lg", animateKey }: { limit: UsageLimit; size?: "lg" | "sm"; animateKey?: string }) {
  const filled = Math.min(CELLS, Math.round(limit.percent / (100 / CELLS)));
  const hot = limit.percent >= 90;
  const cells = size === "lg" ? CELLS : 10;
  const shown = size === "lg" ? filled : Math.round(filled / 2);
  return (
    <div className={size === "lg" ? "grid gap-1.5" : "grid"}>
      {size === "lg" && (
        <div className="flex items-baseline justify-between gap-3">
          <span className="text-[13px] text-muted">{limitLabel(limit)}</span>
          <span className={`text-[13px] font-semibold ${hot ? "text-alert" : "text-ink"}`}>
            {Math.round(limit.percent)}% used
          </span>
        </div>
      )}
      <div
        className={`flex ${size === "lg" ? "gap-[3px]" : "gap-[2px]"}`}
        role="meter"
        aria-label={limitLabel(limit)}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(limit.percent)}
      >
        {Array.from({ length: cells }, (_, i) => (
          <motion.span
            key={`${animateKey}-${i}`}
            className={`block flex-1 rounded-[2px] ${size === "lg" ? "h-3" : "h-1.5"} ${i < shown ? "bg-acc" : "bg-cell"}`}
            initial={animateKey && i < shown ? { opacity: 0.15, scaleY: 0.4 } : false}
            animate={{ opacity: 1, scaleY: 1 }}
            transition={{ delay: i * 0.018, duration: 0.18, ease: "easeOut" }}
          />
        ))}
      </div>
      {size === "lg" && <span className="text-xs text-muted">{resetText(limit.resetsAt)}</span>}
    </div>
  );
}

export function Avatar({ account, size = 36 }: { account: Account; size?: number }) {
  return (
    <span
      data-color={account.color}
      className="grid shrink-0 place-items-center rounded-full bg-acc font-bold text-white"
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
  onRemove(a: Account): void;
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
        <p>Remove {account.name} from Rota? This doesn't sign it out anywhere else.</p>
        <div className="flex gap-2">
          <Button variant="danger" onClick={() => h.onRemove(account)}>Remove</Button>
          <Button onClick={() => setConfirmRemove(false)}>Keep it</Button>
        </div>
      </div>
    );
  }
  return (
    <div className="flex flex-wrap gap-2">
      <Button onClick={() => h.onRelink(account)} icon={<KeyRound size={14} />}>Sign in again</Button>
      <Button onClick={() => setEditing(true)} icon={<Pencil size={14} />}>Rename</Button>
      <Button onClick={() => setConfirmRemove(true)} icon={<Trash2 size={14} />}>Remove</Button>
    </div>
  );
}

/** A small label above one tool's accounts when Rota holds accounts for more than one tool. */
export function ToolHeading({ children }: { children: React.ReactNode }) {
  return <h2 className="mb-2 px-1 text-[13px] font-bold tracking-tight">{children}</h2>;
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
  return (
    <motion.section
      layout
      layoutId={account.id}
      data-color={account.color}
      className="relative overflow-hidden rounded-2xl border border-line bg-surface"
      transition={{ type: "spring", stiffness: 420, damping: 38 }}
      aria-label={`${account.name}, in use`}
    >
      <div className="absolute inset-y-0 left-0 w-1 bg-acc" />
      <div className="p-5 pl-6">
        <header className="flex items-center gap-3">
          <button className="flex min-w-0 flex-1 items-center gap-3 text-left" onClick={onOpen} title="Details">
          <Avatar account={account} size={40} />
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2">
              <h2 className="truncate text-lg font-bold tracking-tight">{account.name}</h2>
              <span className="shrink-0 whitespace-nowrap rounded-full bg-acc-soft px-2 py-0.5 text-[11px] font-semibold text-acc">In use</span>
            </div>
            <p className="truncate text-[13px] text-muted">
              {account.email}
              {account.plan ? `, ${account.plan}` : ""}
            </p>
          </div>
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
                    {account.tool === "grok" ? noMeterText(account) : "Usage shows up here once Claude Code has renewed this login."}
                  </p>
                )}

                <div className="flex items-center justify-between gap-3">
                  <HealthLine account={account} />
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
      className="rounded-xl border border-transparent bg-surface/60 hover:border-line"
      transition={{ type: "spring", stiffness: 420, damping: 38 }}
    >
      <div className="flex items-center gap-3 px-3 py-2.5">
        <button className="flex min-w-0 flex-1 items-center gap-3 text-left" onClick={onOpen} title="Details">
          <Avatar account={account} size={30} />
          <span className="min-w-0 flex-1">
            <span className="block truncate text-sm font-semibold">{account.name}</span>
            <span className="block truncate text-xs text-muted">{account.email}</span>
          </span>
          {health === "good" ? (
            <span className="grid w-24 shrink-0 gap-1.5" aria-label="Usage">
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
          <Button onClick={onSwitch} disabled={busy} variant="outline" title={index < 9 ? `Switch (${index + 1})` : "Switch"}>
            Switch
          </Button>
        )}
      </div>
    </motion.li>
  );
}

export function ColorPicker({ value, onChange }: { value: AccountColor; onChange(c: AccountColor): void }) {
  return (
    <div className="flex gap-2" role="radiogroup" aria-label="Colour">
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
    ghost: "bg-sunken text-ink hover:bg-line",
    outline: "border border-line bg-surface text-ink hover:border-acc hover:text-acc",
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
