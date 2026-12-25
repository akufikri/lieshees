import { defineConfig } from "astro/config";

// Offline, static prototype: no adapters, integrations, CDN assets, or dev toolbar.
export default defineConfig({
  output: "static",
  prefetch: false,
  devToolbar: { enabled: false },
});
