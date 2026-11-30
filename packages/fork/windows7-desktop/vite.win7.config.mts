import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, normalizePath, type Plugin } from 'vite';
import { createAppViteConfig } from '../../../apps/web/vite.base.ts';

const moduleDir = dirname(fileURLToPath(import.meta.url));
const polyfillPath = resolve(
  moduleDir,
  'polyfills/win7-webview109-init.js'
);
const polyfillSource = readFileSync(polyfillPath, 'utf-8');
const authBridge = resolve(moduleDir, 'auth-tauri-core.ts');
const loginPicker = resolve(moduleDir, 'login-picker.tsx');
const authContext = resolve(moduleDir, 'auth-context.ts');
const sessionTransport = resolve(moduleDir, 'auth-session-transport.ts');
const webSource = resolve(moduleDir, '../../../apps/web/src');
const authView = normalizePath(
  resolve(webSource, 'features/auth/views/auth-view.tsx')
);
const authEntry = normalizePath(resolve(webSource, 'features/auth/auth.tsx'));
const safeFetch = normalizePath(resolve(webSource, 'lib/core/util/safeFetch.ts'));
const bridgeImporters = new Set(
  ['lib/core/auth/native-auth.ts', 'lib/tauri/navigation.ts'].map((path) =>
    normalizePath(resolve(moduleDir, '../../../apps/web/src', path))
  )
);

function win7AuthBridgePlugin(): Plugin {
  return {
    name: 'win7-auth-bridge',
    enforce: 'pre',
    resolveId(source, importer) {
      if (!importer) return;
      const importerPath = normalizePath(importer.split('?')[0]);
      if (
        source === '../components/login-picker' &&
        importerPath === authView
      ) {
        return loginPicker;
      }
      if (source === './create-app-auth-context' && importerPath === authEntry) {
        return authContext;
      }
      if (source === './platformFetch' && importerPath === safeFetch) {
        return sessionTransport;
      }
      if (
        source === '@tauri-apps/api/core' &&
        bridgeImporters.has(importerPath)
      ) {
        return authBridge;
      }
    },
  };
}

/**
 * Adapts the official `apps/web` bundle for WebView2 109 (Chromium 109) on Windows 7 SP1:
 * 1. Injects the Win7 runtime compatibility layer as the very first `<script>` in HTML `<head>`,
 *    and rewrites `#boot-shell` inline `oklch`/`color-mix` styles so frame 0 paints cleanly.
 * 2. Prepends ES2023/ES2024 JS intrinsic polyfills into Worker entry chunks after sourcemaps
 *    are emitted so `posthogSourceMapLimit` remains satisfied.
 */
function win7WebView109CompatPlugin(): Plugin {
  return {
    name: 'win7-webview109-compat',
    apply: 'build',
    transformIndexHtml: {
      order: 'pre',
      handler(html) {
        const bootShellRewritten = html
          .replace('--bs-ink: oklch(1 0 0);', '--bs-ink: #ffffff;')
          .replace(
            '--bs-edge: color-mix(in oklch, var(--bs-ink) 8%, transparent);',
            '--bs-edge: rgba(255, 255, 255, 0.08);'
          )
          .replace('--bs-page: oklch(0.964 0 0);', '--bs-page: #f5f5f5;')
          .replace('--bs-panel: oklch(1 0 0);', '--bs-panel: #ffffff;')
          .replace('--bs-ink: oklch(0.16 0 0);', '--bs-ink: #0f0f0f;')
          .replace(
            'fill: color-mix(in oklch, var(--bs-ink) 18%, transparent);',
            'fill: rgba(128, 128, 128, 0.22);'
          );

        return {
          html: bootShellRewritten,
          tags: [
            {
              tag: 'script',
              children: polyfillSource,
              injectTo: 'head-prepend',
            },
          ],
        };
      },
    },
  };
}

function win7WorkerPostBundlePolyfillPlugin(): Plugin {
  return {
    name: 'win7-worker-post-bundle-polyfill',
    apply: 'build',
    enforce: 'post',
    generateBundle(_options, bundle) {
      for (const item of Object.values(bundle)) {
        if (item.type === 'chunk' && item.isEntry) {
          item.code = `${polyfillSource}\n${item.code}`;
        }
      }
    },
  };
}

const baseFactory = createAppViteConfig();

export default defineConfig((env) => {
  const baseConfig = baseFactory(env);

  return {
    ...baseConfig,
    css: {
      ...baseConfig.css,
      lightningcss: {
        ...(typeof baseConfig.css?.lightningcss === 'object'
          ? baseConfig.css.lightningcss
          : {}),
        targets: {
          chrome: 109 << 16,
        },
      },
    },
    plugins: [
      ...(baseConfig.plugins ?? []),
      win7AuthBridgePlugin(),
      win7WebView109CompatPlugin(),
    ],
    worker: {
      ...baseConfig.worker,
      plugins: () => [
        ...(typeof baseConfig.worker?.plugins === 'function'
          ? baseConfig.worker.plugins()
          : []),
        win7WorkerPostBundlePolyfillPlugin(),
      ],
    },
    build: {
      ...baseConfig.build,
      target: ['chrome109'],
      cssTarget: ['chrome109'],
    },
    optimizeDeps: {
      ...baseConfig.optimizeDeps,
      rolldownOptions: {
        ...baseConfig.optimizeDeps?.rolldownOptions,
        transform: {
          ...baseConfig.optimizeDeps?.rolldownOptions?.transform,
          target: 'chrome109',
        },
      },
    },
  };
});
