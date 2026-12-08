# 0014. No global shortcut on Wayland

Status: Accepted · 2026-12-08

## Context

The global shortcut plugin uses X11 key grabs on Linux. On a Wayland session, registering a shortcut through XWayland appears to work, but the keys only arrive while an X11 app is focused. With no X server at all, it silently does nothing. Either way, Settings would show a shortcut that never works.

## Decision

On a Linux Wayland session (`XDG_SESSION_TYPE=wayland`, or `WAYLAND_DISPLAY` set), `apply_shortcut` refuses with a message that tells the person to add a shortcut in their desktop's keyboard settings that runs Rota. Rota allows only one running copy, so starting it again brings the open window forward. X11 sessions keep the built-in shortcut.

## Consequences

- People on Wayland, the default on recent Ubuntu and Fedora, set the shortcut in their desktop settings instead of in Rota.
- A shortcut saved earlier under X11 is refused when Rota starts on Wayland. The failure is only logged.
- Revisit this once the shortcut plugin supports the XDG GlobalShortcuts portal.
