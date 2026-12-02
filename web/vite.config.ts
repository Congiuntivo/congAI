import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { resolve } from "node:path";

// Multi-entry island build (D84). Each interactive page is one
// entry; Vite bundles each into `static/js/islands/<name>.js`
// which Zola picks up unchanged via `<script type="module">`.
// CSS is not split: both entries share `board.svelte`, and a split
// build puts its styles in a shared chunk's css file that no
// template links. One `style.css` keeps the `<link>` honest.
export default defineConfig({
  plugins: [svelte()],
  // Zola owns the static tree (`web/static/` is copied verbatim into
  // the site), and Zola's output dir is `public/` — Vite's default
  // `publicDir`, which would copy the previous Zola build into the
  // islands output on every build. Vite has no public dir here.
  publicDir: false,
  build: {
    outDir: "static/js/islands",
    emptyOutDir: true,
    sourcemap: true,
    cssCodeSplit: false,
    rollupOptions: {
      input: {
        play: resolve(__dirname, "svelte/play/index.ts"),
        home: resolve(__dirname, "svelte/home/index.ts"),
        replay: resolve(__dirname, "svelte/replay/index.ts"),
      },
      output: {
        entryFileNames: "[name].js",
        chunkFileNames: "[name]-[hash].js",
        assetFileNames: "[name][extname]",
      },
    },
  },
});
