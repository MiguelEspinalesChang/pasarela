import { defineConfig } from "vite";
import tailwindcss from "@tailwindcss/vite";
import { buildDate } from "./src/version";

const host = process.env.TAURI_DEV_HOST;

// Vite options tailored for Tauri development.
export default defineConfig({
  plugins: [tailwindcss()],
  // Shown next to the version in the UI (see src/version.ts).
  define: { __BUILD_DATE__: JSON.stringify(buildDate(new Date())) },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    target: "safari16",
    outDir: "dist",
  },
});
