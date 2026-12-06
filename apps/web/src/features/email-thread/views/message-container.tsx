import type { EmailMessage } from '@app/features/email-message/core/email-message';
import { createMemo, Show } from 'solid-js';
import type { EmailMessageAction } from '../../email-message/components/message-actions';
import { isPersonalMessage } from '../../email-message/core/is-personal-message';
import { EmailMessageView } from '../../email-message/views/email-message';
import { DraftReplyButton } from '../components/draft-reply-button';
import { DraftReplyPreview } from '../components/draft-reply-preview';
import { useEmailThreadState } from '../context/email-thread-state-context';
import { useEmailThreadViewContext } from '../context/email-thread-view-context';
import { draftPreviewText } from '../core/draft-preview';
import { discardReplyDraft } from '../primitives/discard-reply-draft';
import { createDraftRefresh } from '../primitives/draft-refresh';
import {
  offersReplyAll,
  openEmailReplyComposerForMessage,
} from '../primitives/reply-actions';
import {
  revealMessageAfterLayout,
  scrollFocusedCardIntoView,
} from '../primitives/scroll-to-message';
import { BottomReplyButtons } from './bottom-reply-buttons';

interface MessageContainerProps {
  message: EmailMessage;
  isFirstMessage: boolean;
  isLastMessage: boolean;
  isSelected: boolean;
  allowHover: boolean;
  isExpanded: boolean;
  markdownDomRef?: (ref: HTMLDivElement) => void | HTMLDivElement;
}

export function MessageContainer(props: MessageContainerProps) {
  const {
    thread: threadContext,
    rendering,
    compose,
    draftReply,
  } = useEmailThreadViewContext();
  const isTouchDevice = threadContext.isTouch;
  const context = useEmailThreadState();
  const draftChild = createMemo(() => {
    if (!props.message.db_id) return undefined;
    const draft = context.drafts.getDraftForMessage(props.message.db_id);
    if (!draft) return undefined;
    return draft;
  });

  const showDesktopLastReplyControls = () =>
    context.permissions().canReply &&
    props.isLastMessage &&
    !!props.message.db_id &&
    !isTouchDevice() &&
    context.drafts.initialDraftsSettled();
  const hiddenActions = () => {
    const hidden: EmailMessageAction[] = [];
    const showReplyAll = offersReplyAll(
      props.message,
      threadContext.viewerEmail(),
      compose.accounts.inboxes(),
      compose.accounts.primaryId()
    );
    if (!showReplyAll) hidden.push('reply-all');
    if (!context.permissions().isOwner) hidden.push('forward');
    return hidden;
  };

  // The card selects itself; expanding is the collapsed row's extra behaviour.
  const handleExpand = () => {
    const messageId = props.message.db_id;
    if (!messageId) return;
    context.messages.setExpandedBodyId(messageId, true);
    revealMessageAfterLayout(
      messageId,
      context.messages.list(),
      context.messagesListRef()
    );
  };

  return (
    <EmailMessageView
      message={props.message}
      renderInvitation={rendering.renderInvitation}
      renderAvatar={rendering.renderAvatar}
      renderOperation={rendering.renderOperation}
      readReceipt={rendering.readReceipt?.(props.message)}
      showReadReceiptPixel={rendering.showReadReceiptPixel?.(props.message)}
      viewerEmail={threadContext.viewerEmail()}
      isTouch={threadContext.isTouch()}
      isPersonal={isPersonalMessage(
        props.message,
        threadContext.viewerEmail(),
        context.messages.personalSenders()
      )}
      showFullContent={props.isFirstMessage}
      isSelected={props.isSelected}
      allowHover={props.allowHover}
      isExpanded={props.isExpanded}
      aboveSentReply={context.messages.aboveSentReply(props.message)}
      onExpand={handleExpand}
      onExpandedChange={(expanded) =>
        context.messages.setExpandedBodyId(props.message.db_id, expanded)
      }
      onSelect={() => context.messages.setFocused(props.message.db_id)}
      onHover={() =>
        context.messages.setHovered({
          kind: 'message',
          id: props.message.db_id,
        })
      }
      onUnhover={() => {
        const hovered = context.messages.hovered();
        if (hovered?.kind === 'message' && hovered.id === props.message.db_id)
          context.messages.setHovered(undefined);
      }}
      onFocus={scrollFocusedCardIntoView}
      onOpenAttachment={rendering.openAttachment}
      onDownloadAttachment={rendering.downloadAttachment}
      hiddenActions={hiddenActions()}
      onReply={
        context.permissions().canReply
          ? (replyType) =>
              openEmailReplyComposerForMessage({
                ctx: context,
                message: props.message,
                replyType,
              })
          : undefined
      }
    >
      {/* PRIVATE-HOOK: email_reply_dialog:draft-preview */}
      <Show when={context.permissions().canReply && draftChild()}>
        {(draft) => (
          <div class="-mx-4 mt-3 border-t border-edge-muted px-4">
            <DraftReplyPreview
              text={draftPreviewText(draft())}
              onOpen={() => {
                const messageId = props.message.db_id;
                if (messageId)
                  context.mobileReplyComposer.openForMessage(messageId);
              }}
            />
          </div>
        )}
      </Show>
      <Show when={showDesktopLastReplyControls()}>
        <div class="relative -mx-4 mt-4 border-t border-edge-frame px-4">
          <BottomReplyButtons lastMessage={props.message} />
        </div>
      </Show>
    </EmailMessageView>
  );
}
