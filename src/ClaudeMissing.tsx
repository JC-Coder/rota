import { useState } from "react";
import { Check, Copy, RefreshCw } from "lucide-react";
import { Button } from "./components";
import { isMac } from "./shortcut";

const isWindows = /Windows/.test(navigator.userAgent);

const INSTALL: { label: string; command: string }[] = isWindows
  ? [
      { label: "In PowerShell", command: "irm https://claude.ai/install.ps1 | iex" },
      { label: "Or with npm", command: "npm install -g @anthropic-ai/claude-code" },
    ]
  : [
      { label: "In Terminal", command: "curl -fsSL https://claude.ai/install.sh | bash" },
      ...(isMac ? [{ label: "Or with Homebrew", command: "brew install --cask claude-code" }] : []),
      { label: "Or with npm", command: "npm install -g @anthropic-ai/claude-code" },
    ];

/** Shown when Rota can't find the `claude` program it signs in with. */
export function ClaudeMissing({ onCheck, compact }: { onCheck(): Promise<void>; compact?: boolean }) {
  const [checking, setChecking] = useState(false);
  return (
    <div className="grid gap-5 rounded-2xl border border-line bg-surface p-6">
      {!compact && (
        <div>
          <h2 className="text-lg font-bold tracking-tight">Install Claude Code first</h2>
          <p className="mt-1 text-[13px] text-muted">
            Rota signs in through Claude Code and switches the account it uses. It isn't installed on this computer, or Rota can't find it.
          </p>
        </div>
      )}
      <div className="grid gap-3">
        {INSTALL.map((i) => (
          <Command key={i.command} label={i.label} command={i.command} />
        ))}
      </div>
      <div className="flex items-center gap-3">
        <Button
          variant="solid"
          className="h-10"
          icon={<RefreshCw size={15} className={checking ? "animate-spin" : ""} />}
          onClick={async () => {
            setChecking(true);
            await onCheck().finally(() => setChecking(false));
          }}
        >
          Check again
        </Button>
        <p className="text-xs text-muted">After installing, open a new terminal once so the install finishes.</p>
      </div>
    </div>
  );
}

function Command({ label, command }: { label: string; command: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="grid gap-1.5">
      <span className="text-[13px] font-semibold">{label}</span>
      <div className="flex items-center gap-2 rounded-lg bg-sunken py-1.5 pl-3 pr-1.5">
        <code className="min-w-0 flex-1 select-text truncate font-mono text-[12px]" title={command}>{command}</code>
        <button
          className="grid size-7 shrink-0 place-items-center rounded-md text-muted hover:bg-line hover:text-ink"
          aria-label="Copy command"
          title="Copy"
          onClick={() =>
            navigator.clipboard.writeText(command).then(() => {
              setCopied(true);
              window.setTimeout(() => setCopied(false), 1500);
            })
          }
        >
          {copied ? <Check size={14} /> : <Copy size={14} />}
        </button>
      </div>
    </div>
  );
}
