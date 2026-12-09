import { EmailRowStylePreview } from '@app/features/email-view/components/EmailRowStylePreview';
import {
  chosenEmailRowStyle,
  setEmailRowStyle,
} from '@app/features/email-view/primitives/email-row-style';
import { useFeatureFlag } from '@app/lib/analytics/posthog';
import { t as tApp } from '@app/lib/i18n';
import {
  markEmailReadOnOpen,
  setMarkEmailReadOnOpen,
} from '@app/preferences/email-read-on-open';
import { useHasPaidAccess } from '@core/auth/license';
import {
  currentModelId,
  FREE_DEFAULT_MODEL,
  MODEL_PRETTYNAME,
  PAID_MODELS,
} from '@core/component/AI/constant/model';
import { toast } from '@core/component/Toast/Toast';
import {
  enableEmailDraftReply,
  enableEmailFocus,
} from '@core/constant/featureFlags';
import { useSettingsState } from '@core/constant/SettingsState';
import { useSettingsTabAvailable } from '@core/constant/settingsTabsConfig';
import { useUserId } from '@core/context/user';
import { useEmailLinks } from '@core/email-link';
import { fireAndForget } from '@core/util/fireAndForget';
import { t } from '@macro/i18n';
import {
  useDraftReplySettingsQuery,
  useSaveDraftReplySettingsMutation,
} from '@queries/email/draft-reply';
import { useUpdateEmailSettingsMutation } from '@queries/email/settings';
import { queryReadyGate } from '@queries/gate';
import type {
  DraftReplySettings,
  Link as EmailLink,
} from '@service-email/generated/schemas';
import { Button, Tabs, ToggleSwitch } from '@ui';
import { Skeleton } from '@ui/components/Skeleton';
import { createMemo, For, Show, Suspense } from 'solid-js';
import { SettingsSelect } from './components/settings-select';
import { SettingsRowsSkeleton } from './components/settings-skeletons';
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
            <SettingsRowsSkeleton
              label={t('Loading accounts', 'email')}
              count={2}
              leading="icon"
            />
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
        <Suspense fallback={<SignatureSkeleton />}>
          <EmailSignatures />
        </Suspense>
      </SettingsSection>
      <SettingsSection
        title={t('Read receipts')}
        description={t('See when recipients open messages you send.')}
      >
        <Suspense
          fallback={
            <SettingsRowsSkeleton
              label={t('Loading accounts', 'email')}
              count={2}
              leading="icon"
            />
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
      <DraftReplySettingsRows />
    </SettingsCard>
  );
}

/** The model option that saves no model: the free model writes, unbilled. */
const FREE_MODEL_OPTION = 'free';

/**
 * Draft reply's rows: the model a click drafts with, and drafts written
 * ahead of time for Focus threads with theirs. The free plan has only the
 * free model, so it gets no model rows.
 */
function DraftReplySettingsRows() {
  const flag = useFeatureFlag(enableEmailDraftReply);
  const focus = useFeatureFlag(enableEmailFocus);
  const paid = useHasPaidAccess();
  const settings = useDraftReplySettingsQuery(() => flag().enabled);
  const save = useSaveDraftReplySettingsMutation();
  const current = () => (queryReadyGate(settings) ? settings.data : undefined);
  const modelOptions = createMemo(() => [
    { id: FREE_MODEL_OPTION, name: tApp('settingsEmail.freeModel') },
    ...PAID_MODELS.filter((model) => model !== FREE_DEFAULT_MODEL).map(
      (model) => ({ id: model, name: MODEL_PRETTYNAME[model] })
    ),
  ]);
  // A retired choice shows its replacement, which is what drafts run on.
  const shownModel = (model: string | null | undefined) => {
    const current = model ? currentModelId(model) : undefined;
    return current && modelOptions().some((option) => option.id === current)
      ? current
      : FREE_MODEL_OPTION;
  };
  const savedModel = (id: string) => (id === FREE_MODEL_OPTION ? null : id);
  const update = (change: Partial<DraftReplySettings>) => {
    const base = current();
    if (!base) return;
    save.mutate(
      { ...base, ...change },
      { onError: () => toast.failure(tApp('settingsEmail.draftSettingsFailed')) }
    );
  };

  return (
    <Show when={flag().enabled && current()}>
      {(value) => (
        <>
          <Show when={paid()}>
            <SettingsRow
              stackOnNarrow
              label={tApp('settingsEmail.draftReplyModel')}
            >
              <SettingsSelect
                label={tApp('settingsEmail.draftReplyModel')}
                class="w-full @[460px]:w-auto @[460px]:min-w-64 @[460px]:max-w-[22rem]"
                options={modelOptions()}
                value={shownModel(value().click_model)}
                onChange={(id) => update({ click_model: savedModel(id) })}
              />
            </SettingsRow>
          </Show>
          <Show when={focus().enabled}>
            <SettingsRow label={tApp('settingsEmail.draftFocusAhead')}>
              <ToggleSwitch
                size="md"
                label={tApp('settingsEmail.draftFocusAhead')}
                labelClass="sr-only"
                checked={value().ahead_enabled}
                onChange={(on) => update({ ahead_enabled: on })}
              />
            </SettingsRow>
            <Show when={paid() && value().ahead_enabled}>
              <SettingsRow
                stackOnNarrow
                label={tApp('settingsEmail.aheadDraftModel')}
              >
                <SettingsSelect
                  label={tApp('settingsEmail.aheadDraftModel')}
                  class="w-full @[460px]:w-auto @[460px]:min-w-64 @[460px]:max-w-[22rem]"
                  options={modelOptions()}
                  value={shownModel(value().ahead_model)}
                  onChange={(id) => update({ ahead_model: savedModel(id) })}
                />
              </SettingsRow>
            </Show>
          </Show>
        </>
      )}
    </Show>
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
      <Show when={!query.isPending} fallback={<SignatureSkeleton />}>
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
            <Suspense fallback={<SignatureSkeleton />}>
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
        <SettingsRowsSkeleton
          label={t('Loading accounts', 'email')}
          count={2}
          control="toggle"
        />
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

/** A signature's account row over its editor block. */
function SignatureSkeleton() {
  return (
    <Skeleton.Root label="Loading signatures" class="flex flex-col gap-2">
      <SettingsRowsSkeleton count={1} leading="icon" control="none" />
      <Skeleton.Box radius="xl" class="h-44 w-full" />
    </Skeleton.Root>
  );
}
