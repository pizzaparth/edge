import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

export default defineConfig({
  plugins: [react()],
  // Relative addresses, so that the site also works from a folder such as github.io/edge.
  base: './',
  // The dataset lives in the repository, next to the engine that also uses it.
  server: { fs: { allow: ['..'] } },
  worker: { format: 'es' },
  build: {
    target: 'es2023',
    rolldownOptions: { input: { home: 'index.html', lab: 'lab/index.html' } },
  },
});
