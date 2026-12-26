import type { PlatformInfo } from './types';

export const DESKTOP_PLATFORM: PlatformInfo = {
  platform: 'desktop',
  mobile: false,
  liveVaultPath: null,
  liveVaultExists: false,
};

/** Default before the backend platform report arrives; desktop behavior is unchanged. */
export function initialPlatformInfo(): PlatformInfo {
  return DESKTOP_PLATFORM;
}
