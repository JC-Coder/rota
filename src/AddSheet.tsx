import { useEffect, useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { AnimatePresence, motion } from "motion/react";
import { X } from "lucide-react";
import type { AccountColor } from "./types";
import { Button, ColorPicker } from "./components";

type Phase = { kind: "form" } | { kind: "waiting" } | { kind: "error"; message: string };

/** Name and email to start with. `current` means the login Claude Code uses now, added without signing in. */
export type Prefill = { name: string; email: string; current?: boolean };

export function AddSheet({ open, onOpenChange, defaultColor, prefill, onSignIn, onCancel }: {
  open: boolean;
  prefill?: Prefill | null;
  onOpenChange(o: boolean): void;
  defaultColor: AccountColor;
  /** Resolves when the account is saved; rejects with a message. */
  onSignIn(name: string, color: AccountColor, email: string): Promise<void>;
  onCancel(): void;
}) {
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [color, setColor] = useState<AccountColor>(defaultColor);
  const [phase, setPhase] = useState<Phase>({ kind: "form" });
  const current = !!prefill?.current;

  // Pick the next unused colour each time the sheet opens.
  useEffect(() => {
    if (open && phase.kind === "form") {
      setColor(defaultColor);
      if (prefill) {
        setName(prefill.name);
        setEmail(prefill.email);
      }
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const reset = () => {
    setName("");
    setEmail("");
    setColor(defaultColor);
    setPhase({ kind: "form" });
  };

  const close = () => {
    if (phase.kind === "waiting") onCancel();
    onOpenChange(false);
    setTimeout(reset, 200);
  };

  const submit = async (e: { preventDefault(): void }) => {
    e.preventDefault();
    setPhase({ kind: "waiting" });
    try {
      await onSignIn(name.trim(), color, email.trim());
      onOpenChange(false);
      setTimeout(reset, 200);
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
                className="fixed inset-x-0 bottom-0 mx-auto max-w-md rounded-t-2xl border border-line bg-surface p-6 shadow-[0_-8px_40px_rgba(15,23,35,0.18)] focus:outline-none sm:bottom-auto sm:top-[12vh] sm:rounded-2xl"
                initial={{ y: 40, opacity: 0 }}
                animate={{ y: 0, opacity: 1 }}
                exit={{ y: 40, opacity: 0 }}
                transition={{ type: "spring", stiffness: 380, damping: 34 }}
              >
                <div className="mb-5 flex items-start justify-between gap-4">
                  <div>
                    <Dialog.Title className="text-lg font-bold tracking-tight">
                      {current ? "Add your current login" : "Add a Claude account"}
                    </Dialog.Title>
                    <Dialog.Description className="mt-1 text-[13px] text-muted">
                      {current
                        ? `Rota saves the login Claude Code is using now${email ? ` (${email})` : ""}. No sign-in needed.`
                        : "You'll sign in on Claude's website. The login is saved to this account only."}
                    </Dialog.Description>
                  </div>
                  <Dialog.Close className="grid size-8 place-items-center rounded-lg text-muted hover:bg-sunken hover:text-ink" aria-label="Close">
                    <X size={16} />
                  </Dialog.Close>
                </div>

                {phase.kind === "waiting" && current ? (
                  <p className="text-[13px] text-muted" aria-live="polite">Saving…</p>
                ) : phase.kind === "waiting" ? (
                  <div className="grid gap-5" aria-live="polite">
                    <div className="flex items-center gap-3 rounded-xl bg-acc-soft p-4">
                      <span className="relative flex size-3">
                        <span className="absolute inline-flex size-full animate-ping rounded-full bg-acc opacity-60" />
                        <span className="relative inline-flex size-3 rounded-full bg-acc" />
                      </span>
                      <p className="text-[13px]">
                        Finish signing in in your browser{email ? ` as ${email}` : ""}. Rota picks it up automatically.
                      </p>
                    </div>
                    <Button onClick={close} className="justify-self-start">Cancel sign-in</Button>
                  </div>
                ) : (
                  <form className="grid gap-4" onSubmit={submit}>
                    <label className="grid gap-1.5">
                      <span className="text-[13px] font-semibold">Name</span>
                      <input
                        autoFocus
                        value={name}
                        onChange={(e) => setName(e.target.value)}
                        placeholder="Work, Personal, Client X"
                        className="h-10 rounded-lg border border-line bg-paper px-3 outline-none placeholder:text-muted focus:border-acc"
                      />
                    </label>
                    {!current && <label className="grid gap-1.5">
                      <span className="text-[13px] font-semibold">Email (optional)</span>
                      <input
                        type="email"
                        value={email}
                        onChange={(e) => setEmail(e.target.value)}
                        placeholder="Fills in the sign-in page for you"
                        className="h-10 rounded-lg border border-line bg-paper px-3 outline-none placeholder:text-muted focus:border-acc"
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
                      {current ? "Add account" : "Sign in with Claude"}
                    </Button>
                  </form>
                )}
              </motion.div>
            </Dialog.Content>
          </Dialog.Portal>
        )}
      </AnimatePresence>
    </Dialog.Root>
  );
}
