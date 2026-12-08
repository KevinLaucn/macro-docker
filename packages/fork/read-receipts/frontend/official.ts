import type { EmailMessage } from '@app/features/email-message/core/email-message';
import type { ReadReceipt } from '@app/features/email-message/core/read-receipt';
import { fireAndForget } from '@core/util/fireAndForget';
import { emailKeys } from '@queries/email/keys';
import { useEmailLinksQuery } from '@queries/email/link';
import { useThreadReadReceiptsQuery } from '@queries/email/read-receipts';
import { queryReadyGate } from '@queries/gate';
import { useQueryClient } from '@tanstack/solid-query';
import { type Accessor, createEffect, createMemo, on } from 'solid-js';
import { isConfirmedSentMessage, officialReceiptForMessage } from './utils';

/** Delivery, rather than queue acceptance, refreshes the official receipts. */
export function createOfficialThreadReadReceipts(
  threadId: Accessor<string>,
  messages: Accessor<readonly EmailMessage[]>
) {
  const client = useQueryClient();
  const links = useEmailLinksQuery();
  const tracking = () =>
    queryReadyGate(links) &&
    links.data.links.some(
      (link) => link.settings.read_receipts_enabled ?? true
    );
  const query = useThreadReadReceiptsQuery(threadId, tracking);
  const delivered = createMemo(() =>
    messages()
      .filter(isConfirmedSentMessage)
      .map((message) => message.db_id)
      .sort()
      .join(',')
  );
  createEffect(
    on(
      () => [threadId(), delivered()] as const,
      ([id]) => {
        fireAndForget(
          client.invalidateQueries({
            queryKey: emailKeys.threadReadReceipts(id).queryKey,
          }),
          'email-receipts-delivery'
        );
        fireAndForget(
          client.invalidateQueries({
            queryKey: ['email', 'read-receipt-thread', id],
          }),
          'email-receipts-delivery'
        );
      }
    )
  );
  return (message: EmailMessage): ReadReceipt | undefined => {
    if (!tracking() || !queryReadyGate(query)) return;
    return officialReceiptForMessage(message, query.data);
  };
}
