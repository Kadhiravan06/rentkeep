import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import Timeline from './Timeline.svelte';
import { makeEntry, makeRoom } from '../lib/test-fixtures';

afterEach(() => {
  cleanup();
});

const rooms = [makeRoom({ id: 'room-kitchen', name: 'Kitchen' })];
const entries = [
  makeEntry({
    seq: 1,
    id: 'e1',
    kind: 'condition',
    title: 'Leaking tap',
    body: 'Kitchen sink drips',
    room: 'Kitchen',
    roomId: 'room-kitchen',
    media: [],
  }),
  makeEntry({
    seq: 2,
    id: 'e2',
    kind: 'repair_request',
    title: 'Radiator cold',
    body: 'Bedroom heater noisy',
    room: null,
    roomId: null,
    media: [],
  }),
];

describe('Timeline', () => {
  it('renders entries with kind labels, room text and photo counts', () => {
    render(Timeline, {
      props: {
        entries,
        rooms,
        readOnly: false,
        onselect: vi.fn(),
        onadd: vi.fn(),
      },
    });
    const list = within(screen.getByRole('list'));
    expect(list.getByText('Leaking tap')).toBeTruthy();
    expect(list.getByText('Condition')).toBeTruthy();
    expect(list.getByText('Repair request')).toBeTruthy();
    expect(list.getByText('Kitchen')).toBeTruthy();
    expect(list.getByText('No room')).toBeTruthy();
    expect(list.getByText(/#1/)).toBeTruthy();
    expect(list.getAllByText(/0 photos/i).length).toBe(2);
  });

  it('filters by room, kind and text', async () => {
    render(Timeline, {
      props: {
        entries,
        rooms,
        readOnly: false,
        onselect: vi.fn(),
        onadd: vi.fn(),
      },
    });
    const roomSelect = screen.getByLabelText('Room') as HTMLSelectElement;
    await fireEvent.change(roomSelect, { target: { value: 'room-kitchen' } });
    expect(screen.getByText('Leaking tap')).toBeTruthy();
    expect(screen.queryByText('Radiator cold')).toBeNull();
    await fireEvent.change(roomSelect, { target: { value: '' } });

    const kindSelect = screen.getByLabelText('Kind') as HTMLSelectElement;
    await fireEvent.change(kindSelect, { target: { value: 'repair_request' } });
    expect(screen.queryByText('Leaking tap')).toBeNull();
    expect(screen.getByText('Radiator cold')).toBeTruthy();
    await fireEvent.change(kindSelect, { target: { value: '' } });

    const textInput = screen.getByLabelText('Filter timeline') as HTMLInputElement;
    await fireEvent.input(textInput, { target: { value: 'tap' } });
    expect(screen.getByText('Leaking tap')).toBeTruthy();
    expect(screen.queryByText('Radiator cold')).toBeNull();

    await fireEvent.input(textInput, { target: { value: 'zzz' } });
    expect(screen.getByText('No entries match.')).toBeTruthy();
  });

  it('calls onselect with the clicked entry', async () => {
    const onselect = vi.fn();
    render(Timeline, {
      props: {
        entries,
        rooms,
        readOnly: false,
        onselect,
        onadd: vi.fn(),
      },
    });
    await fireEvent.click(screen.getByRole('button', { name: /Leaking tap/ }));
    expect(onselect).toHaveBeenCalledTimes(1);
    expect(onselect.mock.calls[0][0].id).toBe('e1');
  });

  it('disables Add entry when read-only', async () => {
    const onadd = vi.fn();
    render(Timeline, {
      props: {
        entries,
        rooms,
        readOnly: true,
        onselect: vi.fn(),
        onadd,
      },
    });
    const add = screen.getByRole('button', { name: 'Add entry' }) as HTMLButtonElement;
    expect(add.disabled).toBe(true);
    expect(add.title).toBe('Verification failed');
    await fireEvent.click(add);
    expect(onadd).not.toHaveBeenCalled();
  });

  it('enables Add entry when writable', async () => {
    const onadd = vi.fn();
    render(Timeline, {
      props: {
        entries: [],
        rooms: [],
        readOnly: false,
        onselect: vi.fn(),
        onadd,
      },
    });
    const add = screen.getByRole('button', { name: 'Add entry' }) as HTMLButtonElement;
    expect(add.disabled).toBe(false);
    await fireEvent.click(add);
    expect(onadd).toHaveBeenCalledTimes(1);
  });
});
