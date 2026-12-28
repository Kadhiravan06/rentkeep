import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../lib/dialogs', () => ({ pickMediaPaths: vi.fn() }));
vi.mock('../lib/api', () => ({
  inspectMedia: vi.fn(),
  pickMediaSource: vi.fn(),
  discardIncomingFile: vi.fn(),
}));

import { discardIncomingFile, inspectMedia, pickMediaSource } from '../lib/api';
import { pickMediaPaths } from '../lib/dialogs';
import AddEntryForm from './AddEntryForm.svelte';
import { makeEntry, makeRoom } from '../lib/test-fixtures';
import { datetimeLocalToMs, msToDatetimeLocal } from '../lib/time';
import type { MediaDraft } from '../lib/types';

const mockPick = vi.mocked(pickMediaPaths);
const mockPickSource = vi.mocked(pickMediaSource);
const mockInspect = vi.mocked(inspectMedia);
const mockDiscard = vi.mocked(discardIncomingFile);

const rooms = [makeRoom({ id: 'room-1', name: 'Kitchen' })];
const entries = [makeEntry({ id: 'entry-prior', seq: 1, title: 'Move-in' })];
const EXIF_MS = 1_798_103_130_000;

function draft(overrides: Partial<MediaDraft> = {}): MediaDraft {
  return {
    path: '/tmp/p.jpg',
    filename: 'p.jpg',
    mime: 'image/jpeg',
    byteLen: 7,
    exifCapturedAt: null,
    previewDataUrl: 'data:image/jpeg;base64,AAA',
    ...overrides,
  };
}

beforeEach(() => {
  vi.resetAllMocks();
  mockDiscard.mockResolvedValue(undefined);
});

afterEach(() => {
  cleanup();
});

describe('AddEntryForm', () => {
  it('picks photos, prefills EXIF capture time and submits the exact input', async () => {
    mockPick.mockResolvedValue(['/tmp/p.jpg', '/tmp/q.png']);
    mockInspect.mockResolvedValue([
      draft(),
      draft({
        path: '/tmp/q.png',
        filename: 'q.png',
        mime: 'image/png',
        byteLen: 1536,
        exifCapturedAt: EXIF_MS,
        previewDataUrl: 'data:image/png;base64,BBB',
      }),
    ]);
    const onsubmit = vi.fn().mockResolvedValue(undefined);
    render(AddEntryForm, {
      props: { rooms, entries, readOnly: false, onsubmit, oncancel: vi.fn() },
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Add photos' }));
    await screen.findByText('p.jpg');
    expect(screen.getByText('q.png')).toBeTruthy();
    expect(screen.getByText(/1.5 KB/)).toBeTruthy();
    expect(screen.getByAltText('p.jpg')).toBeTruthy();
    expect(screen.getByAltText('q.png')).toBeTruthy();

    const occurredInput = screen.getByLabelText('Occurred at') as HTMLInputElement;
    expect(occurredInput.value).toBe(msToDatetimeLocal(EXIF_MS));
    expect(
      screen.getByText(
        'Capture time prefilled from photo EXIF (camera time has no timezone; treated as UTC and converted to your local time); edit if needed.',
      ),
    ).toBeTruthy();
    expect(mockPick).toHaveBeenCalledTimes(1);
    expect(mockInspect).toHaveBeenCalledWith(['/tmp/p.jpg', '/tmp/q.png']);

    const customOccurred = '2026-12-24T09:05';
    await fireEvent.input(occurredInput, { target: { value: customOccurred } });

    const kindSelect = screen.getByLabelText('Kind') as HTMLSelectElement;
    await fireEvent.change(kindSelect, { target: { value: 'repair_request' } });
    const roomSelect = screen.getByLabelText('Room') as HTMLSelectElement;
    await fireEvent.change(roomSelect, { target: { value: 'room-1' } });
    const supersedesSelect = screen.getByLabelText('Supersedes') as HTMLSelectElement;
    await fireEvent.change(supersedesSelect, { target: { value: 'entry-prior' } });
    const titleInput = screen.getByLabelText('Title') as HTMLInputElement;
    await fireEvent.input(titleInput, { target: { value: 'Fix tap' } });
    const bodyInput = screen.getByLabelText('Body') as HTMLTextAreaElement;
    await fireEvent.input(bodyInput, { target: { value: 'Kitchen sink' } });

    await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
    await waitFor(() => {
      expect(onsubmit).toHaveBeenCalledTimes(1);
    });
    expect(onsubmit.mock.calls[0][0]).toEqual({
      kind: 'repair_request',
      roomId: 'room-1',
      title: 'Fix tap',
      body: 'Kitchen sink',
      occurredAt: datetimeLocalToMs(customOccurred),
      supersedesId: 'entry-prior',
      mediaPaths: ['/tmp/p.jpg', '/tmp/q.png'],
    });
  });

  it('deduplicates photo paths and guards overlapping picker requests', async () => {
    mockPick.mockResolvedValue(['/tmp/p.jpg']);
    mockInspect.mockResolvedValue([draft()]);
    const props = {
      rooms: [],
      entries: [],
      readOnly: false,
      onsubmit: vi.fn(),
      oncancel: vi.fn(),
    };
    render(AddEntryForm, { props });
    const addPhotos = screen.getByRole('button', { name: 'Add photos' });
    await fireEvent.click(addPhotos);
    await screen.findByText('p.jpg');
    await fireEvent.click(addPhotos);
    await waitFor(() => {
      expect(mockInspect).toHaveBeenCalledTimes(2);
    });
    expect(screen.getAllByText('p.jpg')).toHaveLength(1);
    await fireEvent.click(screen.getByRole('button', { name: 'Remove p.jpg' }));
    expect(screen.queryByText('p.jpg')).toBeNull();

    let resolvePick!: (paths: string[]) => void;
    mockPick.mockReturnValueOnce(
      new Promise<string[]>((resolve) => {
        resolvePick = resolve;
      }),
    );
    await fireEvent.click(addPhotos);
    expect(mockPick).toHaveBeenCalledTimes(3);
    expect((addPhotos as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(addPhotos);
    expect(mockPick).toHaveBeenCalledTimes(3);
    resolvePick([]);
    await waitFor(() => {
      expect((addPhotos as HTMLButtonElement).disabled).toBe(false);
    });
  });

  it('lets the user remove a selected photo', async () => {
    mockPick.mockResolvedValue(['/tmp/p.jpg']);
    mockInspect.mockResolvedValue([draft()]);
    render(AddEntryForm, {
      props: {
        rooms: [],
        entries: [],
        readOnly: false,
        onsubmit: vi.fn(),
        oncancel: vi.fn(),
      },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Add photos' }));
    await screen.findByText('p.jpg');
    await fireEvent.click(screen.getByRole('button', { name: 'Remove p.jpg' }));
    expect(screen.queryByText('p.jpg')).toBeNull();
  });

  it('disables Add photos and Save entry when read-only', () => {
    render(AddEntryForm, {
      props: {
        rooms,
        entries,
        readOnly: true,
        onsubmit: vi.fn(),
        oncancel: vi.fn(),
      },
    });
    const addPhotos = screen.getByRole('button', {
      name: 'Add photos',
    }) as HTMLButtonElement;
    const save = screen.getByRole('button', { name: 'Save entry' }) as HTMLButtonElement;
    expect(addPhotos.disabled).toBe(true);
    expect(save.disabled).toBe(true);
  });

  it('blocks submit when title is blank', async () => {
    const onsubmit = vi.fn();
    render(AddEntryForm, {
      props: {
        rooms: [],
        entries: [],
        readOnly: false,
        onsubmit,
        oncancel: vi.fn(),
      },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
    expect(await screen.findByText(/Title is required/)).toBeTruthy();
    expect(onsubmit).not.toHaveBeenCalled();
  });

  it('blocks submit when occurred at is invalid', async () => {
    const onsubmit = vi.fn();
    render(AddEntryForm, {
      props: {
        rooms: [],
        entries: [],
        readOnly: false,
        onsubmit,
        oncancel: vi.fn(),
      },
    });
    const titleInput = screen.getByLabelText('Title') as HTMLInputElement;
    await fireEvent.input(titleInput, { target: { value: 'Valid title' } });
    const occurredInput = screen.getByLabelText('Occurred at') as HTMLInputElement;
    occurredInput.type = 'text';
    await fireEvent.input(occurredInput, {
      target: { value: '2026-02-31T10:00' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
    expect(await screen.findByText(/Occurred at is not a valid date/i)).toBeTruthy();
    expect(onsubmit).not.toHaveBeenCalled();
  });

  it('shows an error when photo inspection rejects', async () => {
    mockPick.mockResolvedValue(['/tmp/bad.jpg']);
    mockInspect.mockRejectedValue(new Error('unsupported media type'));
    render(AddEntryForm, {
      props: {
        rooms: [],
        entries: [],
        readOnly: false,
        onsubmit: vi.fn(),
        oncancel: vi.fn(),
      },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Add photos' }));
    expect(await screen.findByText(/unsupported media type/)).toBeTruthy();
  });

  it('shows the rejection from onsubmit and allows retry', async () => {
    const onsubmit = vi
      .fn()
      .mockRejectedValueOnce(new Error('vault is read-only'))
      .mockResolvedValueOnce(undefined);
    render(AddEntryForm, {
      props: {
        rooms: [],
        entries: [],
        readOnly: false,
        onsubmit,
        oncancel: vi.fn(),
      },
    });
    const titleInput = screen.getByLabelText('Title') as HTMLInputElement;
    await fireEvent.input(titleInput, { target: { value: 'Retry me' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
    expect(await screen.findByText('vault is read-only')).toBeTruthy();
    const save = screen.getByRole('button', {
      name: 'Save entry',
    }) as HTMLButtonElement;
    expect(save.disabled).toBe(false);
    await fireEvent.click(save);
    await waitFor(() => {
      expect(onsubmit).toHaveBeenCalledTimes(2);
    });
  });

  it('calls oncancel when Cancel is clicked', async () => {
    const oncancel = vi.fn();
    render(AddEntryForm, {
      props: {
        rooms: [],
        entries: [],
        readOnly: false,
        onsubmit: vi.fn(),
        oncancel,
      },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(oncancel).toHaveBeenCalledTimes(1);
  });

  it('mobile shows Take photo and Add photos using pickMediaSource', async () => {
    mockPickSource
      .mockResolvedValueOnce(['/cache/incoming/1/camera-1.jpg'])
      .mockResolvedValueOnce(['/cache/incoming/2/gallery.png']);
    mockInspect
      .mockResolvedValueOnce([
        draft({
          path: '/cache/incoming/1/camera-1.jpg',
          filename: 'camera-1.jpg',
          exifCapturedAt: EXIF_MS,
        }),
      ])
      .mockResolvedValueOnce([
        draft({
          path: '/cache/incoming/2/gallery.png',
          filename: 'gallery.png',
          mime: 'image/png',
          previewDataUrl: 'data:image/png;base64,BBB',
        }),
      ]);
    const onsubmit = vi.fn().mockResolvedValue(undefined);
    render(AddEntryForm, {
      props: {
        rooms,
        entries,
        readOnly: false,
        mobile: true,
        onsubmit,
        oncancel: vi.fn(),
      },
    });

    expect(screen.queryByRole('button', { name: /Take photo/i })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Take photo' }));
    await screen.findByText('camera-1.jpg');
    expect(mockPickSource).toHaveBeenNthCalledWith(1, 'camera');
    expect(mockPick).not.toHaveBeenCalled();
    const occurredInput = screen.getByLabelText('Occurred at') as HTMLInputElement;
    expect(occurredInput.value).toBe(msToDatetimeLocal(EXIF_MS));

    await fireEvent.click(screen.getByRole('button', { name: 'Add photos' }));
    await screen.findByText('gallery.png');
    expect(mockPickSource).toHaveBeenNthCalledWith(2, 'gallery');
    expect(mockPick).not.toHaveBeenCalled();
    expect(mockInspect).toHaveBeenNthCalledWith(1, ['/cache/incoming/1/camera-1.jpg']);
    expect(mockInspect).toHaveBeenNthCalledWith(2, ['/cache/incoming/2/gallery.png']);

    const titleInput = screen.getByLabelText('Title') as HTMLInputElement;
    await fireEvent.input(titleInput, { target: { value: 'Mobile entry' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
    await waitFor(() => {
      expect(onsubmit).toHaveBeenCalledTimes(1);
    });
    expect(onsubmit.mock.calls[0][0].mediaPaths).toEqual([
      '/cache/incoming/1/camera-1.jpg',
      '/cache/incoming/2/gallery.png',
    ]);
  });

  it('mobile guards overlapping capture requests and disables capture when read-only', async () => {
    let resolvePick!: (paths: string[]) => void;
    mockPickSource.mockReturnValueOnce(
      new Promise<string[]>((resolve) => {
        resolvePick = resolve;
      }),
    );
    const props = {
      rooms: [],
      entries: [],
      readOnly: false,
      mobile: true,
      onsubmit: vi.fn(),
      oncancel: vi.fn(),
    };
    const { unmount } = render(AddEntryForm, { props });
    const takePhoto = screen.getByRole('button', { name: 'Take photo' }) as HTMLButtonElement;
    const addPhotos = screen.getByRole('button', { name: 'Add photos' }) as HTMLButtonElement;
    await fireEvent.click(takePhoto);
    expect(takePhoto.disabled).toBe(true);
    expect(addPhotos.disabled).toBe(true);
    await fireEvent.click(addPhotos);
    expect(mockPickSource).toHaveBeenCalledTimes(1);
    expect(mockPickSource).toHaveBeenCalledWith('camera');
    resolvePick([]);
    await waitFor(() => {
      expect(takePhoto.disabled).toBe(false);
      expect(addPhotos.disabled).toBe(false);
    });
    unmount();

    render(AddEntryForm, {
      props: { ...props, readOnly: true },
    });
    expect(
      (screen.getByRole('button', { name: 'Take photo' }) as HTMLButtonElement).disabled,
    ).toBe(true);
    expect(
      (screen.getByRole('button', { name: 'Add photos' }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });

  it('discards mobile cache drafts on remove, cancel, successful save, inspect failure and unmount', async () => {
    const paths = ['/cache/incoming/a.jpg', '/cache/incoming/b.jpg'];
    mockPickSource
      .mockResolvedValueOnce([paths[0]])
      .mockResolvedValueOnce([paths[1]])
      .mockResolvedValueOnce(['/cache/incoming/c.jpg'])
      .mockResolvedValueOnce(['/cache/incoming/d.jpg']);
    mockInspect
      .mockResolvedValueOnce([draft({ path: paths[0], filename: 'a.jpg' })])
      .mockResolvedValueOnce([draft({ path: paths[1], filename: 'b.jpg' })])
      .mockResolvedValueOnce([
        draft({ path: '/cache/incoming/c.jpg', filename: 'c.jpg' }),
      ])
      .mockRejectedValueOnce(new Error('unsupported media type'));

    const onsubmit = vi.fn().mockResolvedValue(undefined);
    const props = {
      rooms: [],
      entries: [],
      readOnly: false,
      mobile: true,
      onsubmit,
      oncancel: vi.fn(),
    };
    const view = render(AddEntryForm, { props });

    await fireEvent.click(screen.getByRole('button', { name: 'Add photos' }));
    await screen.findByText('a.jpg');
    await fireEvent.click(screen.getByRole('button', { name: 'Remove a.jpg' }));
    await waitFor(() => expect(mockDiscard).toHaveBeenCalledWith(paths[0]));

    await fireEvent.click(screen.getByRole('button', { name: 'Add photos' }));
    await screen.findByText('b.jpg');
    await fireEvent.input(screen.getByLabelText('Title'), {
      target: { value: 'Saved entry' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
    await waitFor(() => expect(onsubmit).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(mockDiscard).toHaveBeenCalledWith(paths[1]));

    await fireEvent.click(screen.getByRole('button', { name: 'Add photos' }));
    await screen.findByText('c.jpg');
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(mockDiscard).toHaveBeenCalledWith('/cache/incoming/c.jpg'));
    expect(props.oncancel).toHaveBeenCalledTimes(1);

    mockDiscard.mockClear();
    await fireEvent.click(screen.getByRole('button', { name: 'Add photos' }));
    expect(await screen.findByText(/unsupported media type/)).toBeTruthy();
    await waitFor(() => expect(mockDiscard).toHaveBeenCalledWith('/cache/incoming/d.jpg'));

    mockPickSource.mockResolvedValueOnce(['/cache/incoming/e.jpg']);
    mockInspect.mockResolvedValueOnce([
      draft({ path: '/cache/incoming/e.jpg', filename: 'e.jpg' }),
    ]);
    await fireEvent.click(screen.getByRole('button', { name: 'Add photos' }));
    await screen.findByText('e.jpg');
    mockDiscard.mockClear();
    view.unmount();
    await waitFor(() => expect(mockDiscard).toHaveBeenCalledWith('/cache/incoming/e.jpg'));
  });

  it('discards late picker results after unmount and disables Save/Cancel while picking', async () => {
    let resolvePick!: (paths: string[]) => void;
    mockPickSource.mockReturnValueOnce(
      new Promise<string[]>((resolve) => {
        resolvePick = resolve;
      }),
    );
    const onsubmit = vi.fn();
    const oncancel = vi.fn();
    const view = render(AddEntryForm, {
      props: {
        rooms: [],
        entries: [],
        readOnly: false,
        mobile: true,
        onsubmit,
        oncancel,
      },
    });
    await fireEvent.input(screen.getByLabelText('Title'), {
      target: { value: 'Title' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Add photos' }));
    const save = screen.getByRole('button', { name: 'Save entry' }) as HTMLButtonElement;
    const cancel = screen.getByRole('button', { name: 'Cancel' }) as HTMLButtonElement;
    expect(save.disabled).toBe(true);
    expect(cancel.disabled).toBe(true);
    view.unmount();
    resolvePick(['/cache/incoming/late.jpg']);
    await waitFor(() =>
      expect(mockDiscard).toHaveBeenCalledWith('/cache/incoming/late.jpg'),
    );
    expect(onsubmit).not.toHaveBeenCalled();
    expect(oncancel).not.toHaveBeenCalled();
  });

  it('enforces the 20-photo cap across separate mobile picks and discards excess picks', async () => {
    const first = Array.from({ length: 12 }, (_, i) => `/cache/incoming/a-${i}.jpg`);
    const second = Array.from({ length: 9 }, (_, i) => `/cache/incoming/b-${i}.jpg`);
    mockPickSource
      .mockResolvedValueOnce(first)
      .mockResolvedValueOnce(second);
    mockInspect
      .mockResolvedValueOnce(first.map((path) => draft({ path, filename: path })))
      .mockResolvedValueOnce(second.map((path) => draft({ path, filename: path })));
    render(AddEntryForm, {
      props: {
        rooms: [],
        entries: [],
        readOnly: false,
        mobile: true,
        onsubmit: vi.fn(),
        oncancel: vi.fn(),
      },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Add photos' }));
    await screen.findByText(first[11]);
    await fireEvent.click(screen.getByRole('button', { name: 'Add photos' }));
    expect(
      await screen.findByText('A maximum of 20 photos can be attached to one entry.'),
    ).toBeTruthy();
    expect(screen.getByText(first[11])).toBeTruthy();
    expect(screen.queryByText(second[0])).toBeNull();
    await waitFor(() => {
      for (const path of second) {
        expect(mockDiscard).toHaveBeenCalledWith(path);
      }
    });
    for (const path of first) {
      expect(mockDiscard).not.toHaveBeenCalledWith(path);
    }
  });
});
