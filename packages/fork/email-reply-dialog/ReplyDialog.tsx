import { type Accessor, createSignal, type JSX, Show } from 'solid-js';
import XIcon from '../../../apps/web/src/components/icon/system/regular/x.svg';
import { Button, cn, Dialog } from '../../../apps/web/src/components/ui';
import { isMobileWidth } from '../../../apps/web/src/lib/core/mobile/mobileWidth';
import { t } from '../i18n/context';

export function ReplyDialog(props: {
  open: boolean;
  close: () => void;
  children: (host: {
    fullscreen: Accessor<boolean>;
    portalMount: Accessor<HTMLDivElement | undefined>;
    onClose: () => void;
    registerClose: (handler: () => void) => void;
  }) => JSX.Element;
}) {
  const [content, setContent] = createSignal<HTMLDivElement>();
  let requestClose = props.close;

  return (
    <Dialog
      position="center"
      fullscreen={isMobileWidth()}
      contentRef={setContent}
      open={props.open}
      onOpenChange={(open) => {
        if (!open) requestClose();
      }}
      onEscapeKeyDown={(event) => {
        if (event.defaultPrevented) return;
        event.preventDefault();
        requestClose();
      }}
      class={cn(
        'flex max-h-full min-h-0 flex-col overflow-hidden bg-surface text-ink',
        !isMobileWidth() && 'reply-dialog-desktop'
      )}
    >
      <Dialog.Title class="sr-only">{t('Reply composer')}</Dialog.Title>
      <Show when={!isMobileWidth()}>
        <div class="flex shrink-0 items-center justify-between border-b border-edge-muted px-4 py-2">
          <span class="text-sm font-medium">{t('Email reply')}</span>
          <Button
            size="icon-sm"
            variant="ghost"
            aria-label={t('Close reply')}
            // Recipient fields can collapse on pointer down and move the
            // centered dialog. Keep the click targeted at this button.
            onPointerDown={(event) => {
              if (event.button === 0)
                event.currentTarget.setPointerCapture(event.pointerId);
            }}
            onClick={() => requestClose()}
          >
            <XIcon aria-hidden="true" />
          </Button>
        </div>
      </Show>
      <div
        class="relative flex min-h-0 flex-1 flex-col overflow-y-auto"
        classList={{ 'px-4': !isMobileWidth() }}
      >
        {props.children({
          fullscreen: isMobileWidth,
          portalMount: content,
          onClose: props.close,
          registerClose: (handler) => {
            requestClose = handler;
          },
        })}
      </div>
    </Dialog>
  );
}
