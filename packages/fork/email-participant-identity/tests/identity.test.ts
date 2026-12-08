import { describe, expect, it } from 'vitest';
import { configuredComposeInboxId } from '../identity/default-compose-sender';
import {
  buildSentDisplay,
  buildThreadDisplay,
  extractOutboundRecipients,
  needOutboundRecipients,
  resolveAvatarWithPriority,
  resolveContactAvatar,
  resolveParticipantIdentities,
  resolveSelfEmails,
  resolveTooltipPhotoUrl,
} from '../index';

const self = resolveSelfEmails([
  { email_address: 'user@gmail.com' },
  { email_address: ' SALES@gmail.com ' },
]);

describe('email participant identity', () => {
  it('limits a configured compose sender to available inboxes', () => {
    const inboxes = [{ id: 'work', email_address: 'work@example.com' }];
    expect(
      configuredComposeInboxId(inboxes, {
        DEFAULT_COMPOSE_SENDER: ' WORK@example.com ',
      })
    ).toBe('work');
    expect(
      configuredComposeInboxId(inboxes, {
        DEFAULT_COMPOSE_SENDER: 'unavailable@example.com',
      })
    ).toBeUndefined();
    expect(configuredComposeInboxId(inboxes, {})).toBeUndefined();
  });
  it('collapses every linked inbox into one me identity and leaves external names distinct', () => {
    expect(
      resolveParticipantIdentities(
        [
          { email: 'USER@gmail.com', name: 'Kevin' },
          { email: 'sales@gmail.com', name: 'Sales' },
          { email: 'a@example.com', name: 'Alex' },
          { email: 'b@example.com', name: 'Alex' },
        ],
        self
      ).map(({ label }) => label)
    ).toEqual(['me', 'Alex', 'Alex']);
  });

  it('excludes delegated inboxes from self identity', () => {
    const selfWithDelegated = resolveSelfEmails([
      { email_address: 'user@gmail.com' },
      { email_address: 'support@company.com', is_delegated: true },
      { email_address: 'sales@company.com', isDelegated: true },
    ]);
    expect(Array.from(selfWithDelegated)).toEqual(['user@gmail.com']);
  });

  it('deduplicates external participants by normalized email, not display name', () => {
    expect(
      resolveParticipantIdentities(
        [
          { email: ' A@example.com ', name: 'Alex' },
          { email: 'a@EXAMPLE.com', name: 'Different header name' },
          { email: 'b@example.com', name: 'Alex' },
        ],
        self
      ).map(({ email }) => email)
    ).toEqual([' A@example.com ', 'b@example.com']);
  });

  it('shows Sent recipients without me or an arrow', () => {
    expect(
      buildSentDisplay(
        [
          { email: 'user@gmail.com' },
          { email: 'a@example.com', name: 'Danielle' },
        ],
        self
      ).map(({ label }) => label)
    ).toEqual(['Danielle']);
  });

  it('falls back to self in Sent view if no external recipients exist', () => {
    expect(
      buildSentDisplay([{ email: 'user@gmail.com' }], self).map(
        ({ label }) => label
      )
    ).toEqual(['me']);
  });

  it('detects when outbound thread needs recipient resolution and extracts external recipients', () => {
    expect(needOutboundRecipients([{ email: 'user@gmail.com' }], self)).toBe(
      true
    );
    expect(
      needOutboundRecipients(
        [{ email: 'user@gmail.com' }, { email: 'customer@example.com' }],
        self
      )
    ).toBe(false);

    const messages = [
      {
        to: [
          { email: 'customer@example.com', name: 'Customer Name' },
          { email: 'user@gmail.com' },
        ],
        cc: [{ email: 'partner@example.com' }],
      },
    ];
    const extracted = extractOutboundRecipients(messages, self);
    expect(extracted).toEqual([
      {
        email: 'customer@example.com',
        name: 'Customer Name',
        photoUrl: undefined,
      },
      {
        email: 'partner@example.com',
        name: undefined,
        photoUrl: undefined,
      },
    ]);
  });

  it('uses the last non-draft message for direction and separator', () => {
    // Single received message
    expect(
      buildThreadDisplay({
        participants: [{ email: 'a@example.com', name: 'Danielle' }],
        selfEmailSet: self,
        viewMode: 'inbox',
        messages: [
          {
            from: { email: 'a@example.com', name: 'Danielle' },
            to: [{ email: 'user@gmail.com' }],
            sentAt: '1',
          },
        ],
      })
    ).toMatchObject({
      direction: 'Danielle → me',
      separator: 'arrow',
    });

    // Bidirectional conversation where Danielle replied last: "Danielle, me"
    expect(
      buildThreadDisplay({
        participants: [{ email: 'a@example.com', name: 'Danielle' }],
        selfEmailSet: self,
        viewMode: 'inbox',
        messages: [
          {
            from: { email: 'user@gmail.com' },
            to: [{ email: 'a@example.com', name: 'Danielle' }],
            sentAt: '1',
          },
          {
            from: { email: 'a@example.com', name: 'Danielle' },
            to: [{ email: 'user@gmail.com' }],
            sentAt: '2',
          },
          {
            from: { email: 'user@gmail.com' },
            to: [{ email: 'a@example.com', name: 'Danielle' }],
            isDraft: true,
            sentAt: '3',
          },
        ],
      })
    ).toMatchObject({
      direction: 'Danielle, me',
      separator: 'comma',
    });

    // Bidirectional conversation where self replied last: "me → Danielle"
    expect(
      buildThreadDisplay({
        participants: [{ email: 'a@example.com', name: 'Danielle' }],
        selfEmailSet: self,
        viewMode: 'inbox',
        messages: [
          {
            from: { email: 'a@example.com', name: 'Danielle' },
            to: [{ email: 'user@gmail.com' }],
            sentAt: '1',
          },
          {
            from: { email: 'user@gmail.com' },
            to: [{ email: 'a@example.com', name: 'Danielle' }],
            sentAt: '2',
          },
        ],
      })
    ).toMatchObject({
      direction: 'me → Danielle',
      separator: 'arrow',
    });
  });
});

describe('contact avatar policy', () => {
  it('prefers primary, falls back to other, and allows initials fallback', () => {
    const contacts = [
      { email: 'a@example.com', source: 'primary' as const },
      { email: 'a@example.com', source: 'other' as const, photoUrl: 'other' },
    ];
    expect(resolveContactAvatar('a@example.com', contacts)).toBe('other');
    expect(
      resolveContactAvatar('missing@example.com', contacts)
    ).toBeUndefined();
  });

  it('resolves tooltip photo URL with multiple property name fallbacks', () => {
    expect(resolveTooltipPhotoUrl('https://direct.png')).toBe(
      'https://direct.png'
    );
    expect(
      resolveTooltipPhotoUrl(undefined, { photo_url: 'https://photo_url.png' })
    ).toBe('https://photo_url.png');
    expect(
      resolveTooltipPhotoUrl(undefined, { photoUrl: 'https://photoUrl.png' })
    ).toBe('https://photoUrl.png');
    expect(
      resolveTooltipPhotoUrl(undefined, {
        sfs_photo_url: 'https://sfs_photo_url.png',
      })
    ).toBe('https://sfs_photo_url.png');
    expect(
      resolveTooltipPhotoUrl(undefined, {
        sfsPhotoUrl: 'https://sfsPhotoUrl.png',
      })
    ).toBe('https://sfsPhotoUrl.png');
    expect(resolveTooltipPhotoUrl(undefined, null)).toBeUndefined();
  });

  it('resolves avatar priority with fallback to Macro profile picture', () => {
    expect(
      resolveAvatarWithPriority('https://gmail.png', 'https://macro.png')
    ).toBe('https://gmail.png');
    expect(resolveAvatarWithPriority(undefined, 'https://macro.png')).toBe(
      'https://macro.png'
    );
    expect(resolveAvatarWithPriority(undefined, undefined)).toBeUndefined();
  });

  it('preserves resolved photoUrl across all four backend fallback cases into thread display', () => {
    const display = buildThreadDisplay({
      participants: [
        {
          email: 'orig-only@example.com',
          name: 'Orig Only',
          photoUrl: 'https://lh3.googleusercontent.com/orig',
        },
        {
          email: 'sfs-only@example.com',
          name: 'Sfs Only',
          photoUrl: 'https://sfs.example.com/sfs.jpg',
        },
        {
          email: 'both@example.com',
          name: 'Both',
          photoUrl: 'https://sfs.example.com/both-sfs.jpg',
        },
        {
          email: 'none@example.com',
          name: 'None',
          photoUrl: undefined,
        },
      ],
      selfEmailSet: self,
      viewMode: 'inbox',
    });

    expect(
      display.participants.map((p) => ({
        email: p.email,
        photoUrl: p.photoUrl,
      }))
    ).toEqual([
      {
        email: 'orig-only@example.com',
        photoUrl: 'https://lh3.googleusercontent.com/orig',
      },
      {
        email: 'sfs-only@example.com',
        photoUrl: 'https://sfs.example.com/sfs.jpg',
      },
      {
        email: 'both@example.com',
        photoUrl: 'https://sfs.example.com/both-sfs.jpg',
      },
      {
        email: 'none@example.com',
        photoUrl: undefined,
      },
    ]);
  });
});
