import {
  defaultReplyInbox,
  inboxAddresses,
  type SenderInbox,
} from '@app/features/email-compose/core/email-sender';
import { canReplyAll } from '@app/features/email-compose/core/recipient-conversion';
import type { ReplyType } from '@app/features/email-compose/core/reply-type';
import type { EmailMessage } from '@app/features/email-message/core/email-message';

import type { EmailThreadState } from './email-thread-state';

/**
 * Whether to offer Reply All beside Reply. The viewer is the inbox the reply
 * sends from, as the composer judges it, so a message from another of the
 * viewer's inboxes still counts as someone else's.
 */
export function offersReplyAll(
  message: EmailMessage,
  viewerEmail: string | undefined,
  inboxes: readonly SenderInbox[],
  primaryInboxId: string | undefined
) {
  const ownAddresses = inboxAddresses(
    defaultReplyInbox(inboxes, message, primaryInboxId)
  );
  if (ownAddresses.length === 0 && viewerEmail) ownAddresses.push(viewerEmail);
  return canReplyAll(message, ownAddresses);
}

export function openEmailReplyComposerForMessage(args: {
  ctx: EmailThreadState;
  message: EmailMessage;
  replyType: ReplyType;
}) {
  const messageId = args.message.db_id;
  if (!messageId) return false;

  const permissions = args.ctx.permissions();
  if (!permissions.canReply) return false;
  // A forward re-sends the message's attachments, which only the inbox holding
  // them can do; recipients of a shared thread reply instead.
  if (args.replyType === 'forward' && !permissions.isOwner) return false;

  // The reply type and focus land through the reply request: the mounted
  // composer's effect applies them to its own (seed-keyed) form instance.
  // Writing to the form registry from here would target the wrong entry —
  // the registry key includes a seed only the composer knows.
  args.ctx.replyRequest.set(messageId, args.replyType);

  // PRIVATE-HOOK: email_reply_dialog:open
  args.ctx.mobileReplyComposer.openForMessage(messageId);
  return true;
}
