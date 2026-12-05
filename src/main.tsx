import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import Panel from "./Panel";
import { apiPromise } from "./api";
import "./styles.css";

const tauri = (window as { __TAURI_INTERNALS__?: { metadata: { currentWindow: { label: string } } } }).__TAURI_INTERNALS__;
const view = tauri ? tauri.metadata.currentWindow.label : location.hash === "#panel" ? "panel" : "main";
const root = document.documentElement;
root.dataset.view = view;
if (navigator.userAgent.includes("Mac")) root.dataset.platform = "mac";
apiPromise
  .then((a) => a.windowGlass())
  .then((glass) => {
    if (glass) root.dataset.glass = "";
  })
  .catch(() => {});

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>{view === "panel" ? <Panel /> : <App />}</React.StrictMode>,
);
