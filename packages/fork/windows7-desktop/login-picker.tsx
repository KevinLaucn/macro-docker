import { type ComponentProps, createSignal } from 'solid-js';
import {
  AuthButton,
  FormError,
} from '../../../apps/web/src/features/auth/components/form-fields';
import { LoginPicker as SharedLoginPicker } from '../../../apps/web/src/features/auth/components/login-picker';
import { useAuthContext } from '../../../apps/web/src/features/auth/context/auth-context';
import { fireAndForget } from '../../../apps/web/src/lib/core/util/fireAndForget';
import { PasswordLogin } from './password-login';

const sessionCodePattern = /^[a-zA-Z0-9]{25}$/;

export function LoginPicker(props: ComponentProps<typeof SharedLoginPicker>) {
  const auth = useAuthContext();
  const [code, setCode] = createSignal('');
  const [submitting, setSubmitting] = createSignal(false);
  const [error, setError] = createSignal<string>();

  async function redeem(value: string) {
    if (submitting() || !sessionCodePattern.test(value)) return;
    setSubmitting(true);
    setError(undefined);
    try {
      if (await auth.redeemSessionToken(value)) {
        setCode('');
      } else {
        setError('登录码无效、已使用或已过期。请重新发起 Google 登录。');
      }
    } catch {
      setError('客户端未能完成登录。请检查网络连接或系统代理后重试。');
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div class="flex flex-col gap-3">
      <SharedLoginPicker {...props} />
      <PasswordLogin />
      <details class="text-sm text-ink">
        <summary class="cursor-pointer py-2 text-center">
          使用一次性登录码
        </summary>
        <form
          class="flex flex-col gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            fireAndForget(redeem(code()), 'win7-auth');
          }}
        >
          <label for="win7-session-code">粘贴浏览器显示的登录码</label>
          <input
            id="win7-session-code"
            type="password"
            autocomplete="off"
            spellcheck={false}
            required
            value={code()}
            disabled={submitting()}
            class="obf-input w-full rounded-2xl border border-edge bg-input px-4 py-3 text-ink focus:border-ink/40 focus:outline-none"
            onInput={(event) => {
              const value = event.currentTarget.value.trim();
              setCode(value);
              setError(undefined);
              if (sessionCodePattern.test(value)) {
                fireAndForget(redeem(value), 'win7-auth');
              }
            }}
          />
          <FormError message={error()} />
          <AuthButton
            type="submit"
            variant="secondary"
            disabled={submitting() || !sessionCodePattern.test(code())}
          >
            {submitting() ? '正在登录…' : '确认登录'}
          </AuthButton>
        </form>
      </details>
    </div>
  );
}
