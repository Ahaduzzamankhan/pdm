import { defineConfig } from 'astro/config';

// GitHub Pages project site: served from https://ahaduzzamankhan.github.io/pdm/
export default defineConfig({
  site: 'https://ahaduzzamankhan.github.io',
  base: '/pdm',
  vite: {
    // Keep classic (max-width: …) media queries instead of the CSS range
    // syntax, so older browsers apply the responsive breakpoints too.
    build: { cssMinify: false },
  },
});
