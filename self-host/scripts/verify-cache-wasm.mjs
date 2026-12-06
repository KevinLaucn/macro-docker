#!/usr/bin/env node
// Inspect the built module without opening OPFS or touching queued drafts.
import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { dirname, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const packageDirectory = resolve(process.argv[2]);
const source = await readFile(
  resolve(root, 'apps/web/src/lib/graphql-cache/worker/coordinator-protocol.ts'),
  'utf8'
);
const versions = source.match(/export const CACHE_STORAGE_VERSION = \{([^}]+)\}/)?.[1];
if (!versions) throw new Error('Frontend cache storage version is missing');
const manifest = await readFile(resolve(root, 'crates/local_cache/cache_wasm/Cargo.toml'), 'utf8');
const expected = {
  packageVersion: manifest.match(/^version\s*=\s*"([^"]+)"/m)?.[1],
  schemaHash: createHash('sha256')
    .update(await readFile(resolve(root, 'static_assets/schema.graphql')))
    .digest('hex'),
};
for (const key of ['schemaCompatibilityEpoch', 'formatVersion', 'storageSchemaVersion']) {
  const value = versions.match(new RegExp(`\\b${key}:\\s*(\\d+)`))?.[1];
  if (!value) throw new Error(`Frontend cache version is missing ${key}`);
  expected[key] = Number(value);
}
if (!expected.packageVersion) throw new Error('Cache package version is missing');
const module = await import(pathToFileURL(resolve(packageDirectory, 'cache_wasm.js')).href);
await module.default({
  module_or_path: await readFile(resolve(packageDirectory, 'cache_wasm_bg.wasm')),
});
const info = module.cacheBuildInfo();
for (const [key, value] of Object.entries(expected)) {
  if (info[key] !== value) {
    throw new Error(`Cache WASM ${key} mismatch: frontend/source=${value}, artifact=${info[key]}; rebuild WASM`);
  }
}
const identity = `graphql-cache:build-verification:s${expected.schemaCompatibilityEpoch}.v${expected.formatVersion}.t${expected.storageSchemaVersion}`;
if (module.cacheDatabaseIdentity('build-verification') !== identity) {
  throw new Error('Cache WASM database identity does not match the frontend');
}
if (process.argv[3]) {
  const dist = resolve(process.argv[3]);
  const files = await readdir(dist, { recursive: true });
  // Hash-addressed URLs keep browsers from reusing an older JS/WASM pair.
  for (const [pattern, original] of [
    [/(?:^|\/)cache_wasm-[\w-]+\.js$/, 'cache_wasm.js'],
    [/(?:^|\/)cache_wasm_bg-[\w-]+\.wasm$/, 'cache_wasm_bg.wasm'],
  ]) {
    const matches = files.filter((file) => pattern.test(file));
    if (matches.length !== 1) {
      throw new Error(`Frontend must package exactly one content-hashed ${original}`);
    }
    const artifact = await readFile(resolve(dist, matches[0]));
    if (!artifact.equals(await readFile(resolve(packageDirectory, original)))) {
      throw new Error(`Frontend packaged a different ${original}; rebuild the bundle`);
    }
  }
}
console.log(`Cache WASM version parity PASSED: ${JSON.stringify(info)}`);
