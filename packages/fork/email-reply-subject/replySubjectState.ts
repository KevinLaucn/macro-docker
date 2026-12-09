import { type Accessor, createSignal } from 'solid-js';

/**
 * Returns true when the reply subject has been changed from its auto-filled
 * default (trimmed comparison).
 */
export function isReplySubjectModified(
  subject: string | undefined,
  defaultSubject: string | undefined
): boolean {
  const current = (subject ?? '').trim();
  const baseline = (defaultSubject ?? '').trim();
  return current.length > 0 && current !== baseline;
}

export type ReplySubjectState = {
  /** Whether the subject input row should be visible. */
  visible: Accessor<boolean>;
  /** Whether the subject differs from the default reply subject. */
  modified: Accessor<boolean>;
  /** Expands the subject row and focuses its input on the next microtask. */
  openAndFocus: () => void;
  /** Binds the underlying input element so openAndFocus can focus it. */
  setInputRef: (el: HTMLInputElement | undefined) => void;
  /** Resets manual expansion state (e.g. when discarding a draft). */
  reset: () => void;
};

/**
 * Isolated state controller for editing the subject on email replies.
 * When `enabled()` is false, only `isEditingExisting` reveals the subject row,
 * preserving upstream behavior verbatim.
 */
export function createReplySubjectState(options: {
  enabled: Accessor<boolean>;
  subject: Accessor<string>;
  defaultSubject: Accessor<string>;
  isEditingExisting?: Accessor<boolean>;
}): ReplySubjectState {
  const [expanded, setExpanded] = createSignal(false);
  const [inputRef, setInputRef] = createSignal<HTMLInputElement>();

  const modified = () =>
    options.enabled() &&
    isReplySubjectModified(options.subject(), options.defaultSubject());

  const visible = () => {
    if (options.isEditingExisting?.()) return true;
    if (!options.enabled()) return false;
    return expanded() || modified();
  };

  const openAndFocus = () => {
    if (!options.enabled()) return;
    setExpanded(true);
    queueMicrotask(() => inputRef()?.focus());
  };

  const reset = () => {
    setExpanded(false);
  };

  return {
    visible,
    modified,
    openAndFocus,
    setInputRef,
    reset,
  };
}
