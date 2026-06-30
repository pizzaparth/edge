import react from '@vitejs/plugin-react';
import { defineConfig, type Plugin } from 'vite';
import vercel from '../vercel.json' with { type: 'json' };

/** Social networks need a full address for the picture, and only the host knows its own name. */
function preview(): Plugin {
  const host = process.env.VERCEL_PROJECT_PRODUCTION_URL;
  return {
    name: 'social-preview',
    transformIndexHtml: () =>
      host
        ? [
            {
              tag: 'meta',
              attrs: { property: 'og:image', content: `https://${host}/preview.jpg` },
            },
            { tag: 'meta', attrs: { property: 'og:image:width', content: '1200' } },
            { tag: 'meta', attrs: { property: 'og:image:height', content: '630' } },
            { tag: 'meta', attrs: { name: 'twitter:card', content: 'summary_large_image' } },
          ]
        : [],
  };
}

/** The headers that every page gets in production. The browser tests run with them too. */
const everywhere = vercel.headers.find((h) => h.source === '/(.*)')!.headers;

export default defineConfig({
  plugins: [react(), preview()],
  // Relative addresses, so that the site also works from a folder such as github.io/edge.
  base: './',
  // The dataset lives in the repository, next to the engine that also uses it.
  server: { fs: { allow: ['..'] } },
  preview: { headers: Object.fromEntries(everywhere.map((h) => [h.key, h.value])) },
  worker: { format: 'es' },
  build: {
    target: 'es2023',
    // three.js is one large file, and it loads after the page.
    chunkSizeWarningLimit: 700,
    rolldownOptions: { input: { home: 'index.html', lab: 'lab/index.html' } },
  },
});
