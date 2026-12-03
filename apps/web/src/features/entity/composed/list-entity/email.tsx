import { AwaitingReplyTag } from '@app/features/extensions/AwaitingReplyTag';
import { inboxIconProps } from '@core/component/inboxIcon';
import { UserIcon } from '@core/component/UserIcon';
import { useEmailLinksContext } from '@core/context/emailLinks';
import { useEmailRowTranslation } from '@macro/email-translation';
import { cn } from '@ui';
import { type Accessor, createMemo, type JSX, Show } from 'solid-js';
import { DraftBadge } from '../../components/Badges';
import { Entity } from '../../entity';
import { HitSnippet } from '../../extractors-search/HitSnippet';
import { getSnippetHit } from '../../extractors-search/snippet-entity';
import {
  type EmailEntity,
  type EntityData,
  isEmailEntity,
} from '../../types/entity';

/** Resolves the linked inbox a thread belongs to when it is visible to the user. */
export function useOwningInbox(entity: Accessor<EmailEntity | undefined>) {
  const { links } = useEmailLinksContext();
  return createMemo(() => {
    const linkId = entity()?.linkId;
    if (!linkId) return undefined;
    const availableLinks = links();
    return availableLinks.find((link) => link.id === linkId);
  });
}

/** Keeps inbox attribution reactive when a recycled list row changes entity. */
export function useOwningInboxForEntity(entity: Accessor<EntityData>) {
  return useOwningInbox(() => {
    const current = entity();
    return isEmailEntity(current) ? current : undefined;
  });
}

/** Shows the authorized Gmail identity that owns this thread. */
export function EmailInboxChip(props: { entity: EmailEntity; class?: string }) {
  const inbox = useOwningInbox(() => props.entity);
  return (
    <Show when={inbox()}>
      {(link) => (
        <span
          class={cn('flex shrink-0 items-center', props.class)}
          title={link().email_address}
        >
          <UserIcon
            {...inboxIconProps(link().email_address)}
            photoUrl={link().photo_url ?? undefined}
            size="sm"
            suppressClick
            class="shrink-0"
          />
        </span>
      )}
    </Show>
  );
}

export function EmailIdentity(props: { entity: EmailEntity }) {
  return (
    <>
      {/* A scheduled draft's badge is its send time, in the timestamp slot. */}
      <Show when={props.entity.isDraft && !props.entity.scheduledSendTime}>
        <DraftBadge />
      </Show>
      <span class="truncate min-w-0">
        <Entity.EmailParticipants entity={props.entity} />
      </span>
    </>
  );
}

function EmailSnippet(props: {
  entity: EmailEntity;
  showHitSnippet: boolean;
  chars: number;
}) {
  return (
    <Show
      when={props.showHitSnippet && getSnippetHit(props.entity)}
      fallback={props.entity.snippet}
    >
      {(hit) => <HitSnippet content={hit().content} chars={props.chars} />}
    </Show>
  );
}

export function EmailNarrowBody(props: {
  entity: EmailEntity;
  chars: number;
  showHitSnippet: boolean;
  setContainerRef: (el: HTMLElement) => void;
  previewLeading?: JSX.Element;
  /** The subject's weight, when the row style sets one; the preview keeps its own. */
  subjectClass?: string;
}) {
  // PRIVATE-HOOK: email_translation:narrow-row
  const translation = useEmailRowTranslation(() => props.entity);

  return (
    <Entity.Slot
      placement="body"
      class={cn('flex flex-col pb-2 min-h-[2lh] pr-4', props.subjectClass)}
    >
      <Show
        when={
          translation.isTranslated() &&
          translation.rowTranslation()?.translatedName
        }
        fallback={<Entity.Title entity={props.entity} />}
      >
        <span class="font-medium truncate">
          {translation.rowTranslation()!.translatedName}
        </span>
      </Show>
      <span class="flex min-w-0 items-center gap-1.5">
        {props.previewLeading}
        <span
          ref={props.setContainerRef}
          class="min-w-0 flex-1 truncate font-medium text-ink/50"
        >
          <Show
            when={
              translation.isTranslated() &&
              translation.rowTranslation()?.translatedSnippet
            }
            fallback={
              <EmailSnippet
                entity={props.entity}
                showHitSnippet={props.showHitSnippet}
                chars={props.chars}
              />
            }
          >
            <span>{translation.rowTranslation()!.translatedSnippet}</span>
          </Show>
        </span>
      </span>
    </Entity.Slot>
  );
}

/** The narrow email row's one-line preview. */
export function EmailNarrowSnippet(props: {
  entity: EmailEntity;
  chars: number;
  showHitSnippet: boolean;
  setContainerRef: (el: HTMLElement) => void;
  previewLeading?: JSX.Element;
}) {
  return (
    <Entity.Slot
      placement="body"
      class="ph-no-capture flex min-w-0 items-center gap-1.5 pr-3 pb-2.5"
    >
      {props.previewLeading}
      <span
        ref={props.setContainerRef}
        class="min-w-0 flex-1 truncate text-ink/50"
      >
        <EmailSnippet
          entity={props.entity}
          showHitSnippet={props.showHitSnippet}
          chars={props.chars}
        />
      </span>
    </Entity.Slot>
  );
}

// [FORK-FEATURE]: Support custom tagsSlot on the left side of the email row.
// When in single-column (full width) list mode, tags appear between sender and subject.
// When in double-column/preview mode, tags are kept on the right in WideLayout.
export function EmailWideContent(props: {
  entity: EmailEntity;
  chars: number;
  showHitSnippet: boolean;
  setContainerRef: (el: HTMLElement) => void;
  tagsSlot?: JSX.Element;
  /** The sender's and subject's weight, when the row style sets one. */
  textClass?: string;
}) {
  // PRIVATE-HOOK: email_translation:wide-row
  const translation = useEmailRowTranslation(() => props.entity, {
    autoTranslate: true,
  });

  return (
    <>
      <span class="w-(--title-width) shrink-0 flex items-center gap-2">
        <span
          class={cn(
            'truncate max-w-32 flex gap-2 items-center',
            props.textClass
          )}
        >
          <EmailIdentity entity={props.entity} />
        </span>
        <EmailInboxChip entity={props.entity} class="ml-auto" />
      </span>
      {/* [FORK-FEATURE]: Left-side tags slot (between sender column and title) */}
      <AwaitingReplyTag entity={props.entity} />
      {props.tagsSlot}
      <span class={cn('truncate', props.textClass)}>
        <Show
          when={
            translation.isTranslated() &&
            translation.rowTranslation()?.translatedName
          }
          fallback={<Entity.Title entity={props.entity} />}
        >
          <span>{translation.rowTranslation()!.translatedName}</span>
        </Show>
      </span>
      <span
        ref={props.setContainerRef}
        class="text-ink/50 font-medium truncate flex-1"
      >
        <Show
          when={
            translation.isTranslated() &&
            translation.rowTranslation()?.translatedSnippet
          }
          fallback={
            <EmailSnippet
              entity={props.entity}
              showHitSnippet={props.showHitSnippet}
              chars={props.chars}
            />
          }
        >
          <span>{translation.rowTranslation()!.translatedSnippet}</span>
        </Show>
      </span>
    </>
  );
}
