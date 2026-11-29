import { describe, expect, it, vi } from 'vitest';
import { message as emailMessage } from '../../email-message/tests/messages';
import { message } from '../tests/fixtures';
import type { EmailThreadState } from './email-thread-state';
import {
  offersReplyAll,
  openEmailReplyComposerForMessage,
} from './reply-actions';

function setup(permissions = { isOwner: true, canReply: true }) {
  const ctx = {
    permissions: () => permissions,
    replyRequest: { set: vi.fn() },
    mobileReplyComposer: { openForMessage: vi.fn() },
  };
  return { ctx, state: ctx as unknown as EmailThreadState };
}

describe('openEmailReplyComposerForMessage', () => {
  it.each(['reply', 'reply-all', 'forward'] as const)(
    'opens the same composer for %s on the requested message',
    (replyType) => {
      const { ctx, state } = setup();
      expect(
        openEmailReplyComposerForMessage({
          ctx: state,
          message: message('target'),
          replyType,
        })
      ).toBe(true);
      expect(ctx.replyRequest.set).toHaveBeenCalledWith('target', replyType);
      expect(ctx.mobileReplyComposer.openForMessage).toHaveBeenCalledWith(
        'target'
      );
    }
  );

  it('lets an edit recipient of a shared thread reply but not forward', () => {
    const { ctx, state } = setup({ isOwner: false, canReply: true });
    const open = (replyType: 'reply-all' | 'forward') =>
      openEmailReplyComposerForMessage({
        ctx: state,
        message: message('last'),
        replyType,
      });

    expect(open('forward')).toBe(false);
    expect(ctx.replyRequest.set).not.toHaveBeenCalled();
    expect(open('reply-all')).toBe(true);
    expect(ctx.replyRequest.set).toHaveBeenCalledWith('last', 'reply-all');
  });

  it('opens nothing for a view-only recipient', () => {
    const { ctx, state } = setup({ isOwner: false, canReply: false });

    const opened = openEmailReplyComposerForMessage({
      ctx: state,
      message: message('last'),
      replyType: 'reply-all',
    });

    expect(opened).toBe(false);
    expect(ctx.mobileReplyComposer.openForMessage).not.toHaveBeenCalled();
  });
});

describe('offersReplyAll', () => {
  const inboxes = [
    {
      id: 'inbox',
      email_address: 'viewer@example.com',
      sendAs: [{ email_address: 'alias@example.com' }],
    },
    { id: 'other', email_address: 'second@example.com' },
  ];

  it('judges the viewer by the inbox the reply sends from, with its aliases', () => {
    const toAlias = emailMessage('to-alias', {
      cc: [{ email: 'alias@example.com' }],
    });

    expect(offersReplyAll(toAlias, undefined, inboxes, 'other')).toBe(false);
  });

  // The composer treats the viewer's other inbox as someone else, so Reply
  // goes only to it and Reply all is the way to reach everyone else.
  it("offers Reply all on a message from the viewer's other inbox", () => {
    const fromOtherInbox = emailMessage('from-other', {
      from: { email: 'second@example.com' },
      to: [{ email: 'viewer@example.com' }, { email: 'other@example.com' }],
    });

    expect(offersReplyAll(fromOtherInbox, undefined, inboxes, 'other')).toBe(
      true
    );
  });

  it("falls back to the primary inbox for a thread shared from another's inbox", () => {
    const shared = emailMessage('shared', {
      link_id: 'owner-inbox',
      from: { email: 'second@example.com' },
      to: [{ email: 'owner@example.com' }],
    });

    expect(offersReplyAll(shared, undefined, inboxes, 'other')).toBe(false);
  });
});
