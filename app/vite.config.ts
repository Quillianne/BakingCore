import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [svelte()],
  // Keeps the errors of the Rust build on screen.
  clearScreen: false,
  server: {
    // Tauri opens this address, see `devUrl` in tauri.conf.json.
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    // The oldest web views the app can meet: WebKitGTK and macOS 13.
    target: ["safari16", "chrome111"],
    rolldownOptions: {
      // The menu above the game is a page of its own, without access to the app.
      input: ["index.html", "menu.html"],
    },
  },
});
