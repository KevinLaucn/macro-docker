import { EmailRowStylePreview } from '@app/features/email-view/components/EmailRowStylePreview';
import {
  chosenEmailRowStyle,
  setEmailRowStyle,
} from '@app/features/email-view/primitives/email-row-style';
import { t as tApp } from '@app/lib/i18n';
import {
  markEmailReadOnOpen,
  setMarkEmailReadOnOpen,
} from '@app/preferences/email-read-on-open';
import { toast } from '@core/component/Toast/Toast';
import { useSettingsState } from '@core/constant/SettingsState';
import { useSettingsTabAvailable } from '@core/constant/settingsTabsConfig';
import { useUserId } from '@core/context/user';
import { useEmailLinks } from '@core/email-link';
import { fireAndForget } from '@core/util/fireAndForget';
import { t } from '@macro/i18n';
import { useUpdateEmailSettingsMutation } from '@queries/email/settings';
import type { Link as EmailLink } from '@service-email/generated/schemas';
import { Button, Tabs, ToggleSwitch } from '@ui';
import { For, Show, Suspense } from 'solid-js';
import { EmailCard } from './Email';
import {
  SettingsCard,
  SettingsPage,
  SettingsRow,
  SettingsSection,
} from './primitives';
import { SignatureSection } from './SignatureSection';

/**
 * `displayOptions` shows the Mail row style; the phone settings sheet leaves
 * it out because phones always show Minimalist rows.
 */
export function EmailSettings(props: { displayOptions: boolean }) {
  const { openSettings } = useSettingsState();
  const isAvailable = useSettingsTabAvailable();
  return (
    <SettingsPage
      title={t('Email', 'email')}
      description={t(
        'Manage your inboxes and the signature you send with each account.',
        'email'
      )}
    >
      <SettingsSection
        title={t('Accounts', 'email')}
        description={t(
          'Connect email accounts and manage their sync with Macro.',
          'email'
        )}
      >
        <Suspense
          fallback={
            <p role="status" class="text-sm text-ink-muted">
              {t('Loading accounts…', 'email')}
            </p>
          }
        >
          <EmailCard />
        </Suspense>
      </SettingsSection>
      <Show when={props.displayOptions}>
        <SettingsSection
          title={tApp('settingsEmail.displayOptions')}
          target="Display options"
          description={tApp('settingsEmail.displayOptionsDescription')}
        >
          <EmailDisplayOptions />
        </SettingsSection>
      </Show>
      <SettingsSection title={tApp('settingsEmail.behavior')} target="Behavior">
        <EmailBehaviorOptions />
      </SettingsSection>
      <SettingsSection
        title={t('Signatures', 'email')}
        description={t(
          'Create a signature for each email account and preview it before sending.',
          'email'
        )}
      >
        <Suspense
          fallback={
            <p role="status" class="text-sm text-ink-muted">
              {t('Loading signatures…', 'email')}
            </p>
          }
        >
          <EmailSignatures />
        </Suspense>
      </SettingsSection>
      <SettingsSection
        title={t('Read receipts')}
        description={t('See when recipients open messages you send.')}
      >
        <Suspense
          fallback={
            <p role="status" class="text-sm text-ink-muted">
              {t('Loading accounts…', 'email')}
            </p>
          }
        >
          <EmailReadReceipts />
        </Suspense>
      </SettingsSection>
      <Show when={isAvailable('Notifications') || isAvailable('Calendar')}>
        <SettingsSection title={t('Related settings', 'email')}>
          <SettingsCard>
            <Show when={isAvailable('Notifications')}>
              <SettingsRow
                stackOnNarrow
                label={t('Email notifications', 'email')}
                description={t(
                  'Choose your email alerts and digest delivery.',
                  'email'
                )}
              >
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => openSettings('Notifications')}
                >
                  {t('Manage notifications', 'email')}
                </Button>
              </SettingsRow>
            </Show>
            <Show when={isAvailable('Calendar')}>
              <SettingsRow
                stackOnNarrow
                label={t('Calendars', 'email')}
                description={t(
                  'Manage the calendars connected to your email accounts.',
                  'email'
                )}
              >
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => openSettings('Calendar')}
                >
                  {t('Manage calendars', 'email')}
                </Button>
              </SettingsRow>
            </Show>
          </SettingsCard>
        </SettingsSection>
      </Show>
    </SettingsPage>
  );
}

/** The Row style control and its live sample, as Display options shows them. */
export function EmailDisplayOptions() {
  return (
    <SettingsCard>
      {/* One card child, so the card draws no divider above the sample. */}
      <div>
        <SettingsRow stackOnNarrow label={tApp('settingsEmail.rowStyle')}>
          <Tabs
            aria-label={tApp('settingsEmail.rowStyle')}
            touch="segmented"
            size="sm"
            options={[
              { value: 'minimalist', label: tApp('settingsEmail.minimalist') },
              { value: 'classic', label: tApp('settingsEmail.classic') },
            ]}
            value={chosenEmailRowStyle()}
            onChange={setEmailRowStyle}
          />
        </SettingsRow>
        <EmailRowStylePreview
          rowStyle={chosenEmailRowStyle()}
          class="mx-4 mb-4"
        />
        <p class="sr-only">{tApp('settingsEmail.rowStyleDescription')}</p>
      </div>
    </SettingsCard>
  );
}

function EmailBehaviorOptions() {
  return (
    <SettingsCard>
      <SettingsRow label={tApp('settingsEmail.markReadOnOpen')}>
        <ToggleSwitch
          size="md"
          label={tApp('settingsEmail.markReadOnOpen')}
          labelClass="sr-only"
          checked={markEmailReadOnOpen()}
          onChange={setMarkEmailReadOnOpen}
        />
      </SettingsRow>
    </SettingsCard>
  );
}

function EmailSignatures() {
  const userId = useUserId();
  const { query } = useEmailLinks();
  const links = () => (query.isSuccess ? query.data.links : []);
  return (
    <Show
      when={!query.isError}
      fallback={
        <SettingsCard>
          <SettingsRow label={t("Couldn't load signatures", 'email')}>
            <Button
              variant="secondary"
              onClick={() => fireAndForget(query.refetch(), 'email-settings')}
            >
              {t('Try again', 'email')}
            </Button>
          </SettingsRow>
        </SettingsCard>
      }
    >
      <Show
        when={!query.isPending}
        fallback={
          <p role="status" class="text-sm text-ink-muted">
            {t('Loading signatures…', 'email')}
          </p>
        }
      >
        <For
          each={links()}
          fallback={
            <SettingsCard>
              <SettingsRow
                label={t(
                  'Connect an email account above to add a signature.',
                  'email'
                )}
              />
            </SettingsCard>
          }
        >
          {(link) => (
            <Suspense
              fallback={
                <p role="status" class="text-sm text-ink-muted">
                  {t('Loading signature…', 'email')}
                </p>
              }
            >
              <SignatureSection
                link={link}
                shared={link.macro_id !== userId()}
              />
            </Suspense>
          )}
        </For>
      </Show>
    </Show>
  );
}

function EmailReadReceipts() {
  const userId = useUserId();
  const { query } = useEmailLinks();
  const links = () =>
    (query.isSuccess ? query.data.links : []).filter(
      (link) => link.macro_id === userId()
    );
  return (
    <Show
      when={!query.isPending}
      fallback={
        <p role="status" class="text-sm text-ink-muted">
          {t('Loading accounts…', 'email')}
        </p>
      }
    >
      <Show
        when={query.isSuccess}
        fallback={
          <SettingsCard>
            <SettingsRow label={t("Couldn't load accounts")}>
              <Button
                variant="outline"
                onClick={() => fireAndForget(query.refetch(), 'email-settings')}
              >
                {t('Try again', 'email')}
              </Button>
            </SettingsRow>
          </SettingsCard>
        }
      >
        <SettingsCard>
          <For
            each={links()}
            fallback={
              <SettingsRow
                label={t(
                  'Connect an email account above to use read receipts.'
                )}
              />
            }
          >
            {(link) => <ReadReceiptsRow link={link} />}
          </For>
        </SettingsCard>
      </Show>
    </Show>
  );
}

function ReadReceiptsRow(props: { link: EmailLink }) {
  const updateSettings = useUpdateEmailSettingsMutation();
  return (
    <SettingsRow label={props.link.email_address}>
      <ToggleSwitch
        size="md"
        label={t('Read receipts for {email_address}', {
          email_address: props.link.email_address,
        })}
        labelClass="sr-only"
        checked={props.link.settings.read_receipts_enabled ?? true}
        disabled={updateSettings.isPending}
        onChange={(checked) =>
          updateSettings.mutate(
            {
              linkId: props.link.id,
              settings: { read_receipts_enabled: checked },
            },
            {
              onError: () =>
                toast.failure(t('Failed to update read receipts.')),
            }
          )
        }
      />
    </SettingsRow>
  );
}
