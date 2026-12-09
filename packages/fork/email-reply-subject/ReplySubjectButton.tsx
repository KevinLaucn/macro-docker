import { Button } from '../../../apps/web/src/components/ui';
import { t } from '../i18n/context';

export function ReplySubjectButton(props: {
  disabled?: boolean;
  mobile?: boolean;
  onClick: () => void;
}) {
  return (
    <Button
      variant="ghost"
      size="sm"
      class={props.mobile ? 'shrink-0 px-2 text-ink-placeholder' : undefined}
      disabled={props.disabled}
      onClick={props.onClick}
    >
      {t('Subject')}
    </Button>
  );
}
