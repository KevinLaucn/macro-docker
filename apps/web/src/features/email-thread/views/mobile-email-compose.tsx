import { FloatingInputLoader } from '@core/component/FloatingInputLoader';
import { createMemo, onCleanup, Show } from 'solid-js';
// PRIVATE-HOOK: email_reply_dialog:shell
import { ReplyDialog } from '../../../../../../packages/fork/email-reply-dialog/ReplyDialog';
import { useEmailThreadState } from '../context/email-thread-state-context';
import { ThreadReplyInput } from './thread-reply-input';

export function MobileEmailCompose(props: {
  markdownDomRef?: (ref: HTMLDivElement) => void | HTMLDivElement;
}) {
  const context = useEmailThreadState();

  const replyInfo = createMemo(() => {
    const messageId = context.mobileReplyComposer.messageId();
    if (!messageId || !context.permissions().canReply) return;

    const id = context.messages.shownAs(messageId) ?? messageId;
    const replyingTo = context.messages
      .unfiltered()
      .find((message) => message.db_id === id && !message.is_draft);
    if (!replyingTo?.db_id) return;

    return {
      replyingTo,
      draft: context.drafts.getDraftForMessage(replyingTo.db_id),
    };
  });

  return (
    <Show when={replyInfo()?.replyingTo.db_id} keyed>
      {(messageId) => {
        const threadId = context.thread()?.db_id;
        let mounted = true;
        onCleanup(() => {
          mounted = false;
        });
        const close = () => {
          if (
            !mounted ||
            context.thread()?.db_id !== threadId ||
            context.mobileReplyComposer.messageId() !== messageId
          )
            return;
          context.mobileReplyComposer.close();
          context.replyRequest.clear();
        };
        return (
          <ReplyDialog open={context.mobileReplyComposer.open()} close={close}>
            {(dialog) => (
              <>
                <FloatingInputLoader
                  isLoading={context.query.isFetching}
                  loadingText="Loading messages"
                />
                <ThreadReplyInput
                  replyingTo={() => replyInfo()?.replyingTo}
                  draft={replyInfo()?.draft}
                  setShowReply={(value) => {
                    const next =
                      typeof value === 'function'
                        ? value(context.mobileReplyComposer.open())
                        : value;
                    const active = context.mobileReplyComposer.messageId();
                    if (
                      context.thread()?.db_id !== threadId ||
                      (active && active !== messageId)
                    )
                      return next;
                    if (!next) close();
                    else if (context.permissions().canReply)
                      context.mobileReplyComposer.openForMessage(messageId);
                    return next;
                  }}
                  markdownDomRef={props.markdownDomRef}
                  unframed
                  mobileCompose={{
                    ...dialog,
                    registerClose: (handler) => {
                      dialog.registerClose(handler);
                      onCleanup(() => dialog.registerClose(close));
                    },
                  }}
                />
              </>
            )}
          </ReplyDialog>
        );
      }}
    </Show>
  );
}
