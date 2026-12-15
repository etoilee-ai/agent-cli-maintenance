import { defineConfig } from 'astro/config';

export default defineConfig({
  site: process.env.SITE_ORIGIN ?? 'https://etoilee-ai.github.io',
  base: process.env.SITE_BASE ?? '/agent-cli-maintenance/',
  output: 'static',
  trailingSlash: 'always',
  build: { inlineStylesheets: 'never' },
});
