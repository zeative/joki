import { getCurrentWindow } from "@tauri-apps/api/window";
import "@fontsource-variable/gabarito";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { IslandWindow } from "./IslandWindow";
import "./style.css";

const panel = getCurrentWindow().label === "panel";
document.documentElement.classList.add(panel ? "panel" : "main");

createRoot(document.getElementById("root")!).render(
  <StrictMode>{panel ? <IslandWindow /> : <App />}</StrictMode>,
);
