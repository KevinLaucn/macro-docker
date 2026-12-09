import { type Accessor, createUniqueId, Show } from 'solid-js';
import { cn } from '../../../apps/web/src/components/ui';
import { t } from '../i18n/context';

export function ReplySubjectRow(props: {
  subject: Accessor<string>;
  onSubjectChange: (subject: string) => void;
  disabled?: Accessor<boolean>;
  limitHint?: Accessor<string | undefined>;
  mobile?: boolean;
  inputRef?: (el: HTMLInputElement) => void;
}) {
  const limitHintId = createUniqueId();
  const hint = () => props.limitHint?.();

  const handleKeyDown = (
    e: KeyboardEvent & { currentTarget: HTMLInputElement }
  ) => {
    if (e.key !== 'Escape') return;
    e.preventDefault();
    e.currentTarget.blur();
  };

  return (
    <Show
      when={props.mobile}
      fallback={
        <div class="w-full border-b border-edge-muted focus-within:border-edge py-3">
          <div class="flex w-full items-center gap-2 min-w-0">
            <span class="w-14 shrink-0 text-sm text-ink-placeholder">
              {t('Subject')}
            </span>
            <input
              ref={(el) => props.inputRef?.(el)}
              type="text"
              aria-label={t('Subject')}
              value={props.subject()}
              placeholder={t('Subject')}
              class="min-w-0 flex-1 resize-none text-ellipsis bg-transparent text-base text-ink placeholder:text-ink-placeholder outline-none"
              onInput={(e) => props.onSubjectChange(e.currentTarget.value)}
              onKeyDown={handleKeyDown}
              disabled={props.disabled?.()}
              aria-invalid={hint() ? true : undefined}
              aria-describedby={hint() ? limitHintId : undefined}
            />
          </div>
          <Show when={hint()}>
            {(text) => (
              <div
                id={limitHintId}
                class="w-full text-failure-ink text-sm pl-16 pt-1"
              >
                {text()}
              </div>
            )}
          </Show>
        </div>
      }
    >
      <div class="min-h-14 border-b border-edge-muted/70 focus-within:border-ink/20 flex flex-wrap items-center min-w-0 w-full py-2">
        <div class="flex w-full items-center gap-2 min-w-0">
          <span class="shrink-0 text-ink-placeholder">{t('Subject')}:</span>
          <input
            ref={(el) => props.inputRef?.(el)}
            type="text"
            aria-label={t('Subject')}
            class={cn(
              'min-w-0 flex-1 text-ellipsis bg-transparent outline-none border-0 text-[17px] leading-6 text-ink placeholder:text-ink-placeholder'
            )}
            value={props.subject()}
            onInput={(e) => props.onSubjectChange(e.currentTarget.value)}
            onKeyDown={handleKeyDown}
            placeholder={t('Subject')}
            disabled={props.disabled?.()}
            aria-invalid={hint() ? true : undefined}
            aria-describedby={hint() ? limitHintId : undefined}
          />
        </div>
        <Show when={hint()}>
          {(text) => (
            <div id={limitHintId} class="w-full text-failure-ink text-sm pt-1">
              {text()}
            </div>
          )}
        </Show>
      </div>
    </Show>
  );
}
