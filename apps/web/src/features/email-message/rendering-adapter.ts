import { ENABLE_PROXY_EMAIL_IMAGES } from '@core/constant/featureFlags';
import {
  EMAIL_SERVICE_EMBEDDED_HOSTS,
  SERVER_HOSTS,
} from '@core/constant/servers';
import { interceptMailtoLinks } from '@core/util/interceptMailtoLinks';
import type { EmailRenderingContextValue } from './context/email-rendering-context';
import { readReceiptPixelPrefixes } from './core/read-receipt';
import { fetchImagesViaPlatform, resolveCidImages } from './image-adapter';
// PRIVATE-HOOK: inline_cid_images:repair-import
import { attachCidRepairFallback, preserveOriginalCidAttributes } from '@macro/inline-cid-images';
import { createEmailTheme } from './theme';

function proxyEmailImageUrl(url: string): string {
  // PRIVATE-HOOK: self_host_media:bypass-proxy
  if (isSelfHostedStaticFileUrl(url)) return url;
  return `${SERVER_HOSTS['image-proxy-service']}/proxy?url=${encodeURIComponent(url)}`;
}

function isSelfHostedStaticFileUrl(url: string): boolean {
  if (typeof globalThis.location?.origin !== 'string') return false;
  try {
    const staticFile = new URL(
      SERVER_HOSTS['static-file'],
      globalThis.location.origin
    );
    const candidate = new URL(url);
    return (
      staticFile.origin === globalThis.location.origin &&
      candidate.origin === staticFile.origin &&
      candidate.pathname.startsWith('/static-file/file/')
    );
  } catch {
    return false;
  }
}

export function createEmailRenderingContext(): EmailRenderingContextValue {
  const theme = createEmailTheme();
  return {
    theme,
    images: {
      remote: 'allow',
      proxyUrl: ENABLE_PROXY_EMAIL_IMAGES ? proxyEmailImageUrl : undefined,
    },
    readReceiptPixels: readReceiptPixelPrefixes(EMAIL_SERVICE_EMBEDDED_HOSTS),
    prepareLinks: interceptMailtoLinks,
    async resolveImages(root, attachments, lifetime) {
      const blobUrls: string[] = [];
      const isDisposed = () => lifetime.signal.aborted;
      lifetime.onDispose(() => {
        for (const url of blobUrls) URL.revokeObjectURL(url);
      });
      if (isDisposed()) return;
      // PRIVATE-HOOK: inline_cid_images:repair-preserve
      preserveOriginalCidAttributes(root);
      resolveCidImages(root, attachments);
      // PRIVATE-HOOK: inline_cid_images:repair-call
      attachCidRepairFallback(root, root.host instanceof HTMLElement ? root.host.dataset.messageId : undefined, attachments, blobUrls, isDisposed);
      if (isDisposed()) return;
      await fetchImagesViaPlatform(root, blobUrls, isDisposed);
    },
  };
}
