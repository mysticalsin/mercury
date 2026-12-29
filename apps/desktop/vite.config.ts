import { execFileSync } from "node:child_process";
import react from "@vitejs/plugin-react";
import { searchForWorkspaceRoot } from "vite";
import { defineConfig } from "vitest/config";
import { version } from "./package.json";

// The commit and its day say which build this is. A source folder without git has none.
function buildName() {
  try {
    return execFileSync("git", ["log", "-1", "--format=%h of %cs"], { stdio: ["ignore", "pipe", "ignore"] }).toString().trim();
  } catch {
    return "";
  }
}

export default defineConfig({
  plugins: [react()],
  define: { __MERCURY_VERSION__: JSON.stringify(version), __MERCURY_BUILD__: JSON.stringify(buildName()) },
  build: {
    modulePreload: { polyfill: false },
    rollupOptions: {
      input: ["index.html", "signed-out.html", "closed.html", "sign-in.html", "join.html"],
      output: {
        manualChunks(id) {
          if (id.includes("node_modules/react/") || id.includes("node_modules/react-dom/") || id.includes("node_modules/scheduler/")) {
            return "react-vendor";
          }
        },
      },
    },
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
    css: { include: /\.css\?raw$/ },
  },
});
