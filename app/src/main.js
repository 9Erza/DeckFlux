import { getCurrentWindow } from "@tauri-apps/api/window";
import { mount } from "svelte";
import App from "./App.svelte";
import Panel from "./Panel.svelte";
import "./app.css";

// The on-screen deck is a window of its own, with the same files.
const panel = window.__TAURI_INTERNALS__?.metadata?.currentWindow && getCurrentWindow().label === "panel";
mount(panel ? Panel : App, { target: document.body });
