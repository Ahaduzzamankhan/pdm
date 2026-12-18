import { defineConfig } from 'astro/config';
import react from '@astrojs/react';

// Canonical: Vercel root domain. Base '/' there; '/pdm' on GitHub Pages (assets 404 otherwise).
const isVercel = Boolean(process.env.VERCEL);

export default defineConfig({
  integrations: [react()],
  site: 'https://pdmdesktop.vercel.app',
  base: isVercel ? '/' : '/pdm',
  vite: {
    // Keep classic (max-width: …) media queries instead of the CSS range
    // syntax, so older browsers apply the responsive breakpoints too.
    build: { cssMinify: false },
  },
});
