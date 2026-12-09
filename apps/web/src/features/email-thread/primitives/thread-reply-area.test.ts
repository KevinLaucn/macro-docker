import { createRoot, createSignal } from 'solid-js';
import { expect, it } from 'vitest';
import { message } from '../tests/fixtures';
import { createThreadReplyArea } from './thread-reply-area';

it('leaves a saved reply closed and keeps its action available after editor close', () =>
  createRoot((dispose) => {
    try {
      const parent = message('parent');
      const [open, setOpen] = createSignal(false);
      const [settled, setSettled] = createSignal(false);
      const [draft, setDraft] = createSignal(
        message('draft', {
          is_draft: true,
          replying_to_id: 'parent',
        })
      );
      const area = createThreadReplyArea({
        messages: () => [parent],
        allMessages: () => [parent, draft()],
        canCompose: () => true,
        drafts: { getDraftForMessage: draft, initialDraftsSettled: settled },
        mobileReply: { open },
      });
      expect(area.mobileMessage()).toBeUndefined();
      setSettled(true);
      expect(area.mobileMessage()).toBe(parent);
      setOpen(true);
      expect(area.mobileMessage()).toBeUndefined();
      setOpen(false);
      setDraft(message('saved', { is_draft: true, replying_to_id: 'parent' }));
      expect(area.info()?.draft?.db_id).toBe('saved');
      expect(area.mobileMessage()).toBe(parent);
    } finally {
      dispose();
    }
  }));
