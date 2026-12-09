import { describe, expect, it } from 'bun:test';
import { analyzeEmailImageSource } from './analyzer';

describe('analyzeEmailImageSource', () => {
  it('identifies CID embedded image with attachment data', () => {
    const result = analyzeEmailImageSource({
      imageUrl: 'https://sfs.macro.com/files/sfs-123/image.png',
      shownUrl: 'blob:https://app.macro.com/abc-123',
      context: {
        body_html_sanitized:
          '<p>Hello <img src="cid:img-001@macro.local" alt="photo" /></p>',
        attachments: [
          {
            content_id: '<img-001@macro.local>',
            sfs_id: 'sfs-123',
            size_bytes: 20480,
            reference_url: 'https://sfs.macro.com/files/sfs-123/image.png',
          },
        ],
      },
    });

    expect(result).toEqual({
      kind: 'cid',
      tone: 'success',
      originalRef: 'cid:img-001@macro.local',
      embeddedInOriginalMail: true,
      currentLoadSource: 'blob:https://app.macro.com/abc-123',
      sfsBackupUrl: 'https://sfs.macro.com/files/sfs-123/image.png',
      dependsOnMacroServer: false,
    });
  });

  it('identifies CID image when attachment data is missing', () => {
    const result = analyzeEmailImageSource({
      imageUrl: 'cid:missing-cid@macro.local',
      shownUrl: 'cid:missing-cid@macro.local',
      context: {
        body_html_sanitized: '<img src="cid:missing-cid@macro.local" />',
        attachments: [],
      },
    });

    expect(result).toEqual({
      kind: 'cid',
      tone: 'success',
      originalRef: 'cid:missing-cid@macro.local',
      embeddedInOriginalMail: false,
      currentLoadSource: 'cid:missing-cid@macro.local',
      sfsBackupUrl: null,
      dependsOnMacroServer: false,
    });
  });

  it('identifies SFS external link image', () => {
    const sfsUrl = 'https://sfs.macro.com/sfs/file-999/banner.png';
    const result = analyzeEmailImageSource({
      imageUrl: sfsUrl,
      shownUrl: sfsUrl,
      context: {
        body_html_sanitized: `<p><img src="${sfsUrl}" /></p>`,
        attachments: [],
      },
    });

    expect(result).toEqual({
      kind: 'sfs',
      tone: 'warning',
      originalRef: sfsUrl,
      embeddedInOriginalMail: false,
      currentLoadSource: sfsUrl,
      sfsBackupUrl: sfsUrl,
      dependsOnMacroServer: true,
    });
  });

  it('identifies third-party external image and unwraps proxy URL', () => {
    const externalUrl = 'https://cdn.example.com/assets/logo.png?v=2';
    const proxyUrl = `https://app.macro.com/api/image-proxy?url=${encodeURIComponent(externalUrl)}`;
    const result = analyzeEmailImageSource({
      imageUrl: proxyUrl,
      shownUrl: proxyUrl,
      context: {
        body_html_sanitized:
          '<img src="https://cdn.example.com/assets/logo.png?v=2" />',
        attachments: [],
      },
    });

    expect(result).toEqual({
      kind: 'external',
      tone: 'neutral',
      originalRef: externalUrl,
      embeddedInOriginalMail: false,
      currentLoadSource: proxyUrl,
      sfsBackupUrl: null,
      dependsOnMacroServer: false,
    });
  });

  it('returns unknown when context is missing', () => {
    const result = analyzeEmailImageSource({
      imageUrl: 'https://cdn.example.com/photo.jpg',
      shownUrl: 'https://cdn.example.com/photo.jpg',
      context: null,
    });

    expect(result).toEqual({
      kind: 'unknown',
      tone: 'neutral',
      originalRef: 'https://cdn.example.com/photo.jpg',
      embeddedInOriginalMail: null,
      currentLoadSource: 'https://cdn.example.com/photo.jpg',
      sfsBackupUrl: null,
      dependsOnMacroServer: null,
    });
  });

  it('detects self-hosted /static-file/file/<uuid> links without sfs_id in attachments', () => {
    const sfsUrl =
      'https://mail.selfhost.example/static-file/file/01930000-0000-7000-8000-000000000099';
    const result = analyzeEmailImageSource({
      imageUrl: sfsUrl,
      shownUrl: sfsUrl,
      context: {
        body_html_sanitized: `<img src="${sfsUrl}" />`,
        attachments: [],
      },
    });

    expect(result).toEqual({
      kind: 'sfs',
      tone: 'warning',
      originalRef: sfsUrl,
      embeddedInOriginalMail: false,
      currentLoadSource: sfsUrl,
      sfsBackupUrl: sfsUrl,
      dependsOnMacroServer: true,
    });
  });

  it('identifies CID image when body_macro uses SFS URL and synced attachment has sfs-<uuid>@macro.inline without reference_url', () => {
    const sfsUrl =
      'https://app.example.com/static-file/file/a17a45a0-0802-4a1a-bbf7-4a90796cfa97';
    const result = analyzeEmailImageSource({
      imageUrl: sfsUrl,
      shownUrl: sfsUrl,
      context: {
        body_html_sanitized:
          '<div><img src="cid:sfs-a17a45a0-0802-4a1a-bbf7-4a90796cfa97@macro.inline"></div>',
        attachments: [
          {
            content_id: '<sfs-a17a45a0-0802-4a1a-bbf7-4a90796cfa97@macro.inline>',
            size_bytes: 49774,
            reference_url: null,
            sfs_id: null,
          },
        ],
      },
    });

    expect(result).toEqual({
      kind: 'cid',
      tone: 'success',
      originalRef: 'cid:sfs-a17a45a0-0802-4a1a-bbf7-4a90796cfa97@macro.inline',
      embeddedInOriginalMail: true,
      currentLoadSource: sfsUrl,
      sfsBackupUrl: sfsUrl,
      dependsOnMacroServer: false,
    });
  });

  it('returns unknown when image cannot be matched against email MIME data', () => {
    const result = analyzeEmailImageSource({
      imageUrl: 'https://unmatched.example.com/other.png',
      shownUrl: 'https://unmatched.example.com/other.png',
      context: {
        body_html_sanitized:
          '<img src="https://cdn.example.com/different.png" />',
        attachments: [],
      },
    });

    expect(result).toEqual({
      kind: 'unknown',
      tone: 'neutral',
      originalRef: 'https://unmatched.example.com/other.png',
      embeddedInOriginalMail: null,
      currentLoadSource: 'https://unmatched.example.com/other.png',
      sfsBackupUrl: null,
      dependsOnMacroServer: null,
    });
  });
});
