import '@app/index.css';
import { CollapsedMessage } from '@app/features/email-message/components/collapsed-message';
import { message } from '@app/features/email-message/tests/messages';
import { emailKeys } from '@queries/email/keys';
import type { ThreadReadReceipts } from '@service-email/generated/schemas';
import {
  QueryClient,
  QueryClientProvider,
  useQuery,
} from '@tanstack/solid-query';
import { Button } from '@ui';
import { Show } from 'solid-js';
import { render } from 'solid-js/web';
import { OfficialReadReceiptStatus } from '../frontend/OfficialReadReceiptStatus';
import { handleReadReceiptOpenedEvent } from '../frontend/queries';
import { officialReceiptForMessage } from '../frontend/utils';

const client = new QueryClient();
const sent = message('sent', {
  is_sent: true,
  is_draft: false,
  snippet: 'Receipt preview',
});
const initial: ThreadReadReceipts = {
  receipts: [{ message_id: 'sent', open_count: 0 }],
};

function Preview() {
  const query = useQuery(() => ({
    queryKey: emailKeys.threadReadReceipts('thread').queryKey,
    queryFn: async () => initial,
    initialData: initial,
    enabled: false,
  }));
  const receipt = () =>
    officialReceiptForMessage(
      sent,
      Object.fromEntries(
        query.data!.receipts.map((value) => [value.message_id, value])
      )
    );
  return (
    <main class="min-h-screen bg-page text-ink p-4">
      <div class="mx-auto max-w-3xl space-y-4">
        <Button
          onClick={() =>
            handleReadReceiptOpenedEvent(
              {
                messageId: 'sent',
                threadId: 'thread',
                openCount: 1,
                firstOpenedAt: '2026-12-08T01:00:00Z',
                lastOpenedAt: '2026-12-08T01:00:00Z',
              },
              client
            )
          }
        >
          Simulate recipient open
        </Button>
        <div
          class="rounded-xl bg-surface p-4 @container/message"
          data-testid="collapsed-receipt"
        >
          <CollapsedMessage message={sent} readReceipt={receipt()} />
        </div>
        <div class="rounded-xl bg-surface p-4" data-testid="expanded-receipt">
          <div class="flex justify-between items-center gap-2">
            <span>Expanded message</span>
            <Show when={receipt()}>
              {(value) => <OfficialReadReceiptStatus receipt={value()} />}
            </Show>
          </div>
          <p class="mt-4">Receipt preview</p>
        </div>
      </div>
    </main>
  );
}

render(
  () => (
    <QueryClientProvider client={client}>
      <Preview />
    </QueryClientProvider>
  ),
  document.getElementById('root')!
);
