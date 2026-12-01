import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { resolve } from "node:path";

// Multi-entry island build (D84). Each slice-4+ interactive page
// is one entry; Vite bundles each into `static/js/islands/<name>.js`
// which Zola picks up unchanged via `<script type="module">`.
export default defineConfig({
  plugins: [svelte()],
  build: {
    outDir: "static/js/islands",
    emptyOutDir: true,
    sourcemap: true,
    rollupOptions: {
      input: {
        play: resolve(__dirname, "svelte/play/index.ts"),
      },
      output: {
        entryFileNames: "[name].js",
        chunkFileNames: "[name]-[hash].js",
        assetFileNames: "[name][extname]",
      },
    },
  },
});
