import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  build: {
    modulePreload: { polyfill: false },
    rollupOptions: {
      input: ["index.html", "signed-out.html", "closed.html"],
      output: {
        manualChunks(id) {
          if (id.includes("/node_modules/react/") || id.includes("/node_modules/react-dom/") || id.includes("/node_modules/scheduler/")) {
            return "vendor-react";
          }
          if (id.includes("/node_modules/lucide-react/")) {
            return "vendor-icons";
          }
          if (id.endsWith("/src/native.ts") || id.includes("/node_modules/@tauri-apps/")) {
            return "shell-core";
          }
          if (id.includes("/src/shell/")) {
            const file = id.slice(id.lastIndexOf("/") + 1);
            if ([
              "api.js", "archives.js", "brain-data.js", "i18n.js", "icons.js",
              "import-reader.js", "native-host.js", "native-notices.js", "portraits.js",
              "records.js", "schedule-language.js", "session-drafts.js", "settings-ui.js",
              "state.js", "time.js", "ui.js", "validation.js",
            ].includes(file)) {
              return "shell-core";
            }
            if ([
              "account-removal.js", "activity-data.js", "activity.js", "apps.js",
              "connections.js", "devices.js", "discovery-view.js", "discovery.js",
              "editor.js", "export-data.js", "folder-picker.js", "folders.js",
              "knowledge.js", "local-session.js", "local-tools.js", "model-picker.js",
              "native-settings.js", "notifications.js", "organization.js", "people.js",
              "providers.js", "settings-search.js", "shortcuts.js", "site-reader.js",
              "skills.js", "sources.js", "todos.js", "transcription.js", "websites.js",
            ].includes(file)) {
              return "shell-features";
            }
          }
          return undefined;
        },
      },
    },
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
    environment: "jsdom",
    globals: true,
    setupFiles: "./src/test/setup.ts",
    css: { include: /(rain|style)\.css\?raw$/ },
  },
});
