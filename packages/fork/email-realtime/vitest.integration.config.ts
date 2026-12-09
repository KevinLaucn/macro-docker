import { fileURLToPath } from 'node:url';
import { mergeConfig } from 'vitest/config';
import coreConfig from '../../../apps/web/src/lib/core/vitest.config.ts';

export default mergeConfig(coreConfig, {
  root: fileURLToPath(new URL('../../../apps/web', import.meta.url)),
  test: {
    environment: 'jsdom',
    include: [
      fileURLToPath(new URL('./tests/*.integration.test.tsx', import.meta.url)),
    ],
  },
});
