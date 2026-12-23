import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  build: {
    modulePreload: { polyfill: false },
    rollupOptions: { input: ["index.html", "signed-out.html", "closed.html"] },
  },
  worker: { format: "es" },
  server: {
    host: "127.0.0.1",
    port: 1420,
    strictPort: true,
    proxy: {
      "/api": "http://127.0.0.1:47200",
      "/mcp": "http://127.0.0.1:47200",
    },
  },
  test: {
    // Opening the whole interface takes seconds when the machine also builds.
    hookTimeout: 30_000,
    testTimeout: 20_000,
    environment: "jsdom",
    globals: true,
    setupFiles: "./src/test/setup.ts",
    css: { include: /(rain|style)\.css\?raw$/ },
  },
});
