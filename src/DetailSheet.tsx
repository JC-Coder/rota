import { useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { AnimatePresence, motion } from "motion/react";
import { Check, Copy, RefreshCw, X } from "lucide-react";
import { TOOL_LABEL, type Account, type UsageLimit } from "./types";
import { Actions, Avatar, Button, HealthLine, Meter, type ActionHandlers } from "./components";
import { dateText, groupLabel, loginHealth, noMeterText, updatedText } from "./format";

/** Everything about one account: full usage, identity, login and actions. */
export function DetailSheet({ account, onClose, h, onSwitch, onRefresh, busy }: {
  account: Account | null;
  onClose(): void;
  h: ActionHandlers;
  onSwitch(a: Account): void;
  onRefresh(a: Account): Promise<void>;
  busy: boolean;
}) {
  return (
    <Dialog.Root open={account !== null} onOpenChange={(o) => !o && onClose()}>
      <AnimatePresence>
        {account && (
          <Dialog.Portal forceMount>
            <Dialog.Overlay asChild forceMount>
              <motion.div className="fixed inset-0 bg-black/30" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} />
            </Dialog.Overlay>
            <Dialog.Content asChild forceMount>
              <motion.div
                data-color={account.color}
                className="fixed inset-y-0 right-0 flex w-full max-w-[420px] flex-col overflow-y-auto border-l border-line bg-surface shadow-[-8px_0_40px_rgba(15,23,35,0.18)] focus:outline-none"
                initial={{ x: 60, opacity: 0 }}
                animate={{ x: 0, opacity: 1 }}
                exit={{ x: 60, opacity: 0 }}
                transition={{ type: "spring", stiffness: 380, damping: 36 }}
              >
                <Body account={account} h={h} onSwitch={onSwitch} onRefresh={onRefresh} busy={busy} />
              </motion.div>
            </Dialog.Content>
          </Dialog.Portal>
        )}
      </AnimatePresence>
    </Dialog.Root>
  );
}

function Body({ account: a, h, onSwitch, onRefresh, busy }: {
  account: Account;
  h: ActionHandlers;
  onSwitch(a: Account): void;
  onRefresh(a: Account): Promise<void>;
  busy: boolean;
}) {
  const [refreshing, setRefreshing] = useState(false);
  const health = loginHealth(a);
  const grok = a.tool === "grok";
  const usage = a.lastUsage;
  const groups = groupBy(usage?.limits ?? []);
  // "Session / This session" says the same thing twice; headings only help when a group has several limits.
  const showGroups = groups.some(([, limits]) => limits.length > 1);

  return (
    <>
      <header className="flex items-center gap-3 border-b border-line p-5">
        <Avatar account={a} size={44} />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <Dialog.Title className="truncate text-lg font-bold tracking-tight">{a.name}</Dialog.Title>
            {a.isLive && <span className="shrink-0 whitespace-nowrap rounded-full bg-acc-soft px-2 py-0.5 text-[11px] font-semibold text-acc">In use</span>}
          </div>
          <Dialog.Description className="truncate text-[13px] text-muted">{a.email}</Dialog.Description>
        </div>
        <Dialog.Close className="grid size-8 place-items-center rounded-lg text-muted hover:bg-sunken hover:text-ink" aria-label="Close">
          <X size={16} />
        </Dialog.Close>
      </header>

      <div className="grid gap-7 p-5">
        {!a.isLive && health !== "expired" && (
          <Button variant="solid" className="h-10 justify-center" disabled={busy} onClick={() => onSwitch(a)}>
            Switch to {a.name}
          </Button>
        )}

        <section className="grid gap-4">
          <div className="flex items-center justify-between gap-3">
            <h3 className="text-[13px] font-semibold text-muted">Usage</h3>
            <button
              className="flex shrink-0 items-center gap-1.5 text-xs font-semibold text-muted hover:text-ink"
              onClick={async () => {
                setRefreshing(true);
                await onRefresh(a).finally(() => setRefreshing(false));
              }}
            >
              <RefreshCw size={13} className={refreshing ? "animate-spin" : ""} />
              {usage ? updatedText(usage.fetchedAt) : "Check now"}
            </button>
          </div>
          {groups.length > 0 ? (
            groups.map(([group, limits]) => (
              <div key={group} className="grid gap-3">
                {showGroups && <p className="text-xs font-semibold text-muted">{groupLabel(group)}</p>}
                {limits.map((l) => (
                  <Meter key={l.kind} limit={l} />
                ))}
              </div>
            ))
          ) : (
            <p className="text-[13px] text-muted">
              {grok && usage ? noMeterText(a) : "No usage yet. Rota checks it in the background, or press Check now."}
            </p>
          )}
          {usage && (
            <p className="text-xs text-muted">
              {grok
                ? `Pay as you go: ${usage.extraUsageEnabled ? "on" : "off"}`
                : usage.extraUsageEnabled
                  ? "Extra usage is on: Claude keeps working past these limits and bills the overage."
                  : "Extra usage is off: Claude stops at these limits until they reset."}
            </p>
          )}
        </section>

        <section className="grid gap-2">
          <h3 className="text-[13px] font-semibold text-muted">Account</h3>
          <dl className="grid gap-2 text-[13px]">
            <Field label="Tool" value={TOOL_LABEL[a.tool]} />
            <Field label="Email" value={a.email} />
            {a.orgName && <Field label={grok ? "Team" : "Organization"} value={a.orgName} />}
            {a.plan && <Field label="Plan" value={a.plan} />}
            <Field label="Account ID" value={a.accountUuid} copy />
          </dl>
        </section>

        <section className="grid gap-2">
          <h3 className="text-[13px] font-semibold text-muted">Login</h3>
          <HealthLine account={a} />
          <p className="text-xs text-muted">
            Added to Rota {dateText(a.addedAt)}
            {a.refreshExpiresAt ? ` · needs a new sign-in by ${dateText(a.refreshExpiresAt)}` : ""}
          </p>
        </section>

        <section className="grid gap-2">
          <h3 className="text-[13px] font-semibold text-muted">Manage</h3>
          <Actions key={a.id} account={a} h={h} />
        </section>
      </div>
    </>
  );
}

function Field({ label, value, copy }: { label: string; value: string; copy?: boolean }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="flex items-center gap-3">
      <dt className="w-28 shrink-0 text-muted">{label}</dt>
      <dd className="min-w-0 flex-1 truncate font-medium" title={value}>{value}</dd>
      {copy && (
        <button
          className="grid size-7 shrink-0 place-items-center rounded-md text-muted hover:bg-sunken hover:text-ink"
          aria-label={`Copy ${label}`}
          title="Copy"
          onClick={() =>
            navigator.clipboard.writeText(value).then(() => {
              setCopied(true);
              window.setTimeout(() => setCopied(false), 1500);
            })
          }
        >
          {copied ? <Check size={14} /> : <Copy size={14} />}
        </button>
      )}
    </div>
  );
}

function groupBy(limits: UsageLimit[]): [string, UsageLimit[]][] {
  const out = new Map<string, UsageLimit[]>();
  for (const l of limits) out.set(l.group, [...(out.get(l.group) ?? []), l]);
  return [...out];
}
