import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  // Only scan src/ for dependencies; src-tauri/target is huge.
  optimizeDeps: { entries: ["src/**/*.{ts,tsx}"] },
  build: {
    target: "es2022",
    rollupOptions: {
      output: {
        // Everything else is split by the `lazy` imports in src/.
        manualChunks(id) {
          if (/node_modules\/(react|react-dom|scheduler)\//.test(id)) return "vendor-react";
          if (id.includes("node_modules/@tauri-apps/")) return "vendor-tauri";
        },
      },
    },
  },
  server: {
    // Not FrameForge's port, so both can run from source at once.
    port: 1432,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
});
