import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import PaletteApp from "./PaletteApp";
import "./styles.css";

// The same page serves both windows: the main app, and the small floating palette the hotkeys open.
const palette = new URLSearchParams(location.search).has("palette");
if (palette) document.documentElement.classList.add("palette-window");

createRoot(document.getElementById("root")!).render(<StrictMode>{palette ? <PaletteApp /> : <App />}</StrictMode>);
