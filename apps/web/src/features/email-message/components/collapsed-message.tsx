import type { EmailMessage } from '@app/features/email-message/core/email-message';
import { getEmailCollapsedSnippet } from '@macro/email-translation';
import { OfficialReadReceiptStatus } from '@macro/fork-read-receipts';
import { cn, Tooltip } from '@ui';
import { createMemo, type JSX, Show } from 'solid-js';
import { getSenderDisplayName } from '../core/email-user';
import { formatFullDate, formatShortDate } from '../core/format-email-date';
import type { ReadReceipt } from '../core/read-receipt';
import { EmailUserTooltip } from './email-user-tooltip';

interface CollapsedMessageProps {
  message: EmailMessage;
  avatar?: JSX.Element;
  currentUserEmail?: string;
  isTouch?: boolean;
  readReceipt?: ReadReceipt;
}

/** Collapsed thread row: sender, snippet, date. The chrome is MessageCard's. */
export function CollapsedMessage(props: CollapsedMessageProps) {
  const currentUserEmail = () => props.currentUserEmail;

  const senderDisplay = createMemo(() =>
    getSenderDisplayName(props.message, currentUserEmail())
  );

  const snippet = createMemo(() => {
    // PRIVATE-HOOK: email_translation:collapsed-snippet
    return getEmailCollapsedSnippet(props.message);
  });

  return (
    <div class="min-w-0 grid grid-cols-[7rem_minmax(0,1fr)_auto] items-center gap-x-2 @max-[480px]/message:grid-cols-[minmax(0,1fr)_auto] @max-[480px]/message:gap-y-2">
      <div class="flex items-center min-h-6 gap-2 min-w-0 text-sm @max-[480px]/message:col-start-1 @max-[480px]/message:row-start-1">
        {/* On touch the picture's tap would open the sender's card; in a
            collapsed row it belongs to the row, which opens the message. */}
        <div
          class={cn(
            'shrink-0 flex justify-center items-center size-6',
            props.isTouch && 'pointer-events-none'
          )}
        >
          {props.avatar}
        </div>
        <div class="min-w-0">
          <EmailUserTooltip recipient={props.message.from}>
            <span class="text-ink line-clamp-1">{senderDisplay()}</span>
          </EmailUserTooltip>
        </div>
      </div>
      <div class="min-w-0 text-base text-ink-extra-muted overflow-hidden text-ellipsis whitespace-nowrap @max-[480px]/message:col-span-full @max-[480px]/message:row-start-2 @max-[480px]/message:whitespace-normal @max-[480px]/message:line-clamp-2 mobile:line-clamp-1">
        {snippet()}
      </div>
      <div class="flex items-center min-h-6 justify-self-end gap-1.5 shrink-0 @max-[480px]/message:col-start-2 @max-[480px]/message:row-start-1">
        {/* PRIVATE-HOOK: read_receipts:sent-status */}
        <Show when={props.readReceipt}>
          {(receipt) => <OfficialReadReceiptStatus receipt={receipt()} />}
        </Show>
        <Show when={props.message.internal_date_ts}>
          <Tooltip
            as="span"
            label={formatFullDate(props.message.internal_date_ts!)}
          >
            <span class="text-sm text-ink-extra-muted/60 tabular-nums shrink-0">
              {formatShortDate(props.message.internal_date_ts!)}
            </span>
          </Tooltip>
        </Show>
      </div>
    </div>
  );
}
