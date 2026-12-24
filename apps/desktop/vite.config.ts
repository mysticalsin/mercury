import react from "@vitejs/plugin-react";
import { searchForWorkspaceRoot } from "vite";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  build: {
    modulePreload: { polyfill: false },
    rollupOptions: { input: ["index.html", "signed-out.html", "closed.html", "sign-in.html", "join.html"] },
  },
  worker: { format: "es" },
  server: {
    host: "127.0.0.1",
    port: 1420,
    strictPort: true,
    // The Help menu shows two pages of docs/.
    fs: { allow: [searchForWorkspaceRoot(process.cwd()), "../../docs"] },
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
    css: { include: /(rain|style|native)\.css\?raw$/ },
  },
});
