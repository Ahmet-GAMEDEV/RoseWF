import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  // Only scan src/ for dependencies; src-tauri/target is huge.
  optimizeDeps: { entries: ["src/**/*.{ts,tsx}"] },
  server: {
    // Not FrameForge's port, so both can run from source at once.
    port: 1432,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
});
