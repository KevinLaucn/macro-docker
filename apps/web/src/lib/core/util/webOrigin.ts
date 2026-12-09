import { isTauri } from './platform';

export function getWebOrigin(): string {
  // PRIVATE-HOOK: windows_desktop:web-origin-override
  const localOrigin = import.meta.env.VITE_LOCAL_BACKEND_ORIGIN;
  if (localOrigin && localOrigin !== 'same-origin') {
    return localOrigin;
  }
  if (isTauri()) {
    return import.meta.env.MODE === 'development'
      ? 'https://dev.macro.com'
      : 'https://macro.com';
  }
  return window.location.origin;
}
