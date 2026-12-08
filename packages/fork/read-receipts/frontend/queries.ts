import { fireAndForget } from '@core/util/fireAndForget';
import { throwOnErr } from '@core/util/result';
import { emailKeys } from '@queries/email/keys';
import type { ThreadReadReceipts } from '@service-email/generated/schemas';
import {
  type QueryClient,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/solid-query';
import type { Accessor } from 'solid-js';
import {
  type GlobalExtensionSettingsResponse,
  type ReadReceiptStatusData,
  readReceiptsClient,
  type ThreadReadReceiptStatusData,
} from './client';

interface PendingBatchRequest {
  resolve: (data: ReadReceiptStatusData) => void;
  reject: (err: unknown) => void;
}

let pendingBatch: Map<string, PendingBatchRequest[]> = new Map();
let batchScheduled = false;

export const MAX_STATUS_BATCH_CHUNK = 100;

async function resolveReadReceiptStatusChunk(
  chunkIds: string[],
  currentBatch: Map<string, PendingBatchRequest[]>,
  queryClient?: QueryClient
): Promise<void> {
  try {
    const res = await throwOnErr(() =>
      readReceiptsClient.getStatuses(chunkIds)
    );
    const statuses = res.statuses || [];
    const statusMap = new Map<string, ReadReceiptStatusData>();
    for (const s of statuses) statusMap.set(s.message_id, s);
    for (const id of chunkIds) {
      let status = statusMap.get(id) ?? {
        message_id: id,
        first_opened_at: null,
        last_opened_at: null,
        open_count: 0,
      };
      const opened = queryClient?.getQueryData<ReadReceiptStatusData>([
        'email',
        'read-receipt',
        id,
      ]);
      if (opened && opened.open_count > status.open_count) status = opened;
      queryClient?.setQueryData(['email', 'read-receipt', id], status);
      for (const cb of currentBatch.get(id) ?? []) cb.resolve(status);
    }
  } catch (err) {
    for (const id of chunkIds) {
      for (const cb of currentBatch.get(id) ?? []) cb.reject(err);
    }
  }
}

export function flushReadReceiptStatusBatch(queryClient?: QueryClient): void {
  const currentBatch = pendingBatch;
  pendingBatch = new Map();
  batchScheduled = false;

  const ids = Array.from(currentBatch.keys());
  if (ids.length === 0) return;

  for (let i = 0; i < ids.length; i += MAX_STATUS_BATCH_CHUNK) {
    const chunkIds = ids.slice(i, i + MAX_STATUS_BATCH_CHUNK);
    void resolveReadReceiptStatusChunk(chunkIds, currentBatch, queryClient);
  }
}

export function fetchReadReceiptStatusBatched(
  messageId: string,
  queryClient?: QueryClient
): Promise<ReadReceiptStatusData> {
  return new Promise((resolve, reject) => {
    const existing = pendingBatch.get(messageId);
    if (existing) {
      existing.push({ resolve, reject });
    } else {
      pendingBatch.set(messageId, [{ resolve, reject }]);
    }

    if (!batchScheduled) {
      batchScheduled = true;
      queueMicrotask(() => {
        flushReadReceiptStatusBatch(queryClient);
      });
    }
  });
}

export function useReadReceiptStatusQuery(
  messageId: Accessor<string | undefined | null>,
  enabled: Accessor<boolean>
) {
  const queryClient = useQueryClient();

  return useQuery(() => {
    const id = messageId();
    return {
      queryKey: ['email', 'read-receipt', id],
      enabled: enabled() && Boolean(id),
      queryFn: async (): Promise<ReadReceiptStatusData> => {
        if (!id) {
          return {
            message_id: '',
            first_opened_at: null,
            last_opened_at: null,
            open_count: 0,
          };
        }
        return fetchReadReceiptStatusBatched(id, queryClient);
      },
      staleTime: 10_000,
      refetchInterval: (query) => {
        if (typeof document !== 'undefined' && document.hidden) {
          return false;
        }
        const data = query.state.data;
        if (data && data.open_count > 0) {
          // Once opened, refresh less frequently (2 minutes) for open count updates
          return 120_000;
        }
        // Unopened sent messages refresh every 5s as a fallback to catch open events
        return 5_000;
      },
      refetchIntervalInBackground: false,
      refetchOnWindowFocus: true,
    };
  });
}

export function handleReadReceiptOpenedEvent(
  payload: unknown,
  queryClient: QueryClient
): void {
  if (!payload || typeof payload !== 'object') return;
  const p = payload as Record<string, unknown>;
  const messageId = String(p.messageId || p.message_id || '');
  if (!messageId) return;

  const openCount = Number(p.openCount ?? p.open_count ?? 1);
  if (!Number.isSafeInteger(openCount) || openCount < 1) return;
  const lastOpenedAt = String(
    p.lastOpenedAt ?? p.last_opened_at ?? new Date().toISOString()
  );
  const firstOpenedAt = String(
    p.firstOpenedAt ?? p.first_opened_at ?? lastOpenedAt
  );
  const threadId = String(p.threadId ?? p.thread_id ?? '');
  if (threadId) {
    // Cancel a pre-open snapshot before publishing the authoritative event.
    fireAndForget(
      queryClient.cancelQueries({
        queryKey: emailKeys.threadReadReceipts(threadId).queryKey,
      }),
      'email-receipt-open'
    );
    queryClient.setQueryData<ThreadReadReceipts>(
      emailKeys.threadReadReceipts(threadId).queryKey,
      (old) => {
        const previous = old?.receipts.find(
          (receipt) => receipt.message_id === messageId
        );
        if (previous && previous.open_count > openCount) return old;
        return {
          receipts: [
            ...(old?.receipts.filter(
              (receipt) => receipt.message_id !== messageId
            ) ?? []),
            {
              message_id: messageId,
              open_count: openCount,
              first_opened_at: previous?.first_opened_at ?? firstOpenedAt,
              last_opened_at: lastOpenedAt,
            },
          ],
        };
      }
    );
  }

  queryClient.setQueryData<ReadReceiptStatusData>(
    ['email', 'read-receipt', messageId],
    (old) =>
      old && old.open_count > openCount
        ? old
        : {
            message_id: messageId,
            first_opened_at: old?.first_opened_at ?? firstOpenedAt,
            last_opened_at: lastOpenedAt,
            open_count: Math.max(old?.open_count ?? 0, openCount),
          }
  );

  // Update thread read-receipt status cache in real-time when the last message was opened
  queryClient.setQueriesData<ThreadReadReceiptStatusData>(
    { queryKey: ['email', 'read-receipt-thread'] },
    (old) => {
      if (!old) return old;
      const targetMessageId =
        old.latest_sent_message_id || old.latest_message_id;
      if (targetMessageId !== messageId || old.open_count > openCount)
        return old;
      return {
        ...old,
        is_opened: true,
        open_count: Math.max(old.open_count, openCount),
        last_opened_at: lastOpenedAt,
      };
    }
  );
}

/** Delivery patches also refresh Sent lists when the sending pane is closed. */
export async function invalidateReadReceiptThreads(
  client: QueryClient,
  threadIds?: readonly string[]
): Promise<void> {
  const ids = threadIds && new Set(threadIds);
  await Promise.all([
    client.invalidateQueries({
      queryKey: emailKeys.threadReadReceipts._def,
      predicate: (query) => !ids || ids.has(String(query.queryKey.at(-1))),
    }),
    client.invalidateQueries({
      queryKey: ['email', 'read-receipt-thread'],
      predicate: (query) => !ids || ids.has(String(query.queryKey.at(-1))),
    }),
  ]);
}

interface PendingThreadBatchRequest {
  resolve: (data: ThreadReadReceiptStatusData) => void;
  reject: (err: unknown) => void;
}

let pendingThreadBatch: Map<string, PendingThreadBatchRequest[]> = new Map();
let threadBatchScheduled = false;

async function resolveThreadReadReceiptStatusChunk(
  chunkIds: string[],
  currentBatch: Map<string, PendingThreadBatchRequest[]>,
  queryClient?: QueryClient
): Promise<void> {
  try {
    const res = await throwOnErr(() =>
      readReceiptsClient.getThreadStatuses(chunkIds)
    );
    const statuses = res.statuses || [];
    const statusMap = new Map<string, ThreadReadReceiptStatusData>();
    for (const s of statuses) statusMap.set(s.thread_id, s);
    for (const id of chunkIds) {
      let status = statusMap.get(id) ?? {
        thread_id: id,
        latest_sent_message_id: '',
        latest_message_id: '',
        is_last_message_sent: false,
        is_opened: false,
        open_count: 0,
        first_opened_at: null,
        last_opened_at: null,
      };
      const opened = queryClient?.getQueryData<ReadReceiptStatusData>([
        'email',
        'read-receipt',
        status.latest_sent_message_id,
      ]);
      if (opened && opened.open_count > status.open_count) {
        status = { ...status, ...opened, thread_id: id, is_opened: true };
      }
      queryClient?.setQueryData(['email', 'read-receipt-thread', id], status);
      for (const cb of currentBatch.get(id) ?? []) cb.resolve(status);
    }
  } catch (err) {
    for (const id of chunkIds) {
      for (const cb of currentBatch.get(id) ?? []) cb.reject(err);
    }
  }
}

export function flushThreadReadReceiptStatusBatch(
  queryClient?: QueryClient
): void {
  const currentBatch = pendingThreadBatch;
  pendingThreadBatch = new Map();
  threadBatchScheduled = false;

  const ids = Array.from(currentBatch.keys());
  if (ids.length === 0) return;

  for (let i = 0; i < ids.length; i += MAX_STATUS_BATCH_CHUNK) {
    const chunkIds = ids.slice(i, i + MAX_STATUS_BATCH_CHUNK);
    void resolveThreadReadReceiptStatusChunk(
      chunkIds,
      currentBatch,
      queryClient
    );
  }
}

export function fetchThreadReadReceiptStatusBatched(
  threadId: string,
  queryClient?: QueryClient
): Promise<ThreadReadReceiptStatusData> {
  return new Promise((resolve, reject) => {
    const existing = pendingThreadBatch.get(threadId);
    if (existing) {
      existing.push({ resolve, reject });
    } else {
      pendingThreadBatch.set(threadId, [{ resolve, reject }]);
    }

    if (!threadBatchScheduled) {
      threadBatchScheduled = true;
      queueMicrotask(() => {
        flushThreadReadReceiptStatusBatch(queryClient);
      });
    }
  });
}

export function useThreadReadReceiptStatusQuery(
  threadId: Accessor<string | undefined | null>,
  enabled: Accessor<boolean>
) {
  const queryClient = useQueryClient();

  return useQuery(() => {
    const id = threadId();
    return {
      queryKey: ['email', 'read-receipt-thread', id],
      enabled: enabled() && Boolean(id),
      queryFn: async (): Promise<ThreadReadReceiptStatusData> => {
        if (!id) {
          return {
            thread_id: '',
            latest_sent_message_id: '',
            latest_message_id: '',
            is_last_message_sent: false,
            is_opened: false,
            open_count: 0,
            first_opened_at: null,
            last_opened_at: null,
          };
        }
        return fetchThreadReadReceiptStatusBatched(id, queryClient);
      },
      staleTime: 10_000,
      refetchInterval: (query) => {
        if (typeof document !== 'undefined' && document.hidden) {
          return false;
        }
        const data = query.state.data;
        if (data && data.is_opened) {
          return 120_000;
        }
        return 5_000;
      },
      refetchIntervalInBackground: false,
      refetchOnWindowFocus: true,
    };
  });
}

/**
 * Checks if the most recent email sent by us in a thread was opened by the recipient,
 * returning true to indicate that the list envelope should be highlighted.
 * Restricted strictly to the Sent view ('sent').
 */
export function useEmailListEnvelopeHighlight(
  entity: Accessor<
    | {
        type?: string;
        id?: string;
        emailIdentityViewMode?: string;
      }
    | undefined
  >
): Accessor<boolean> {
  const isEligible = () => {
    const e = entity();
    if (!e || e.type !== 'email') return false;
    // Restricted strictly to the Sent view!
    return e.emailIdentityViewMode === 'sent' && Boolean(e.id);
  };

  const query = useThreadReadReceiptStatusQuery(() => {
    const e = entity();
    return isEligible() ? e?.id : undefined;
  }, isEligible);

  return () => {
    if (!isEligible()) return false;
    const data = query.isSuccess ? query.data : undefined;
    return Boolean(data?.is_opened);
  };
}

/**
 * Backward-compatible helper returning '!text-orange' when highlighted.
 * Restricted strictly to the Sent view ('sent').
 */
export function useEmailListEnvelopeClass(
  entity: Accessor<
    | {
        type?: string;
        id?: string;
        emailIdentityViewMode?: string;
      }
    | undefined
  >
): Accessor<string | undefined> {
  const isHighlighted = useEmailListEnvelopeHighlight(entity);
  return () => (isHighlighted() ? '!text-orange' : undefined);
}

export function useReadReceiptsPreferenceQuery(
  linkId: Accessor<string | undefined>
) {
  return useQuery(() => ({
    queryKey: ['email', 'read-receipts-preference', linkId()],
    queryFn: async () =>
      throwOnErr(() => readReceiptsClient.getPreference(linkId())),
    enabled: Boolean(linkId()),
    staleTime: 30_000,
  }));
}

export function useSetReadReceiptsPreferenceMutation(
  linkId: Accessor<string | undefined>
) {
  const queryClient = useQueryClient();
  return useMutation(() => ({
    mutationFn: async (enabled: boolean) =>
      throwOnErr(() => readReceiptsClient.setPreference(enabled, linkId())),
    onSuccess: () => {
      queryClient.invalidateQueries({
        queryKey: ['email', 'read-receipts-preference', linkId()],
      });
    },
  }));
}

export function useGlobalExtensionSettingsQuery(
  linkId: Accessor<string | undefined>
) {
  return useQuery(() => ({
    queryKey: ['email', 'extension-settings', linkId()],
    queryFn: async (): Promise<GlobalExtensionSettingsResponse> =>
      throwOnErr(() => readReceiptsClient.getGlobalSettings(linkId())),
    staleTime: 30_000,
  }));
}

export function useSetGlobalPixelBlockingMutation(
  linkId: Accessor<string | undefined>
) {
  const queryClient = useQueryClient();
  return useMutation(() => ({
    mutationFn: async (enabled: boolean) =>
      throwOnErr(() =>
        readReceiptsClient.setGlobalPixelBlocking(enabled, linkId())
      ),
    onMutate: async (enabled) => {
      const queryKey = ['email', 'extension-settings', linkId()];
      await queryClient.cancelQueries({ queryKey });
      const previous =
        queryClient.getQueryData<GlobalExtensionSettingsResponse>(queryKey);
      queryClient.setQueryData<GlobalExtensionSettingsResponse>(queryKey, {
        email_open_tracking_enabled:
          previous?.email_open_tracking_enabled ?? true,
        email_tracking_pixel_blocking_enabled: enabled,
      });
      return { previous };
    },
    onSuccess: (settings) => {
      queryClient.setQueryData<GlobalExtensionSettingsResponse>(
        ['email', 'extension-settings', linkId()],
        settings
      );
      void queryClient.invalidateQueries({
        queryKey: ['email', 'extension-settings', linkId()],
      });
    },
    onError: (_error, _enabled, context) => {
      queryClient.setQueryData(
        ['email', 'extension-settings', linkId()],
        context?.previous
      );
    },
  }));
}

export function handleReadReceiptQueuedMessage(
  message: { db_id?: string | null; thread_db_id?: string | null },
  queryClient: QueryClient
): void {
  if (!message.db_id || typeof queryClient?.invalidateQueries !== 'function') {
    return;
  }
  // HTTP success confirms queue acceptance, not provider delivery. Refresh the
  // authoritative status without creating a sent receipt or erasing an open.
  void queryClient.invalidateQueries({
    queryKey: ['email', 'read-receipt', message.db_id],
  });
  if (message.thread_db_id) {
    fireAndForget(
      queryClient.invalidateQueries({
        queryKey: emailKeys.threadReadReceipts(message.thread_db_id).queryKey,
      }),
      'email-receipt-queued'
    );
    void queryClient.invalidateQueries({
      queryKey: ['email', 'read-receipt-thread', message.thread_db_id],
    });
  }
}
