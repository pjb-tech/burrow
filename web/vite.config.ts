import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";

// Tauri serves the built files itself (no CORS headers), so module scripts must not be "crossorigin",
// or the release window is blank.
const noCrossorigin = (): Plugin => ({
  name: "no-crossorigin",
  enforce: "post",
  transformIndexHtml: (html) => html.replace(/ crossorigin/g, ""),
});

// Tauri loads the built files from dist/ (src-tauri/tauri.conf.json, build.frontendDist).
export default defineConfig({
  plugins: [react(), noCrossorigin()],
  base: "./",
  clearScreen: false,
  server: { port: 5174, strictPort: true },
  build: { outDir: "dist", emptyOutDir: true, target: "es2022", sourcemap: false },
});
