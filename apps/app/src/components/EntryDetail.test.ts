import { cleanup, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../lib/api', () => ({ getMedia: vi.fn() }));

import { getMedia } from '../lib/api';
import EntryDetail from './EntryDetail.svelte';
import { makeEntry, makeMedia } from '../lib/test-fixtures';
import { formatTimestamp } from '../lib/time';

const mockGetMedia = vi.mocked(getMedia);

beforeEach(() => {
  vi.resetAllMocks();
});

afterEach(() => {
  cleanup();
});

describe('EntryDetail', () => {
  it('shows entry fields, hashes, timestamps and supersedes', () => {
    render(EntryDetail, {
      props: {
        entry: makeEntry({
          seq: 3,
          kind: 'repair_request',
          title: 'Leaking tap',
          body: 'Tap drips badly',
          room: 'Kitchen',
          occurredAt: 1_700_000_000_000,
          recordedAt: 1_700_000_100_000,
          supersedesId: 'entry-prior',
          prevHash: 'ab'.repeat(32),
          entryHash: 'cd'.repeat(32),
          media: [],
        }),
        onclose: vi.fn(),
      },
    });
    expect(screen.getByText('Leaking tap')).toBeTruthy();
    expect(screen.getByText('Tap drips badly')).toBeTruthy();
    expect(screen.getByText('Repair request')).toBeTruthy();
    expect(screen.getByText(/Kitchen/)).toBeTruthy();
    expect(screen.getByText(formatTimestamp(1_700_000_000_000))).toBeTruthy();
    expect(screen.getByText(formatTimestamp(1_700_000_100_000))).toBeTruthy();
    expect(screen.getByText(/entry-prior/)).toBeTruthy();
    expect(screen.getByText('ab'.repeat(32))).toBeTruthy();
    expect(screen.getByText('cd'.repeat(32))).toBeTruthy();
    expect(screen.getByText(/Previous hash/i)).toBeTruthy();
    expect(screen.getByText(/Entry hash/i)).toBeTruthy();
  });

  it('loads and renders photos with metadata', async () => {
    const sha = '11'.repeat(32);
    const dataUrl = 'data:image/jpeg;base64,AAAA';
    mockGetMedia.mockResolvedValue({
      sha256: sha,
      mime: 'image/jpeg',
      byteLen: 7,
      dataUrl,
    });
    render(EntryDetail, {
      props: {
        entry: makeEntry({
          media: [makeMedia({ sha256: sha, byteLen: 7, exifCapturedAt: 1_700_000_000_000 })],
        }),
        onclose: vi.fn(),
      },
    });
    const img = (await screen.findByRole('img', {
      name: 'photo.jpg',
    })) as HTMLImageElement;
    expect(img.getAttribute('src')).toBe(dataUrl);
    expect(screen.getByText(sha)).toBeTruthy();
    expect(screen.getByText(/7 B/)).toBeTruthy();
    expect(screen.getByText(/EXIF/i)).toBeTruthy();
    expect(mockGetMedia).toHaveBeenCalledWith(sha);
  });

  it('shows a per-photo error when loading fails', async () => {
    mockGetMedia.mockRejectedValue(new Error('media missing'));
    render(EntryDetail, {
      props: {
        entry: makeEntry({ media: [makeMedia({ filename: 'broken.png' })] }),
        onclose: vi.fn(),
      },
    });
    const error = await screen.findByText(/Photo failed to load: media missing/);
    expect(error).toBeTruthy();
    expect(screen.getByText('broken.png')).toBeTruthy();
  });

  it('reloads photos when the entry changes', async () => {
    mockGetMedia.mockResolvedValue({
      sha256: '22'.repeat(32),
      mime: 'image/png',
      byteLen: 3,
      dataUrl: 'data:image/png;base64,BBB',
    });
    const { rerender } = render(EntryDetail, {
      props: {
        entry: makeEntry({
          id: 'e1',
          title: 'First',
          media: [makeMedia({ sha256: '11'.repeat(32), filename: 'one.jpg' })],
        }),
        onclose: vi.fn(),
      },
    });
    await screen.findByRole('img', { name: 'one.jpg' });
    expect(mockGetMedia).toHaveBeenCalledWith('11'.repeat(32));

    await rerender({
      entry: makeEntry({
        id: 'e2',
        title: 'Second',
        media: [makeMedia({ sha256: '22'.repeat(32), filename: 'two.png' })],
        prevHash: 'ef'.repeat(32),
      }),
    });
    await waitFor(() => {
      expect(mockGetMedia).toHaveBeenCalledWith('22'.repeat(32));
    });
    expect(await screen.findByRole('img', { name: 'two.png' })).toBeTruthy();
    expect(screen.getByText('Second')).toBeTruthy();
  });

  it('calls onclose when Close is clicked', async () => {
    const onclose = vi.fn();
    render(EntryDetail, {
      props: { entry: makeEntry(), onclose },
    });
    const button = screen.getByRole('button', { name: /close/i });
    await button.click();
    expect(onclose).toHaveBeenCalledTimes(1);
  });
});
