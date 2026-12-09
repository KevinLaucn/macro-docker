import { SERVER_HOSTS } from '@core/constant/servers';
import { fetchWithToken } from '@core/util/fetchWithToken';
import { isTauri } from '@core/util/platform';
import { platformFetch } from '@core/util/platformFetch';
import { normalizeContentId } from './analyzer';
import type { EmailImageSourceAttachment } from './context';

export interface RepairCidImageResponse {
  attachment_id: string;
  content_id: string | null;
  sfs_id: string;
  sfs_url: string;
}

export interface RepairCidImageParams {
  attachmentId?: string;
  contentId?: string;
}

export async function repairCidImage(
  messageId: string,
  params: RepairCidImageParams
): Promise<{ sfsId: string; sfsUrl: string; attachmentId: string }> {
  const emailHost = SERVER_HOSTS['email-service'];
  const result = await fetchWithToken<RepairCidImageResponse>(
    `${emailHost}/email/messages/${encodeURIComponent(messageId)}/cid-images/repair`,
    {
      method: 'POST',
      body: JSON.stringify({
        attachment_id: params.attachmentId ?? null,
        content_id: params.contentId ?? null,
      }),
    }
  );
  if (result.isErr()) {
    const first = result.error[0];
    throw new Error(first?.message ?? 'Failed to repair CID image');
  }
  const data = result.value;
  const sfsUrl = `${SERVER_HOSTS['static-file']}/file/${data.sfs_id}`;
  return {
    sfsId: data.sfs_id,
    sfsUrl,
    attachmentId: data.attachment_id,
  };
}

function findMatchingAttachmentId(
  cid: string,
  attachments?: EmailImageSourceAttachment[] | null
): string | undefined {
  if (!attachments?.length) return undefined;
  const target = normalizeContentId(cid).toLowerCase();
  const matched = attachments.find(
    (att) =>
      att.content_id &&
      normalizeContentId(att.content_id).toLowerCase() === target
  );
  return (matched as { db_id?: string; id?: string } | undefined)?.db_id ??
    (matched as { db_id?: string; id?: string } | undefined)?.id;
}

async function applyRepairedUrlToImage(
  img: HTMLImageElement,
  sfsUrl: string,
  blobUrls?: string[],
  isDisposed?: () => boolean
): Promise<void> {
  if (!isTauri()) {
    img.src = sfsUrl;
    return;
  }
  try {
    const response = await platformFetch(sfsUrl);
    if (isDisposed?.()) return;
    const contentType = response.headers.get('content-type') ?? '';
    if (!response.ok || !contentType.startsWith('image/')) {
      img.src = sfsUrl;
      return;
    }
    const blob = await response.blob();
    if (isDisposed?.()) return;
    const blobUrl = URL.createObjectURL(blob);
    if (isDisposed?.()) {
      URL.revokeObjectURL(blobUrl);
      return;
    }
    blobUrls?.push(blobUrl);
    img.src = blobUrl;
    img.dataset.tauriFetched = 'true';
  } catch {
    img.src = sfsUrl;
  }
}

function mountRepairButtonForBrokenCid(
  img: HTMLImageElement,
  messageId: string,
  cid: string,
  attachments?: EmailImageSourceAttachment[] | null,
  blobUrls?: string[],
  isDisposed?: () => boolean
): void {
  if (img.dataset.cidRepairMounted === 'true') return;
  const parent = img.parentElement;
  if (!parent) return;

  img.dataset.cidRepairMounted = 'true';
  const doc = img.ownerDocument;
  const button = doc.createElement('button');
  button.type = 'button';
  button.textContent = '修复图片';
  button.title = '从原邮箱重新拉取此 CID 内嵌图片';
  button.style.cssText = [
    'display: inline-flex',
    'align-items: center',
    'gap: 4px',
    'margin-left: 6px',
    'padding: 2px 8px',
    'font-size: 12px',
    'line-height: 18px',
    'border-radius: 6px',
    'border: 1px solid #d97706',
    'background: #fffbeb',
    'color: #b45309',
    'cursor: pointer',
    'vertical-align: middle',
  ].join(';');

  let repairing = false;
  button.addEventListener('click', async (event) => {
    event.preventDefault();
    event.stopPropagation();
    if (repairing) return;
    repairing = true;
    button.disabled = true;
    button.textContent = '修复中...';
    button.style.opacity = '0.7';
    try {
      const attachmentId = findMatchingAttachmentId(cid, attachments);
      const result = await repairCidImage(messageId, {
        attachmentId,
        contentId: cid,
      });
      if (isDisposed?.()) return;
      await applyRepairedUrlToImage(img, result.sfsUrl, blobUrls, isDisposed);
      img.dataset.cidResolved = 'true';
      button.remove();
    } catch {
      if (isDisposed?.()) return;
      repairing = false;
      button.disabled = false;
      button.style.opacity = '1';
      button.textContent = '修复失败，点击重试';
    }
  });

  img.insertAdjacentElement('afterend', button);
}

/**
 * Watches CID-backed images inside the email body ShadowRoot and attaches a
 * manual "修复图片" button only when an image has no SFS mapping or fails to load.
 */
export function attachCidRepairFallback(
  root: ShadowRoot,
  messageId: string | undefined,
  attachments: EmailImageSourceAttachment[] | null | undefined,
  blobUrls?: string[],
  isDisposed?: () => boolean
): void {
  if (!messageId) return;

  const images = Array.from(root.querySelectorAll('img'));
  for (const img of images) {
    if (!(img instanceof HTMLImageElement)) continue;
    const rawSrc = img.getAttribute('src') ?? '';
    const originalCid =
      img.dataset.originalCid ??
      (rawSrc.toLowerCase().startsWith('cid:')
        ? normalizeContentId(rawSrc)
        : undefined);
    if (!originalCid) continue;
    img.dataset.originalCid = originalCid;

    if (rawSrc.toLowerCase().startsWith('cid:')) {
      mountRepairButtonForBrokenCid(
        img,
        messageId,
        originalCid,
        attachments,
        blobUrls,
        isDisposed
      );
      continue;
    }

    if (img.dataset.cidErrorBound === 'true') continue;
    img.dataset.cidErrorBound = 'true';

    const onError = () => {
      if (isDisposed?.()) return;
      mountRepairButtonForBrokenCid(
        img,
        messageId,
        originalCid,
        attachments,
        blobUrls,
        isDisposed
      );
    };
    img.addEventListener('error', onError, { once: true });

    if (img.complete && img.naturalWidth === 0) {
      onError();
    }
  }
}

/** Captures original `cid:` references on `<img>` nodes before `resolveCidImages` rewrites `src`. */
export function preserveOriginalCidAttributes(root: ShadowRoot): void {
  for (const img of Array.from(root.querySelectorAll('img[src^="cid:" i]'))) {
    if (!(img instanceof HTMLImageElement)) continue;
    const rawSrc = img.getAttribute('src');
    if (!rawSrc) continue;
    const cid = normalizeContentId(rawSrc);
    if (cid) img.dataset.originalCid = cid;
  }
}
