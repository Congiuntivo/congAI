import { mount } from "svelte";
import App from "./App.svelte";

const target = document.getElementById("play-island");
if (!target) {
  throw new Error("missing #play-island mount point");
}
const wasmBase = target.dataset.wasmBase ?? "/wasm/";
mount(App, { target, props: { wasmBase } });
