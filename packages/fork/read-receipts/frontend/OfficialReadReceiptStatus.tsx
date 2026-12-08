import type { ReadReceipt } from '@app/features/email-message/core/read-receipt';
import { readReceiptDetail } from '@app/features/email-message/core/read-receipt';
import Checks from '@icon/system/regular/checks.svg';
import { t } from '@macro/i18n';
import { cn, Tooltip } from '@ui';

/** The upstream receipt presentation, shared by expanded and collapsed messages. */
export function OfficialReadReceiptStatus(props: { receipt: ReadReceipt }) {
  const opened = () => props.receipt.openCount > 0;
  return (
    <Tooltip as="span" label={readReceiptDetail(props.receipt)}>
      <span
        class={cn(
          'flex items-center gap-1 shrink-0 text-xs whitespace-nowrap',
          opened() ? 'text-accent' : 'text-ink-extra-muted/60'
        )}
      >
        <Checks class="size-3.5" aria-hidden="true" />
        {opened() ? t('Opened') : t('Not opened')}
      </span>
    </Tooltip>
  );
}
