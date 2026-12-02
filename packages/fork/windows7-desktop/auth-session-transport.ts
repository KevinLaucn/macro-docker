import { SERVER_HOSTS } from '../../../apps/web/src/lib/core/constant/servers';
import { platformFetch as fetchWithNativeCookies } from '../../../apps/web/src/lib/core/util/platformFetch';

const sessionEndpoint = `${SERVER_HOSTS['auth-service']}/session/login/`;
const passwordEndpoint = `${SERVER_HOSTS['auth-service']}/login/password`;
const sessionTimeoutMs = 8_000;

export const platformFetch: typeof fetch = async (input, init) => {
  const url = input instanceof Request ? input.url : String(input);
  const isSessionCode = url.startsWith(sessionEndpoint);
  if (!isSessionCode && url !== passwordEndpoint) {
    return fetchWithNativeCookies(input, init);
  }

  const controller = new AbortController();
  const callerSignal =
    init?.signal ?? (input instanceof Request ? input.signal : undefined);
  // A dropped IPC response may never acknowledge cancellation. Settle the UI
  // deadline independently while still releasing the native request.
  const deadline = Promise.withResolvers<never>();
  const abort = (error: unknown) => {
    deadline.reject(error);
    controller.abort(error);
  };
  const timer = setTimeout(
    () => abort(new DOMException('Session exchange timed out', 'TimeoutError')),
    sessionTimeoutMs
  );
  const abortFromCaller = () => abort(callerSignal?.reason);
  callerSignal?.addEventListener('abort', abortFromCaller, { once: true });
  if (callerSignal?.aborted) abortFromCaller();

  const options = {
    ...init,
    ...(isSessionCode && { method: 'GET' }),
    signal: controller.signal,
    // The plugin uses a fresh TLS connection with the existing cookie jar
    // when a request supplies a client option.
    connectTimeout: 5_000,
  };
  const request = async () => {
    if (controller.signal.aborted) throw controller.signal.reason;
    const response = await fetchWithNativeCookies(input, options);
    if (!response.body) return response;
    // The plugin reads response bodies in a second IPC call. Keep that call
    // inside the same deadline so a stalled body cannot strand sign-in.
    let body: ArrayBuffer;
    try {
      body = await response.arrayBuffer();
    } catch {
      // The server may already have consumed the code. Do not trigger the
      // shared fetcher's network retry after receiving response headers.
      throw new Error('Unable to read session exchange response');
    }
    return new Response(body, {
      status: response.status,
      statusText: response.statusText,
      headers: response.headers,
    });
  };
  try {
    return await Promise.race([request(), deadline.promise]);
  } finally {
    clearTimeout(timer);
    callerSignal?.removeEventListener('abort', abortFromCaller);
  }
};
