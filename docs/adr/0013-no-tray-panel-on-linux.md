# 0013. No tray panel on Linux

Status: Accepted · 2026-12-08

## Context

On a Mac and on Windows, clicking the tray icon opens a small panel window with meters and switch buttons, positioned next to the icon. On Linux, Tauri's tray goes through AppIndicator. AppIndicator sends no click events, and any click opens the tray menu. Wayland also doesn't let apps place their own windows, so a panel couldn't be put next to the icon anyway.

## Decision

Don't create the panel window on Linux (`#[cfg(not(target_os = "linux"))]` around `create_panel`). The tray menu is the quick switcher there. It lists the accounts so you can switch with one click, and has Open Rota for the full window.

## Consequences

- Linux users don't get the panel's meters and suggestion line in the tray. They see them in the main window.
- The panel code still compiles on Linux. If it were ever reached, `toggle_panel` falls back to showing the main window.
- Revisit this if Tauri starts sending tray click events on Linux, or if a reliable way to position windows on Wayland appears.
