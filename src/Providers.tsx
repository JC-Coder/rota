import { useEffect, useMemo, useState } from "react";
import { Ellipsis } from "lucide-react";
import { TOOLS, TOOL_LABEL, type Account, type Tool } from "./types";
import { peak } from "./format";
import claude from "./logos/claude.svg";
import codex from "./logos/codex.svg";
import grok from "./logos/grok.svg";

export const providerOrder = [...TOOLS].sort((a, b) => TOOL_LABEL[a].localeCompare(TOOL_LABEL[b]));
const logos = { claude, codex, grok };
const PROVIDER_KEY = "rota.provider";

export function ProviderLogo({ tool, size = 20 }: { tool: Tool; size?: number }) {
  if (tool === "antigravity") return (
    <svg aria-hidden width={size} height={size} viewBox="0 0 24 24" className="shrink-0" fill="currentColor">
      <path d="M1 19C7 19 5 4 12 4s5 15 11 15c-7 3-7-10-11-10S8 22 1 19Z" />
    </svg>
  );
  // Grok's monochrome mark follows the current theme.
  return tool === "grok"
    ? <span aria-hidden className="shrink-0 bg-current" style={{ width: size, height: size, mask: `url("${grok}") center / contain no-repeat` }} />
    : <img alt="" width={size} height={size} className="shrink-0" src={logos[tool]} />;
}

// Only the viewed provider is shared between windows. Each tool keeps its own live login.
export function useProviders(accounts: Account[] | null) {
  const [picked, setPicked] = useState(() => {
    try {
      return localStorage.getItem(PROVIDER_KEY);
    } catch {
      return null;
    }
  });
  useEffect(() => {
    const sync = (e: StorageEvent) => {
      if (e.key === PROVIDER_KEY) setPicked(e.newValue);
    };
    window.addEventListener("storage", sync);
    return () => window.removeEventListener("storage", sync);
  }, []);

  const sections = useMemo(() => providerOrder.flatMap((tool) => {
    const list = accounts?.filter((a) => a.tool === tool);
    if (!list?.length) return [];
    return [{ tool, live: list.find((a) => a.isLive) ?? null, bench: list.filter((a) => !a.isLive) }];
  }), [accounts]);
  const selected = sections.find((s) => s.tool === picked) ?? sections[0];
  const select = (tool: Tool) => {
    setPicked(tool);
    try {
      localStorage.setItem(PROVIDER_KEY, tool);
    } catch {
      // Browsing still works when the webview cannot persist preferences.
    }
  };
  return { sections, selected, select };
}

export function Providers({ sections, selected, select, threshold, panel = false }: ReturnType<typeof useProviders> & { threshold?: number; panel?: boolean }) {
  if (sections.length < 2) return null;
  const visible = sections.slice(0, 3);
  if (!visible.includes(selected)) visible[2] = selected;
  const more = sections.filter((s) => !visible.includes(s));
  return (
    <nav aria-label="Providers" className={panel ? "flex flex-1 items-center justify-between" : "flex w-full justify-between gap-1 overflow-x-auto border-b border-line py-3 sm:sticky sm:top-4 sm:max-h-[calc(100vh-2rem)] sm:w-40 sm:shrink-0 sm:flex-col sm:overflow-y-auto sm:border-0 sm:pr-3"}>
      {(panel ? visible : sections).map(({ tool, live }) => {
        const active = selected.tool === tool;
        const warning = live && peak(live) >= (threshold ?? 85);
        const label = TOOL_LABEL[tool] + (warning ? " — near usage limit" : "");
        return (
          <button key={tool} title={label} aria-label={label} aria-pressed={active} onClick={() => select(tool)}
            className={`relative flex h-9 shrink-0 items-center gap-2.5 rounded-lg px-2 text-[13px] font-bold ${!panel && active ? "sm:bg-sunken" : "hover:bg-sunken"}`}>
            <ProviderLogo tool={tool} size={23} />
            {active ? TOOL_LABEL[tool] : !panel && <span className="hidden font-medium sm:inline">{TOOL_LABEL[tool]}</span>}
            {warning && <span className="absolute right-0.5 top-0.5 size-1.5 rounded-full bg-soon" />}
          </button>
        );
      })}
      {panel && more.length > 0 && (
        <label className="relative grid size-8 place-items-center rounded-lg hover:bg-sunken">
          <Ellipsis size={16} />
          <select aria-label="More providers" value="" onChange={(e) => select(e.target.value as Tool)} className="absolute inset-0 w-full cursor-pointer opacity-0">
            <option value="" disabled>More providers</option>
            {more.map(({ tool }) => <option key={tool} value={tool}>{TOOL_LABEL[tool]}</option>)}
          </select>
        </label>
      )}
    </nav>
  );
}
