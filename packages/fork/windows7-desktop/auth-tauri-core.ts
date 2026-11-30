import { invoke as nativeInvoke } from '@tauri-apps/api/core';
import { emit, listen } from '@tauri-apps/api/event';

function usesLoopback(rawUrl: string): boolean {
  const url = URL.parse(rawUrl);
  if (!url) return false;
  return ['original_url', 'redirect_uri'].some((key) => {
    const callback = url.searchParams.get(key);
    if (!callback) return false;
    try {
      return /^(?:macro(?:-win7)?:\/\/|tauri:\/\/|https?:\/\/tauri\.localhost(?:[/:?#]|$))/i.test(
        decodeURIComponent(callback)
      );
    } catch {
      return false;
    }
  });
}

async function openLoopback(url: string): Promise<void> {
  const requestId = crypto.randomUUID();
  const resultEvent = `win7://auth-launch-${requestId}`;
  const { promise, resolve, reject } = Promise.withResolvers<void>();
  const unlisten = await listen<boolean>(resultEvent, ({ payload }) => {
    if (payload) resolve();
    else reject(new Error('Unable to open browser for authentication'));
  });
  const timeout = setTimeout(
    () => reject(new Error('Browser launch timed out')),
    15_000
  );
  try {
    await Promise.all([
      emit('win7://open-auth-loopback', { url, requestId }),
      promise,
    ]);
  } finally {
    clearTimeout(timeout);
    unlisten();
  }
}

export function invoke<T>(
  ...[command, args, options]: Parameters<typeof nativeInvoke>
): Promise<T>;
export async function invoke(
  ...[command, args, options]: Parameters<typeof nativeInvoke>
): Promise<unknown> {
  if (
    command === 'plugin:opener|open_url' &&
    args &&
    'url' in args &&
    typeof args.url === 'string' &&
    usesLoopback(args.url)
  ) {
    await openLoopback(args.url);
    return;
  }
  if (command === 'flush_launch_deep_link') {
    await emit('win7://flush-launch-link');
  }
  return nativeInvoke(command, args, options);
}
