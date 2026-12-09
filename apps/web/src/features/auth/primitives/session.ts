import { type Accessor, createEffect, on } from 'solid-js';
import type { AuthContext } from '../context/auth-context';

/**
 * Redeem the session code an SSO return put on the URL.
 *
 * The code does not always arrive with the first render. The desktop app is
 * already parked on the signed-out route when the hosted flow hands back
 * `macro:///welcome?token=...`, so the deep link is a query-only navigation
 * that leaves this view mounted — reading the code once at setup would miss
 * it and leave the app signed out. Each code is redeemed at most once.
 */
export function redeemSessionToken(
  context: Pick<AuthContext, 'redeemSessionToken' | 'notifyFailure'>,
  token: Accessor<string | undefined>
) {
  const attempted = new Set<string>();
  createEffect(
    on(token, async (code) => {
      if (!code || attempted.has(code)) return;
      attempted.add(code);
      // Redemption reaches the network and then re-primes the session, so it
      // can reject as well as answer false. Both leave the user signed out
      // and both have to say so.
      let redeemed = false;
      try {
        redeemed = await context.redeemSessionToken(code);
      } catch (error) {
        const masked =
          code.length > 8 ? `${code.slice(0, 4)}...${code.slice(-4)}` : '***';
        console.error('Failed to redeem session code', { token: masked, error });
      }
      if (!redeemed) {
        context.notifyFailure('Sign-in failed. Please try again.');
      // PRIVATE-HOOK: windows_desktop:token-cleanup
      } else if (typeof window !== 'undefined' && window.history) {
        try {
          const currentUrl = new URL(window.location.href);
          if (currentUrl.searchParams.has('token')) {
            currentUrl.searchParams.delete('token');
            window.history.replaceState(
              null,
              '',
              currentUrl.pathname + currentUrl.search + currentUrl.hash
            );
          }
        } catch {}
      }
    })
  );
}

/** Tell analytics who signed in, once per user. */
export function createSessionIdentity(
  context: Pick<AuthContext, 'session' | 'identify'>
) {
  createEffect(
    on(
      () => {
        const session = context.session();
        return session.t === 'signed-in' ? session.user : undefined;
      },
      (user) => {
        if (user) context.identify(user);
      }
    )
  );
}
