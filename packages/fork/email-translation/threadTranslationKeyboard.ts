import { registerHotkey } from '@core/hotkey/hotkeys';
import { fireAndForget } from '@core/util/fireAndForget';
import { t } from '@macro/i18n';
import {
  emailTranslationEnabled,
  getThreadTranslationStatus,
} from './emailTranslationState';
import type { TranslatableMessage } from './translateMessage';
import { toggleThreadTranslation } from './translateThread';
import { isTranslationSupported } from './translatorClient';

export function registerEmailThreadTranslationHotkey(
  scopeId: string,
  handler?: () => boolean
): void {
  if (!handler) return;
  registerHotkey({
    hotkey: 'q',
    scopeId,
    description: () => t('AI翻译'),
    keyDownHandler: (event) => (event?.repeat ? true : handler()),
    displayPriority: 7,
  });
}

export function createEmailThreadTranslationHandler(options: {
  threadId: () => string;
  title?: string;
  messages: () => TranslatableMessage[];
}): () => boolean {
  return () => {
    const threadId = options.threadId();
    const messages = options.messages();
    if (
      !emailTranslationEnabled() ||
      !isTranslationSupported() ||
      !threadId ||
      (!messages.length && !options.title) ||
      getThreadTranslationStatus(threadId) === 'loading'
    ) {
      return false;
    }

    fireAndForget(
      toggleThreadTranslation(threadId, messages, options.title),
      'email-translation'
    );
    return true;
  };
}
