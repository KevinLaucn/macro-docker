import type { AuthContext } from '../../../apps/web/src/features/auth/context/auth-context';
import { createAppAuthContext as createSharedAuthContext } from '../../../apps/web/src/features/auth/create-app-auth-context';
import { authServiceClient } from '../../../apps/web/src/lib/service-clients/service-auth/client';

const pendingExchanges = new Map<string, Promise<boolean>>();

async function redeem(
  code: string,
  completeLogin: () => Promise<void>
): Promise<boolean> {
  try {
    const result = await authServiceClient.sessionLogin({ session_code: code });
    if (result.isOk()) {
      await completeLogin();
      return true;
    }
    if (
      result.error.some(
        ({ code, message }) =>
          code === 'HTTP_ERROR' && message === 'HTTP error! status: 400'
      )
    ) {
      return false;
    }
    throw new Error('Session exchange failed');
  } finally {
    pendingExchanges.delete(code);
  }
}

export function createAppAuthContext(): AuthContext {
  const auth = createSharedAuthContext();
  return {
    ...auth,
    redeemSessionToken(code) {
      // Manual paste and loopback share the full sign-in, including completion.
      const pending = pendingExchanges.get(code);
      if (pending) return pending;

      const exchange = redeem(code, auth.completeLogin);
      pendingExchanges.set(code, exchange);
      return exchange;
    },
  };
}
