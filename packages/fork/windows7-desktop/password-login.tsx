import { createSignal, type JSX } from 'solid-js';
import {
  AuthButton,
  FormError,
} from '../../../apps/web/src/features/auth/components/form-fields';
import { useAuthContext } from '../../../apps/web/src/features/auth/context/auth-context';
import { fireAndForget } from '../../../apps/web/src/lib/core/util/fireAndForget';
import { authServiceClient } from '../../../apps/web/src/lib/service-clients/service-auth/client';

export function PasswordLogin() {
  const auth = useAuthContext();
  const [submitting, setSubmitting] = createSignal(false);
  const [error, setError] = createSignal<string>();

  async function signIn(email: string, password: string) {
    setSubmitting(true);
    setError(undefined);
    try {
      const result = await authServiceClient.passwordLogin({ email, password });
      if (result.isErr()) {
        setError(
          result.error.some(
            ({ code }) => code === 'NETWORK_ERROR' || code === 'UNKNOWN_ERROR'
          )
            ? '无法连接认证服务，请检查网络后重试。'
            : '登录失败，请确认 Macro 账号的邮箱和密码后重试。'
        );
        return;
      }
      await auth.completeLogin();
    } catch {
      setError('暂时无法完成登录，请稍后重试。');
    } finally {
      setSubmitting(false);
    }
  }

  const submit: JSX.EventHandler<HTMLFormElement, SubmitEvent> = (event) => {
    event.preventDefault();
    if (submitting()) return;
    const form = new FormData(event.currentTarget);
    const email = form.get('email');
    const password = form.get('password');
    if (
      typeof email !== 'string' ||
      !email.trim() ||
      typeof password !== 'string' ||
      !password
    ) {
      return;
    }
    event.currentTarget.reset();
    fireAndForget(signIn(email.trim(), password), 'win7-password-login');
  };

  return (
    <details class="text-sm text-ink">
      <summary class="cursor-pointer py-2 text-center">
        使用 Macro 邮箱和密码登录
      </summary>
      <form class="flex flex-col gap-2" onSubmit={submit}>
        <label for="win7-password-email">Macro 账号邮箱</label>
        <input
          id="win7-password-email"
          name="email"
          type="email"
          autocomplete="username"
          required
          disabled={submitting()}
          class="obf-input w-full rounded-2xl border border-edge bg-input px-4 py-3 text-ink focus:border-ink/40 focus:outline-none"
        />
        <label for="win7-password">Macro 账号密码</label>
        <input
          id="win7-password"
          name="password"
          type="password"
          autocomplete="current-password"
          required
          disabled={submitting()}
          class="obf-input w-full rounded-2xl border border-edge bg-input px-4 py-3 text-ink focus:border-ink/40 focus:outline-none"
        />
        <FormError message={error()} />
        <AuthButton type="submit" variant="secondary" disabled={submitting()}>
          {submitting() ? '正在登录…' : '确认登录'}
        </AuthButton>
      </form>
    </details>
  );
}
