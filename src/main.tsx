import { getCurrentWindow } from "@tauri-apps/api/window";
import "@fontsource-variable/gabarito";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { Overlay } from "./Overlay";
import { IslandWindow } from "./IslandWindow";
import "./style.css";

const { label } = getCurrentWindow();
const views: Record<string, () => React.ReactNode> = { panel: IslandWindow, overlay: Overlay, main: App };
const View = views[label] ?? App;
document.documentElement.classList.add(label === "main" ? "main" : "panel");

createRoot(document.getElementById("root")!).render(
  <StrictMode><View /></StrictMode>,
);
