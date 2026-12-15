import { useEffect, useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { AnimatePresence, motion } from "motion/react";
import { ChevronRight, X } from "lucide-react";
import { ProviderLogo, providerOrder } from "./Providers";
import { TOOL_TEXT } from "./tools";
import { TOOLS, TOOL_LABEL, type Account, type Importable, type AccountColor, type Tool, type ToolStatus } from "./types";
import { Button, ColorPicker } from "./components";
import { ToolMissing } from "./ToolMissing";

type Phase = { kind: "form" } | { kind: "waiting" } | { kind: "error"; message: string };

/** Name and email to start with. `current` means the login the tool uses now, added without signing in. */
export type Prefill = { name: string; email: string; current?: boolean; tool?: Tool };

export function AddSheet({ open, onOpenChange, defaultColor, prefill, status, accounts, importable, hidden, onCheckTool, onSignIn, onCancel }: {
  open: boolean;
  prefill?: Prefill | null;
  onOpenChange(o: boolean): void;
  defaultColor: AccountColor;
  /** Where each tool was found; undefined while Rota is still looking. */
  status: Record<Tool, ToolStatus | undefined>;
  accounts: Account[];
  importable: Importable[];
  hidden: boolean;
  onCheckTool(tool: Tool): Promise<void>;
  /** Resolves when the account is saved; rejects with a message. */
  onSignIn(tool: Tool, name: string, color: AccountColor, email: string, current: boolean): Promise<void>;
  onCancel(): void;
}) {
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [color, setColor] = useState<AccountColor>(defaultColor);
  const [phase, setPhase] = useState<Phase>({ kind: "form" });
  const [picked, setPicked] = useState<Tool | null>(null);
  const [current, setCurrent] = useState(false);
  const tool = picked ?? TOOLS[0];
  const found = importable.find((i) => i.current && i.tool === tool &&
    !accounts.some((a) => a.tool === tool && a.email.toLowerCase() === i.email.toLowerCase()));
  const installed = (t: Tool) => !!status[t]?.path;
  const missing = !current && status[tool] !== undefined && !installed(tool);
  const label = TOOL_LABEL[tool];

  // Pick the next unused colour each time the sheet opens.
  useEffect(() => {
    if (open) {
      setPhase({ kind: "form" });
      setColor(defaultColor);
      setPicked(prefill?.tool ?? null);
      setCurrent(!!prefill?.current);
      setName(prefill?.name ?? "");
      setEmail(prefill?.email ?? "");
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, prefill]);

  const reset = () => {
    setName("");
    setEmail("");
    setColor(defaultColor);
    setPhase({ kind: "form" });
  };

  const close = () => {
    if (phase.kind === "waiting") onCancel();
    onOpenChange(false);
  };

  const submit = async (e: { preventDefault(): void }) => {
    e.preventDefault();
    setPhase({ kind: "waiting" });
    try {
      await onSignIn(tool, name.trim(), color, email.trim(), current);
      onOpenChange(false);
    } catch (err) {
      setPhase({ kind: "error", message: String(err) });
    }
  };

  return (
    <Dialog.Root open={open} onOpenChange={(o) => (o ? onOpenChange(true) : close())}>
      <AnimatePresence>
        {open && (
          <Dialog.Portal forceMount>
            <Dialog.Overlay asChild forceMount>
              <motion.div
                className="fixed inset-0 bg-black/30"
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
              />
            </Dialog.Overlay>
            <Dialog.Content asChild forceMount onInteractOutside={(e) => phase.kind === "waiting" && e.preventDefault()}>
              <motion.div
                data-color={color}
                className={`sheet ${picked ? "p-5" : "top-[12vh] max-w-[340px] p-4"}`}
                initial={{ y: 40, opacity: 0 }}
                animate={{ y: 0, opacity: 1 }}
                exit={{ y: 40, opacity: 0 }}
                transition={{ type: "spring", stiffness: 380, damping: 34 }}
              >
                <div className={`relative flex items-start justify-between gap-4 ${picked ? "mb-5" : "mb-3"}`}>
                  {picked && <span className="mt-0.5"><ProviderLogo tool={tool} size={24} /></span>}
                  <div className="min-w-0 flex-1">
                    <Dialog.Title className={picked ? "text-base font-bold" : "border-b border-line pb-3 text-[15px] font-bold"}>
                      {!picked ? "Add account" : current ? "Save current login" : `Add a ${TOOL_TEXT[tool].provider} account`}
                    </Dialog.Title>
                    <Dialog.Description className={picked ? "mt-1 text-[13px] text-muted" : "mt-2 text-[13px]"}>
                      {!picked ? "Choose a provider" : current && tool === "antigravity" ? "Save this session for future switches. The bundled helper manages Google credentials and checks quotas." : current
                        ? `Rota saves the login ${label} is using now${email && !hidden ? ` (${email})` : ""}. No sign-in needed.`
                        : TOOL_TEXT[tool].signInPrompt}
                    </Dialog.Description>
                  </div>
                  <Dialog.Close className={`grid size-8 place-items-center rounded-lg text-muted hover:bg-sunken hover:text-ink ${picked ? "" : "absolute -right-1 -top-1"}`} aria-label="Close">
                    <X size={16} />
                  </Dialog.Close>
                </div>

                {!picked ? (
                  <div className="grid">
                    {providerOrder.map((t) => {
                      const count = accounts.filter((a) => a.tool === t).length;
                      return (
                        <button key={t} onClick={() => setPicked(t)} className="flex items-center gap-2.5 border-b border-line px-2 py-3.5 text-left hover:bg-sunken">
                          <ProviderLogo tool={t} size={28} />
                          <span className="flex-1">
                            <span className="block text-[13px] font-bold">{TOOL_LABEL[t]}</span>
                            <span className="text-xs text-muted">
                              {count ? `${count} account${count === 1 ? "" : "s"}` : status[t] && !installed(t) ? "Installation required" : "Add your first account"}
                            </span>
                          </span>
                          <ChevronRight size={13} />
                        </button>
                      );
                    })}
                  </div>
                ) : phase.kind === "waiting" && current ? (
                  <p className="text-[13px] text-muted" aria-live="polite">Saving…</p>
                ) : phase.kind === "waiting" ? (
                  <div className="grid gap-5" aria-live="polite">
                    <div className="flex items-center gap-3 rounded-xl bg-acc-soft p-4">
                      <span className="relative flex size-3">
                        <span className="absolute inline-flex size-full animate-ping rounded-full bg-acc opacity-60" />
                        <span className="relative inline-flex size-3 rounded-full bg-acc" />
                      </span>
                      <p className="text-[13px]">
                        {TOOL_TEXT[tool].signInWaiting(hidden ? "" : email)}
                      </p>
                    </div>
                    <Button onClick={close} className="justify-self-start">Cancel sign-in</Button>
                  </div>
                ) : (
                  <div className="grid gap-4">
                    <div className="flex flex-wrap items-center gap-3 text-[13px] font-semibold">
                      <button className="text-muted hover:text-ink" onClick={() => {
                        reset();
                        setCurrent(false);
                        setPicked(null);
                      }}>← Providers</button>
                      {(found || current) && (
                        <button className="text-acc hover:underline" onClick={() => {
                          reset();
                          setCurrent(!current);
                          if (!current && found) {
                            setEmail(found.email);
                            setName(found.suggestedName);
                          }
                        }}>{current ? "Sign in with another account" : "Save current login"}</button>
                      )}
                    </div>
                    {missing ? (
                      <ToolMissing tools={[tool]} compact onCheck={() => onCheckTool(tool)} />
                    ) : (
                      <form className="grid gap-4" onSubmit={submit}>
                        <label className="grid gap-1.5">
                          <span className="text-[13px] font-semibold">Name</span>
                          <input
                            autoFocus
                            value={name}
                            onChange={(e) => setName(e.target.value)}
                            placeholder="Work, Personal, Client X"
                            className="h-10 rounded-lg border border-line bg-sunken px-3 outline-none placeholder:text-muted focus:border-acc"
                          />
                        </label>
                        {!current && tool === "claude" && <label className="grid gap-1.5">
                          <span className="text-[13px] font-semibold">Email (optional)</span>
                          <input
                            type="email"
                            value={email}
                            onChange={(e) => setEmail(e.target.value)}
                            placeholder="Fills in the sign-in page for you"
                            className="h-10 rounded-lg border border-line bg-sunken px-3 outline-none placeholder:text-muted focus:border-acc"
                          />
                        </label>}
                        <div className="grid gap-2">
                          <span className="text-[13px] font-semibold">Colour</span>
                          <ColorPicker value={color} onChange={setColor} />
                        </div>
                        {phase.kind === "error" && (
                          <p className="rounded-lg bg-alert/10 px-3 py-2 text-[13px] text-alert" role="alert">{phase.message}</p>
                        )}
                        <Button type="submit" variant="solid" className="mt-1 h-10 justify-center">
                          {current ? "Save current login" : TOOL_TEXT[tool].signInButton}
                        </Button>
                      </form>
                    )}
                  </div>
                )}
              </motion.div>
            </Dialog.Content>
          </Dialog.Portal>
        )}
      </AnimatePresence>
    </Dialog.Root>
  );
}
