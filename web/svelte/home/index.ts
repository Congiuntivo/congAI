import { mount } from "svelte";
import Preview from "./Preview.svelte";

const target = document.getElementById("home-preview");
if (!target) {
  throw new Error("missing #home-preview mount point");
}
const wasmBase = target.dataset.wasmBase ?? "/wasm/";
mount(Preview, { target, props: { wasmBase } });
