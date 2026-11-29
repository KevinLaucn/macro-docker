import { type Accessor, createMemo } from 'solid-js';
import type { EmailMessage } from '../../email-message/core/email-message';

/** Selects the bottom reply action and standalone draft, without opening an editor. */
export function createThreadReplyArea(options: {
  messages: Accessor<EmailMessage[]>;
  allMessages: Accessor<EmailMessage[]>;
  canCompose: Accessor<boolean>;
  drafts: {
    getDraftForMessage(id: string): EmailMessage | undefined;
    initialDraftsSettled: Accessor<boolean>;
  };
  mobileReply: {
    open: Accessor<boolean>;
  };
}) {
  const emailReplyInfo = createMemo(() => {
    const filtered = options.messages();

    // If there are non draft messages in this thread, the bottom input will
    // be for sending a reply to the last message
    if (filtered.length !== 0) {
      const lastMessage = filtered.at(-1);
      if (!lastMessage || !lastMessage.db_id) return;
      return {
        replyingTo: lastMessage,
        draft: options.drafts.getDraftForMessage(lastMessage.db_id),
      };
    }

    // Otherwise, if the other messages in the thread are drafts,
    // the bottom input will be for editing and sending the latest/last draft
    const unfiltered = options.allMessages();

    if (unfiltered.length === 0) return;

    const latest = unfiltered.at(-1);

    if (!latest || !latest.is_draft) return;

    return { replyingTo: undefined, draft: latest };
  });

  // The bottom reply area renders when the user can compose and there's a
  // message to reply to or a draft to edit. Returns the reply info so it can
  // drive the keyed <Show> around the reply area.
  const replyArea = () => {
    if (!options.canCompose()) return;
    if (!options.drafts.initialDraftsSettled()) return;
    return emailReplyInfo();
  };

  const mobileBottomReplyMessage = createMemo(() => {
    if (options.mobileReply.open()) return;
    return replyArea()?.replyingTo;
  });

  return {
    info: emailReplyInfo,
    mobileMessage: mobileBottomReplyMessage,
  };
}
