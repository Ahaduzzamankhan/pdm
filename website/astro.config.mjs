import { defineConfig } from 'astro/config';

// GitHub Pages project site: served from https://ahaduzzamankhan.github.io/pdm/
// Vercel serves the same build from the domain root (https://pdmdesktop.vercel.app/),
// so base must be '/' there. With '/pdm' baked in, every asset URL (CSS, JS,
// images, icon) gains the /pdm prefix, 404s on Vercel, and the site renders
// unstyled. Vercel sets VERCEL=1 in its build environment.
const isVercel = Boolean(process.env.VERCEL);

export default defineConfig({
  site: 'https://ahaduzzamankhan.github.io',
  base: isVercel ? '/' : '/pdm',
  vite: {
    // Keep classic (max-width: …) media queries instead of the CSS range
    // syntax, so older browsers apply the responsive breakpoints too.
    build: { cssMinify: false },
  },
});
