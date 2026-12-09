import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";
import SettingsApp from "./SettingsApp.svelte";

const isSettingsWindow =
  new URLSearchParams(window.location.search).get("window") === "settings";

const app = mount(isSettingsWindow ? SettingsApp : App, {
  target: document.getElementById("app")!,
});

export default app;
