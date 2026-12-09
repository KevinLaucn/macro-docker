import { createRoot, createSignal } from 'solid-js';
import { describe, expect, it } from 'vitest';
import {
  createReplySubjectState,
  isReplySubjectModified,
} from './replySubjectState';

describe('isReplySubjectModified', () => {
  it('returns false when subject matches default (with whitespace)', () => {
    expect(isReplySubjectModified('Re: Hello', 'Re: Hello')).toBe(false);
    expect(isReplySubjectModified('  Re: Hello  ', 'Re: Hello')).toBe(false);
  });

  it('returns false when subject is blank', () => {
    expect(isReplySubjectModified('', 'Re: Hello')).toBe(false);
    expect(isReplySubjectModified('   ', 'Re: Hello')).toBe(false);
  });

  it('returns true when subject differs from default, even with Re: prefix', () => {
    expect(isReplySubjectModified('Re: Updated Topic', 'Re: Hello')).toBe(
      true
    );
    expect(isReplySubjectModified('New Topic', 'Re: Hello')).toBe(true);
  });
});

describe('createReplySubjectState', () => {
  it('hides subject by default when feature is enabled and not editing existing', () => {
    createRoot((dispose) => {
      const [subject, setSubject] = createSignal('Re: Hello');
      const state = createReplySubjectState({
        enabled: () => true,
        subject,
        defaultSubject: () => 'Re: Hello',
      });

      expect(state.visible()).toBe(false);
      expect(state.modified()).toBe(false);

      state.openAndFocus();
      expect(state.visible()).toBe(true);

      state.reset();
      expect(state.visible()).toBe(false);

      // Restoring a draft with a modified subject auto-expands
      setSubject('Re: Changed');
      expect(state.modified()).toBe(true);
      expect(state.visible()).toBe(true);
      dispose();
    });
  });

  it('stays hidden when feature is disabled unless editing existing', () => {
    createRoot((dispose) => {
      const [editingExisting, setEditingExisting] = createSignal(false);
      const state = createReplySubjectState({
        enabled: () => false,
        subject: () => 'Re: Changed',
        defaultSubject: () => 'Re: Hello',
        isEditingExisting: editingExisting,
      });

      expect(state.modified()).toBe(false);
      expect(state.visible()).toBe(false);

      state.openAndFocus();
      expect(state.visible()).toBe(false);

      setEditingExisting(true);
      expect(state.visible()).toBe(true);
      dispose();
    });
  });
});
