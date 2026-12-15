import { useRef, useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { AnimatePresence, motion } from "motion/react";
import { Check, Copy, RefreshCw, RotateCcw, X } from "lucide-react";
import { ProviderLogo } from "./Providers";
import { TOOL_TEXT } from "./tools";
import { TOOL_LABEL, type Account, type UsageLimit } from "./types";
import { Actions, Avatar, Button, HealthLine, InUse, Meter, type ActionHandlers } from "./components";
import { canUseReset, dateText, groupLabel, loginHealth, noMeterText, resetsText, updatedText } from "./format";

/** Everything about one account: full usage, identity, login and actions. */
export function DetailSheet({ account, onClose, h, onSwitch, onRefresh, onUseReset, busy }: {
  account: Account | null;
  onClose(): void;
  h: ActionHandlers;
  onSwitch(a: Account): void;
  onRefresh(a: Account): Promise<void>;
  onUseReset(a: Account): Promise<void>;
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
                className="sheet"
                initial={{ y: 40, opacity: 0 }}
                animate={{ y: 0, opacity: 1 }}
                exit={{ y: 40, opacity: 0 }}
                transition={{ type: "spring", stiffness: 380, damping: 36 }}
              >
                <Body account={account} h={h} onSwitch={onSwitch} onRefresh={onRefresh} onUseReset={onUseReset} busy={busy} />
              </motion.div>
            </Dialog.Content>
          </Dialog.Portal>
        )}
      </AnimatePresence>
    </Dialog.Root>
  );
}

function Body({ account: a, h, onSwitch, onRefresh, onUseReset, busy }: {
  account: Account;
  h: ActionHandlers;
  onSwitch(a: Account): void;
  onRefresh(a: Account): Promise<void>;
  onUseReset(a: Account): Promise<void>;
  busy: boolean;
}) {
  const [refreshing, setRefreshing] = useState(false);
  const health = loginHealth(a);
  const usage = a.lastUsage;
  const groups = groupBy(usage?.limits ?? []);
  const extraUsage = usage ? TOOL_TEXT[a.tool].extraUsage(usage.extraUsageEnabled) : null;
  const resets = resetsText(usage);

  return (
    <>
      <header className="sticky top-0 z-10 mx-5 flex items-center gap-3 border-b border-line bg-surface py-4">
        <Avatar account={a} size={36} />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <Dialog.Title className="truncate text-base font-bold">{a.name}</Dialog.Title>
            {a.isLive && <InUse />}
          </div>
          <Dialog.Description className="truncate text-[13px] text-muted">{a.email}</Dialog.Description>
        </div>
        <Dialog.Close className="grid size-8 place-items-center rounded-lg text-muted hover:bg-sunken hover:text-ink" aria-label="Close">
          <X size={16} />
        </Dialog.Close>
      </header>

      <div className="grid gap-5 p-5">
        {!a.isLive && health !== "expired" && (
          <Button variant="solid" className="h-10 justify-center" disabled={busy} onClick={() => onSwitch(a)}>
            Switch to {a.name}
          </Button>
        )}

        <section className="grid gap-4">
          <div className="flex items-center justify-between gap-3">
            <h3 className="flex items-center gap-2 text-sm font-bold"><ProviderLogo tool={a.tool} />{TOOL_LABEL[a.tool]}</h3>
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
                {/* A single limit already names its window. */}
                {a.tool !== "antigravity" && limits.length > 1 && <p className="text-xs font-semibold text-muted">{groupLabel(group)}</p>}
                {limits.map((l) => (
                  <Meter key={l.kind} limit={l} />
                ))}
              </div>
            ))
          ) : (
            <p className="text-[13px] text-muted">
              {usage ? noMeterText(a) : "No usage yet. Rota checks it in the background, or press Check now."}
            </p>
          )}
          {extraUsage && <p className="text-xs text-muted">{extraUsage}</p>}
          {resets && <p className="text-xs text-muted">{resets}</p>}
          {canUseReset(usage) && <UseReset key={a.id} onUse={() => onUseReset(a)} />}
        </section>

        <section className="grid gap-3 border-t border-line pt-4">
          <h3 className="text-sm font-bold">Account</h3>
          <dl className="grid gap-2 text-[13px]">
            <Field label="Email" value={a.email} />
            {a.orgName && <Field label={TOOL_TEXT[a.tool].orgLabel} value={a.orgName} />}
            {a.plan && <Field label="Plan" value={a.plan} />}
            <Field label="Account ID" value={a.accountUuid} copy />
          </dl>
        </section>

        <section className="grid gap-3 border-t border-line pt-4">
          <h3 className="text-sm font-bold">Login</h3>
          <HealthLine account={a} />
          <p className="text-xs text-muted">
            Added to Rota {dateText(a.addedAt)}
            {a.refreshExpiresAt ? ` · needs a new sign-in by ${dateText(a.refreshExpiresAt)}` : ""}
          </p>
        </section>

        <section className="grid gap-3 border-t border-line pt-4">
          <h3 className="text-sm font-bold">Manage</h3>
          <Actions key={a.id} account={a} h={h} />
        </section>
      </div>
    </>
  );
}

/** Spends a banked reset, after asking, since it can't be undone. Never fires twice. */
function UseReset({ onUse }: { onUse(): Promise<void> }) {
  const [confirm, setConfirm] = useState(false);
  const [sending, setSending] = useState(false);
  const inFlight = useRef(false);

  if (confirm) {
    return (
      <div className="grid gap-2 text-[13px]">
        <p>Use one reset now? Your Codex limits go back to 100%. This can't be undone.</p>
        <div className="flex gap-2">
          <Button
            variant="solid"
            disabled={sending}
            onClick={async () => {
              if (inFlight.current) return;
              inFlight.current = true;
              setSending(true);
              try {
                await onUse();
              } finally {
                inFlight.current = false;
                setSending(false);
                setConfirm(false);
              }
            }}
          >
            {sending ? "Using reset…" : "Use reset"}
          </Button>
          <Button disabled={sending} onClick={() => setConfirm(false)}>Keep it</Button>
        </div>
      </div>
    );
  }
  return (
    <Button variant="outline" className="justify-self-start" icon={<RotateCcw size={14} />} onClick={() => setConfirm(true)}>
      Use reset
    </Button>
  );
}

function Field({ label, value, copy }: { label: string; value: string; copy?: boolean }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="flex items-center gap-3">
      <dt className="w-24 shrink-0 text-muted">{label}</dt>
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
