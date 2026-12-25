import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn(), save: vi.fn() }));

import { open } from '@tauri-apps/plugin-dialog';
import { pickExportDirectory } from './dialogs';

const mockOpen = vi.mocked(open);

describe('dialog wrappers', () => {
  beforeEach(() => {
    vi.resetAllMocks();
  });

  it('picks an export directory', async () => {
    mockOpen.mockResolvedValue('/tmp/exports');
    await expect(pickExportDirectory()).resolves.toBe('/tmp/exports');
    expect(mockOpen).toHaveBeenCalledWith({
      title: 'Choose export folder',
      directory: true,
      multiple: false,
    });
  });

  it('returns null when export directory selection is cancelled or unexpected', async () => {
    mockOpen.mockResolvedValue(null);
    await expect(pickExportDirectory()).resolves.toBeNull();
    mockOpen.mockResolvedValue(['/tmp/exports'] as never);
    await expect(pickExportDirectory()).resolves.toBeNull();
  });
});
