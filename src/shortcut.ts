// Global shortcuts are stored as accelerators like "Alt+Shift+R", the format Tauri's
// global-shortcut plugin parses.

export const isMac = /Mac|iPhone|iPad/.test(navigator.userAgent);
const isWindows = /Windows/.test(navigator.userAgent);

const NAMED: Record<string, string> = {
  Space: "Space",
  Comma: "Comma",
  Period: "Period",
  Slash: "Slash",
  Semicolon: "Semicolon",
  Quote: "Quote",
  BracketLeft: "BracketLeft",
  BracketRight: "BracketRight",
  Backslash: "Backslash",
  Backquote: "Backquote",
  Minus: "Minus",
  Equal: "Equal",
  ArrowUp: "ArrowUp",
  ArrowDown: "ArrowDown",
  ArrowLeft: "ArrowLeft",
  ArrowRight: "ArrowRight",
};

function keyName(code: string): string | null {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
  return NAMED[code] ?? null;
}

/** The accelerator for a key press, or null while only modifiers are held or the combo would get in the way of typing. */
export function toAccelerator(e: KeyboardEvent | React.KeyboardEvent): string | null {
  const key = keyName(e.code);
  if (!key) return null;
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Control");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push(isMac ? "Command" : "Super");
  const fKey = /^F\d+$/.test(key);
  if (!fKey && (mods.length === 0 || (mods.length === 1 && mods[0] === "Shift"))) return null;
  return [...mods, key].join("+");
}

const MAC_SYMBOLS: Record<string, string> = { Control: "⌃", Alt: "⌥", Shift: "⇧", Command: "⌘" };
const KEY_LABELS: Record<string, string> = {
  Comma: ",", Period: ".", Slash: "/", Semicolon: ";", Quote: "'", BracketLeft: "[", BracketRight: "]",
  Backslash: "\\", Backquote: "`", Minus: "-", Equal: "=", ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→",
};

export function shortcutLabel(accelerator: string): string {
  const parts = accelerator.split("+");
  const key = parts.pop() ?? "";
  const keyLabel = KEY_LABELS[key] ?? key;
  if (isMac) return parts.map((m) => MAC_SYMBOLS[m] ?? m).join("") + keyLabel;
  return [...parts.map((m) => (m === "Control" ? "Ctrl" : m === "Super" ? (isWindows ? "Win" : "Super") : m)), keyLabel].join("+");
}
