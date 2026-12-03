import react from "@astrojs/react";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "astro/config";

// A static site: every page is built once and served as files.
export default defineConfig({
  site: "https://holtty.davydautech.org",
  trailingSlash: "never",
  integrations: [react()],
  vite: { plugins: [tailwindcss()] },
});
