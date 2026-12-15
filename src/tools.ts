import { TOOLS, TOOL_LABEL, type Tool } from "./types";

export const TOOL_NAMES = TOOLS.map((t) => TOOL_LABEL[t]).join(", ").replace(/, ([^,]*)$/, " or $1");

interface ToolText {
  /** What a running session of the tool is called. */
  session: string;
  /** Short name of the account provider, for "Add a … account". */
  provider: string;
  signInButton: string;
  signInPrompt: string;
  signInWaiting(email: string): string;
  orgLabel: string;
  /** Shown where an account has no meter; `checked` is true once Rota has fetched usage for it. */
  noMeter(checked: boolean, managedByTeam: boolean): string;
  /** The line under the meters about paying past the limit, or null when the tool has no such setting. */
  extraUsage(on: boolean): string | null;
}

export const TOOL_TEXT: Record<Tool, ToolText> = {
  claude: {
    session: "Claude",
    provider: "Claude",
    signInButton: "Sign in with Claude",
    signInPrompt: "You'll sign in on Claude's website. The login is saved to this account only.",
    signInWaiting: (email) => `Finish signing in in your browser${email ? ` as ${email}` : ""}. Rota picks it up automatically.`,
    orgLabel: "Organization",
    noMeter: () => "Usage shows up once Claude Code has renewed this login.",
    extraUsage: (on) =>
      on
        ? "Extra usage is on: Claude keeps working past these limits and bills the overage."
        : "Extra usage is off: Claude stops at these limits until they reset.",
  },
  grok: {
    session: "Grok Build",
    provider: "Grok",
    signInButton: "Sign in with Grok",
    signInPrompt: "Your browser will open to sign in to Grok. Come back here when you're done.",
    signInWaiting: () => "Finish signing in to Grok in your browser. Rota picks it up automatically.",
    orgLabel: "Team",
    noMeter: (checked, managed) => (checked && managed ? "Usage is managed by your team" : "Usage isn't available yet"),
    extraUsage: (on) => `Pay as you go: ${on ? "on" : "off"}`,
  },
  antigravity: {
    session: "Antigravity",
    provider: "Google",
    signInButton: "Continue with Google",
    signInPrompt: "Rota saves your current CLI session before signing out to add another Google account. The bundled helper manages sessions and checks quotas.",
    signInWaiting: (email) => `Choose ${email || "your Google account"} in the browser. Restart Antigravity after signing in.`,
    orgLabel: "Organization",
    noMeter: () => "Save your current Antigravity login to see usage.",
    extraUsage: () => null,
  },
  codex: {
    session: "Codex",
    provider: "Codex",
    signInButton: "Sign in with ChatGPT",
    signInPrompt: "Your browser will open to sign in to ChatGPT. Come back here when you're done.",
    signInWaiting: () => "Finish signing in to ChatGPT in your browser. Rota picks it up automatically.",
    orgLabel: "Workspace",
    noMeter: (checked) => (checked ? "No usage limit shown for this plan" : "Usage shows up once Rota has checked this account."),
    extraUsage: () => null,
  },
};
