import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';
import solid from 'vite-plugin-solid';
import solidSvg from 'vite-plugin-solid-svg';
import tsconfigPaths from 'vite-tsconfig-paths';

const directory = fileURLToPath(new URL('.', import.meta.url));
const webDirectory = fileURLToPath(new URL('../../../../', import.meta.url));
const paths = JSON.parse(readFileSync(`${webDirectory}/tsconfig.json`, 'utf8'))
  .compilerOptions.paths as Record<string, string[]>;
export default defineConfig({
  root: directory,
  plugins: [
    tailwindcss(),
    solid(),
    solidSvg({ defaultAsComponent: true }),
    tsconfigPaths({
      projects: [
        `${webDirectory}/tsconfig.json`,
        `${webDirectory}/../../packages/fork/read-receipts/tsconfig.json`,
      ],
    }),
  ],
  optimizeDeps: {
    rolldownOptions: { transform: { target: 'esnext' } },
    exclude: ['loro-crdt'],
  },
  resolve: {
    dedupe: ['solid-js'],
    // Resolve workspace aliases against this checkout, including fork fixtures
    // outside apps/web and dependencies reached through shared node_modules.
    alias: Object.entries(paths).map(([name, [path]]) => ({
      find: new RegExp(
        `^${name.replace(/[.+?^${}()|[\]\\]/g, '\\$&').replace('*', '(.*)')}$`
      ),
      replacement: resolve(webDirectory, path.replace('*', '$1')),
    })),
  },
  server: { host: '127.0.0.1', strictPort: true },
});
