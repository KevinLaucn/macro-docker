import { t } from '@macro/i18n';
import { Button, cn, Dialog, Dropdown } from '@ui';
import { createMemo, Show } from 'solid-js';
import {
  analyzeEmailImageSource,
  type EmailImageSourceAnalysis,
  type EmailImageSourceKind,
  type EmailImageSourceTone,
} from './analyzer';
import { useEmailImageSourceContext } from './context';

function InfoIcon(props: { class?: string }) {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 256 256"
      fill="currentColor"
      class={props.class}
      aria-hidden="true"
    >
      <path d="M128,24A104,104,0,1,0,232,128,104.11,104.11,0,0,0,128,24Zm0,192a88,88,0,1,1,88-88A88.1,88.1,0,0,1,128,216Zm16-40a8,8,0,0,1-8,8,16,16,0,0,1-16-16V128a8,8,0,0,1,0-16,16,16,0,0,1,16,16v40A8,8,0,0,1,144,176ZM112,84a12,12,0,1,1,12,12A12,12,0,0,1,112,84Z" />
    </svg>
  );
}

function WarningCircleIcon(props: { class?: string }) {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 256 256"
      fill="currentColor"
      class={props.class}
      aria-hidden="true"
    >
      <path d="M128,24A104,104,0,1,0,232,128,104.11,104.11,0,0,0,128,24Zm0,192a88,88,0,1,1,88-88A88.1,88.1,0,0,1,128,216Zm-8-80V80a8,8,0,0,1,16,0v56a8,8,0,0,1-16,0Zm20,36a12,12,0,1,1-12-12A12,12,0,0,1,140,172Z" />
    </svg>
  );
}

export interface EmailImageSourceButtonProps {
  imageUrl?: string | null;
  shownUrl?: string | null;
  variant?: 'button' | 'menu-item';
  onMenuAction?: () => void;
}

function getKindLabel(kind: EmailImageSourceKind): string {
  switch (kind) {
    case 'cid':
      return t('emailImageSource.kind.cid');
    case 'sfs':
      return t('emailImageSource.kind.sfs');
    case 'external':
      return t('emailImageSource.kind.external');
    default:
      return t('emailImageSource.kind.unknown');
  }
}

function getTooltipText(analysis: EmailImageSourceAnalysis): string {
  switch (analysis.kind) {
    case 'cid':
      return t('emailImageSource.tooltip.cid');
    case 'sfs':
      return t('emailImageSource.tooltip.sfs');
    case 'external':
      return t('emailImageSource.tooltip.external');
    default:
      return t('emailImageSource.tooltip.unknown');
  }
}

function getToneClass(tone: EmailImageSourceTone): string {
  switch (tone) {
    case 'success':
      return 'text-success';
    case 'warning':
      return 'text-warning';
    default:
      return 'text-ink-muted';
  }
}

function formatBooleanState(value: boolean | null): string {
  if (value === true) return t('emailImageSource.value.yes');
  if (value === false) return t('emailImageSource.value.no');
  return t('emailImageSource.value.unknown');
}

function renderSourceIcon(kind: EmailImageSourceKind, tone: EmailImageSourceTone, sizeClass: string) {
  const toneClass = getToneClass(tone);
  return (
    <Show
      when={kind === 'sfs'}
      fallback={
        <InfoIcon
          class={cn(sizeClass, 'shrink-0 pointer-events-none', toneClass)}
        />
      }
    >
      <WarningCircleIcon
        class={cn(sizeClass, 'shrink-0 pointer-events-none', toneClass)}
      />
    </Show>
  );
}

export function EmailImageSourceDialog(props: {
  analysis: EmailImageSourceAnalysis | null;
  onClose: () => void;
}) {
  return (
    <Show when={props.analysis}>
      {(current) => (
        <Dialog
          open={true}
          onOpenChange={(isOpen) => {
            if (!isOpen) props.onClose();
          }}
          aria-label={t('emailImageSource.dialogTitle')}
          class="max-w-md w-full"
        >
          <div
            class="flex flex-col gap-3 p-4 text-sm text-ink"
            onClick={(e: MouseEvent) => e.stopPropagation()}
          >
            <div class="flex items-center gap-2 font-medium text-base">
              {renderSourceIcon(current().kind, current().tone, 'size-4')}
              <span>{t('emailImageSource.dialogTitle')}</span>
            </div>

            <dl class="flex flex-col gap-2.5 text-xs">
              <div class="flex flex-col gap-0.5">
                <dt class="text-ink-muted">
                  {t('emailImageSource.field.imageType')}
                </dt>
                <dd class={cn('font-medium', getToneClass(current().tone))}>
                  {getKindLabel(current().kind)}
                </dd>
              </div>

              <div class="flex flex-col gap-0.5">
                <dt class="text-ink-muted">
                  {t('emailImageSource.field.originalRef')}
                </dt>
                <dd class="font-mono break-all text-ink">
                  {current().originalRef ?? t('emailImageSource.value.unknown')}
                </dd>
              </div>

              <div class="flex flex-col gap-0.5">
                <dt class="text-ink-muted">
                  {t('emailImageSource.field.embeddedInOriginalMail')}
                </dt>
                <dd class="text-ink">
                  {formatBooleanState(current().embeddedInOriginalMail)}
                </dd>
              </div>

              <div class="flex flex-col gap-0.5">
                <dt class="text-ink-muted">
                  {t('emailImageSource.field.currentLoadSource')}
                </dt>
                <dd class="font-mono break-all text-ink">
                  {current().currentLoadSource ??
                    t('emailImageSource.value.unknown')}
                </dd>
              </div>

              <Show when={current().sfsBackupUrl}>
                {(backupUrl) => (
                  <div class="flex flex-col gap-0.5">
                    <dt class="text-ink-muted">
                      {t('emailImageSource.field.sfsBackupUrl')}
                    </dt>
                    <dd class="font-mono break-all text-ink">{backupUrl()}</dd>
                  </div>
                )}
              </Show>

              <div class="flex flex-col gap-0.5">
                <dt class="text-ink-muted">
                  {t('emailImageSource.field.dependsOnMacroServer')}
                </dt>
                <dd class="text-ink">
                  {formatBooleanState(current().dependsOnMacroServer)}
                </dd>
              </div>
            </dl>
          </div>
        </Dialog>
      )}
    </Show>
  );
}

export function EmailImageSourceButton(props: EmailImageSourceButtonProps) {
  const emailContext = useEmailImageSourceContext();
  if (!emailContext) return null;

  const analysis = createMemo(() =>
    analyzeEmailImageSource({
      imageUrl: props.imageUrl,
      shownUrl: props.shownUrl,
      context: emailContext.message(),
    })
  );

  const renderIcon = (sizeClass: string) =>
    renderSourceIcon(analysis().kind, analysis().tone, sizeClass);

  return (
    <Show when={emailContext.message()}>
      <Show
        when={props.variant === 'menu-item'}
        fallback={
          <Button
            variant="ghost"
            size="icon-sm"
            tooltip={getTooltipText(analysis())}
            aria-label={t('emailImageSource.buttonLabel')}
            on:mousedown={(e: MouseEvent) => {
              e.preventDefault();
              e.stopPropagation();
              emailContext.openInspector(analysis());
            }}
            onClick={(e: MouseEvent) => {
              e.preventDefault();
              e.stopPropagation();
            }}
          >
            {renderIcon('size-3.5 touch:size-6')}
          </Button>
        }
      >
        <Dropdown.Item
          onSelect={() => {
            emailContext.openInspector(analysis());
            props.onMenuAction?.();
          }}
        >
          {renderIcon('size-4')}
          <span class="flex-1 truncate">
            {t('emailImageSource.buttonLabel')}
          </span>
        </Dropdown.Item>
      </Show>
    </Show>
  );
}

export function EmailImageSourceMenuItem(
  props: Omit<EmailImageSourceButtonProps, 'variant'>
) {
  return <EmailImageSourceButton {...props} variant="menu-item" />;
}
