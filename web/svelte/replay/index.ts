import { mount } from "svelte";
import App from "./App.svelte";

const target = document.getElementById("replay-island");
if (!target) {
  throw new Error("missing #replay-island mount point");
}
const logPath = target.dataset.logPath ?? "";
const agent0 = target.dataset.agent0 ?? "seat 0";
const agent1 = target.dataset.agent1 ?? "seat 1";
const wasmBase = target.dataset.wasmBase ?? "/wasm/";
mount(App, {
  target,
  props: { logPath, agents: [agent0, agent1] as [string, string], wasmBase },
});
