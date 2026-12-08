import type {
  EmailImageSourceAttachment,
  EmailImageSourceMessage,
} from './context';

export type EmailImageSourceKind = 'cid' | 'sfs' | 'external' | 'unknown';
export type EmailImageSourceTone = 'success' | 'warning' | 'neutral';

export interface EmailImageSourceAnalysis {
  kind: EmailImageSourceKind;
  tone: EmailImageSourceTone;
  originalRef: string | null;
  embeddedInOriginalMail: boolean | null;
  currentLoadSource: string | null;
  sfsBackupUrl: string | null;
  dependsOnMacroServer: boolean | null;
}

export interface AnalyzeEmailImageSourceInput {
  imageUrl?: string | null;
  shownUrl?: string | null;
  context?: EmailImageSourceMessage | null;
}

function decodeHtmlEntities(value: string): string {
  return value
    .replace(/&amp;/gi, '&')
    .replace(/&quot;/gi, '"')
    .replace(/&#39;/gi, "'")
    .replace(/&lt;/gi, '<')
    .replace(/&gt;/gi, '>');
}

export function normalizeContentId(value: string): string {
  return value
    .trim()
    .replace(/^cid:/i, '')
    .replace(/^<+/, '')
    .replace(/>+$/, '')
    .trim();
}

export function unwrapImageProxyUrl(rawUrl: string): string {
  const trimmed = rawUrl.trim();
  if (!trimmed) return '';
  try {
    const parsed = new URL(trimmed, 'https://placeholder.local');
    const pathLower = parsed.pathname.toLowerCase();
    const looksLikeProxy =
      pathLower.includes('proxy') ||
      pathLower.includes('image-proxy') ||
      pathLower.includes('img-proxy');
    const targetParam =
      parsed.searchParams.get('url') ?? parsed.searchParams.get('src');
    if (
      targetParam &&
      (looksLikeProxy || /^https?:\/\//i.test(targetParam.trim()))
    ) {
      return targetParam.trim();
    }
  } catch {
    // Ignore malformed URLs and return original string
  }
  return trimmed;
}

function normalizeUrlForCompare(rawUrl: string): string {
  const unwrapped = unwrapImageProxyUrl(rawUrl);
  if (!unwrapped) return '';
  try {
    const parsed = new URL(unwrapped);
    parsed.hash = '';
    return parsed.toString();
  } catch {
    return unwrapped.trim();
  }
}

function stripQueryAndHash(rawUrl: string): string {
  const unwrapped = unwrapImageProxyUrl(rawUrl);
  if (!unwrapped) return '';
  try {
    const parsed = new URL(unwrapped);
    parsed.search = '';
    parsed.hash = '';
    return parsed.toString();
  } catch {
    return unwrapped.split(/[?#]/)[0]?.trim() ?? '';
  }
}

function extractImgSrcsFromHtml(html: string | null | undefined): string[] {
  if (!html) return [];
  const results: string[] = [];
  const imgTagRegex = /<img\b[^>]*>/gi;
  const srcAttrRegex =
    /\bsrc\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+))/i;

  for (const tagMatch of html.matchAll(imgTagRegex)) {
    const srcMatch = tagMatch[0].match(srcAttrRegex);
    const rawSrc = srcMatch?.[1] ?? srcMatch?.[2] ?? srcMatch?.[3];
    if (rawSrc) {
      const decoded = decodeHtmlEntities(rawSrc.trim());
      if (decoded) {
        results.push(decoded);
      }
    }
  }
  return results;
}

function isSfsUrl(rawUrl: string): boolean {
  const unwrapped = unwrapImageProxyUrl(rawUrl);
  if (!unwrapped) return false;
  try {
    const parsed = new URL(unwrapped, 'https://placeholder.local');
    const host = parsed.hostname.toLowerCase();
    const path = parsed.pathname.toLowerCase();
    return (
      host.startsWith('sfs.') ||
      host.includes('.sfs.') ||
      host.includes('static-file') ||
      path.includes('/sfs/') ||
      path.includes('/static-file/file/') ||
      path.includes('/static-files/') ||
      /^\/file\/[0-9a-f-]{32,36}$/i.test(path) ||
      parsed.searchParams.has('sfs_id')
    );
  } catch {
    const lower = unwrapped.toLowerCase();
    return (
      lower.includes('/sfs/') ||
      lower.includes('/static-file/file/') ||
      lower.includes('/static-files/')
    );
  }
}

function urlMatchesTarget(candidate: string, target: string): boolean {
  if (!candidate || !target) return false;
  if (candidate === target) return true;
  const normCandidate = normalizeUrlForCompare(candidate);
  const normTarget = normalizeUrlForCompare(target);
  if (normCandidate && normTarget && normCandidate === normTarget) return true;
  const baseCandidate = stripQueryAndHash(candidate);
  const baseTarget = stripQueryAndHash(target);
  return Boolean(baseCandidate && baseTarget && baseCandidate === baseTarget);
}

function extractSfsUuidFromContentId(contentId: string): string | null {
  const clean = normalizeContentId(contentId).toLowerCase();
  const match = clean.match(
    /^sfs-([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})@macro\.inline$/
  );
  return match?.[1] ?? null;
}

function findMatchingAttachmentByUrl(
  attachments: EmailImageSourceAttachment[],
  candidates: string[]
): EmailImageSourceAttachment | undefined {
  for (const attachment of attachments) {
    if (attachment.reference_url) {
      for (const candidate of candidates) {
        if (urlMatchesTarget(attachment.reference_url, candidate)) {
          return attachment;
        }
      }
    }
    if (attachment.sfs_id) {
      const sfsId = attachment.sfs_id.trim();
      if (sfsId) {
        for (const candidate of candidates) {
          const unwrapped = unwrapImageProxyUrl(candidate);
          if (unwrapped.includes(sfsId)) {
            return attachment;
          }
        }
      }
    }
    if (attachment.content_id) {
      const sfsUuid = extractSfsUuidFromContentId(attachment.content_id);
      if (sfsUuid) {
        for (const candidate of candidates) {
          const unwrapped = unwrapImageProxyUrl(candidate).toLowerCase();
          if (isSfsUrl(unwrapped) && unwrapped.includes(sfsUuid)) {
            return attachment;
          }
        }
      }
    }
  }
  return undefined;
}

function attachmentHasImageData(
  attachment: EmailImageSourceAttachment | undefined
): boolean {
  if (!attachment) return false;
  if (typeof attachment.size_bytes === 'number') {
    return attachment.size_bytes > 0;
  }
  return Boolean(attachment.sfs_id || attachment.reference_url);
}

function getSfsBackupUrl(
  attachment: EmailImageSourceAttachment | undefined
): string | null {
  if (!attachment) return null;
  if (attachment.reference_url?.trim()) {
    return attachment.reference_url.trim();
  }
  return null;
}

export function analyzeEmailImageSource(
  input: AnalyzeEmailImageSourceInput
): EmailImageSourceAnalysis {
  const rawImageUrl = input.imageUrl?.trim() || '';
  const rawShownUrl = input.shownUrl?.trim() || '';
  const currentLoadSource = rawShownUrl || rawImageUrl || null;
  const unwrappedImageUrl = rawImageUrl
    ? unwrapImageProxyUrl(rawImageUrl)
    : rawShownUrl
      ? unwrapImageProxyUrl(rawShownUrl)
      : '';

  const context = input.context;
  if (!context || !currentLoadSource) {
    return {
      kind: 'unknown',
      tone: 'neutral',
      originalRef: unwrappedImageUrl || null,
      embeddedInOriginalMail: null,
      currentLoadSource,
      sfsBackupUrl: null,
      dependsOnMacroServer: null,
    };
  }

  const attachments = context.attachments ?? [];
  const htmlImgSrcs = [
    ...extractImgSrcsFromHtml(context.body_html_sanitized),
    ...extractImgSrcsFromHtml(context.body_replyless),
  ];

  const cidSrcSet = new Set(
    htmlImgSrcs
      .filter((src) => /^cid:/i.test(src))
      .map((src) => normalizeContentId(src).toLowerCase())
      .filter(Boolean)
  );

  // 1. Direct cid: URL
  if (/^cid:/i.test(unwrappedImageUrl)) {
    const cleanCid = normalizeContentId(unwrappedImageUrl);
    const matchedAttachment = attachments.find(
      (att) =>
        att.content_id &&
        normalizeContentId(att.content_id).toLowerCase() ===
          cleanCid.toLowerCase()
    );
    return {
      kind: 'cid',
      tone: 'success',
      originalRef: `cid:${cleanCid}`,
      embeddedInOriginalMail: attachmentHasImageData(matchedAttachment),
      currentLoadSource,
      sfsBackupUrl: getSfsBackupUrl(matchedAttachment),
      dependsOnMacroServer: false,
    };
  }

  // 2. Match via attachments (content_id / sfs_id / reference_url)
  const urlCandidates = [rawImageUrl, unwrappedImageUrl, rawShownUrl].filter(
    Boolean
  );
  const matchedAttachment = findMatchingAttachmentByUrl(
    attachments,
    urlCandidates
  );

  if (matchedAttachment?.content_id) {
    const cleanCid = normalizeContentId(matchedAttachment.content_id);
    if (cleanCid && cidSrcSet.has(cleanCid.toLowerCase())) {
      const fallbackSfsUrl = isSfsUrl(unwrappedImageUrl)
        ? unwrappedImageUrl
        : null;
      return {
        kind: 'cid',
        tone: 'success',
        originalRef: `cid:${cleanCid}`,
        embeddedInOriginalMail: attachmentHasImageData(matchedAttachment),
        currentLoadSource,
        sfsBackupUrl: getSfsBackupUrl(matchedAttachment) ?? fallbackSfsUrl,
        dependsOnMacroServer: false,
      };
    }
  }

  // 3. Match against actual <img src="..."> in sanitized email MIME HTML
  const matchedHtmlSrc = htmlImgSrcs.find((src) => {
    if (/^cid:/i.test(src)) return false;
    return urlCandidates.some((candidate) => urlMatchesTarget(src, candidate));
  });

  if (matchedHtmlSrc) {
    const unwrappedHtmlSrc = unwrapImageProxyUrl(matchedHtmlSrc);
    if (isSfsUrl(unwrappedHtmlSrc) || matchedAttachment?.sfs_id) {
      return {
        kind: 'sfs',
        tone: 'warning',
        originalRef: unwrappedHtmlSrc,
        embeddedInOriginalMail: false,
        currentLoadSource,
        sfsBackupUrl: getSfsBackupUrl(matchedAttachment) ?? unwrappedHtmlSrc,
        dependsOnMacroServer: true,
      };
    }

    if (/^https?:\/\//i.test(unwrappedHtmlSrc)) {
      return {
        kind: 'external',
        tone: 'neutral',
        originalRef: unwrappedHtmlSrc,
        embeddedInOriginalMail: false,
        currentLoadSource,
        sfsBackupUrl: null,
        dependsOnMacroServer: false,
      };
    }
  }

  // 4. Matched an attachment without a cid: reference in HTML (pure SFS attachment reference)
  if (matchedAttachment && (matchedAttachment.sfs_id || isSfsUrl(unwrappedImageUrl))) {
    const refUrl = getSfsBackupUrl(matchedAttachment) ?? unwrappedImageUrl;
    return {
      kind: 'sfs',
      tone: 'warning',
      originalRef: refUrl || null,
      embeddedInOriginalMail: false,
      currentLoadSource,
      sfsBackupUrl: refUrl || null,
      dependsOnMacroServer: true,
    };
  }

  // 5. Cannot confirm from actual email MIME data -> unknown
  return {
    kind: 'unknown',
    tone: 'neutral',
    originalRef: unwrappedImageUrl || null,
    embeddedInOriginalMail: null,
    currentLoadSource,
    sfsBackupUrl: null,
    dependsOnMacroServer: null,
  };
}
