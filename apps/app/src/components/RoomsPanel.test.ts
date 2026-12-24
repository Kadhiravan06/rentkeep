import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import RoomsPanel from './RoomsPanel.svelte';
import { makeRoom } from '../lib/test-fixtures';

afterEach(() => {
  cleanup();
});

describe('RoomsPanel', () => {
  it('renders room names and an empty state', () => {
    const { unmount } = render(RoomsPanel, {
      props: {
        rooms: [makeRoom({ id: 'r1', name: 'Kitchen' }), makeRoom({ id: 'r2', name: 'Bathroom' })],
        readOnly: false,
        onadd: vi.fn(),
        onrename: vi.fn(),
        ondelete: vi.fn(),
      },
    });
    expect(screen.getByText('Kitchen')).toBeTruthy();
    expect(screen.getByText('Bathroom')).toBeTruthy();
    unmount();

    render(RoomsPanel, {
      props: {
        rooms: [],
        readOnly: false,
        onadd: vi.fn(),
        onrename: vi.fn(),
        ondelete: vi.fn(),
      },
    });
    expect(screen.getByText('No rooms yet.')).toBeTruthy();
  });

  it('adds a trimmed room name and clears the input', async () => {
    const onadd = vi.fn().mockResolvedValue(undefined);
    render(RoomsPanel, {
      props: { rooms: [], readOnly: false, onadd, onrename: vi.fn(), ondelete: vi.fn() },
    });
    const input = screen.getByLabelText('New room name') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: '  Kitchen  ' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add room' }));
    await waitFor(() => {
      expect(onadd).toHaveBeenCalledWith('Kitchen');
    });
    expect(input.value).toBe('');
  });

  it('ignores blank add submissions', async () => {
    const onadd = vi.fn();
    render(RoomsPanel, {
      props: { rooms: [], readOnly: false, onadd, onrename: vi.fn(), ondelete: vi.fn() },
    });
    const input = screen.getByLabelText('New room name') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: '   ' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add room' }));
    expect(onadd).not.toHaveBeenCalled();
  });

  it('disables all mutation controls when read-only', () => {
    render(RoomsPanel, {
      props: {
        rooms: [makeRoom({ id: 'r1', name: 'Kitchen' })],
        readOnly: true,
        onadd: vi.fn(),
        onrename: vi.fn(),
        ondelete: vi.fn(),
      },
    });
    const add = screen.getByRole('button', { name: 'Add room' }) as HTMLButtonElement;
    const rename = screen.getByRole('button', { name: 'Rename' }) as HTMLButtonElement;
    const del = screen.getByRole('button', { name: 'Delete' }) as HTMLButtonElement;
    for (const button of [add, rename, del]) {
      expect(button.disabled).toBe(true);
      expect(button.title).toBe('Verification failed');
    }
  });

  it('renames a room and supports cancelling', async () => {
    const onrename = vi.fn().mockResolvedValue(undefined);
    render(RoomsPanel, {
      props: {
        rooms: [makeRoom({ id: 'r1', name: 'Kitchen' })],
        readOnly: false,
        onadd: vi.fn(),
        onrename,
        ondelete: vi.fn(),
      },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Rename' }));
    const input = screen.getByLabelText('Rename room') as HTMLInputElement;
    expect(input.value).toBe('Kitchen');
    await fireEvent.input(input, { target: { value: 'Kitchenette' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(onrename).toHaveBeenCalledWith('r1', 'Kitchenette');
    });
    await waitFor(() => {
      expect(screen.queryByLabelText('Rename room')).toBeNull();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Rename' }));
    const cancelInput = screen.getByLabelText('Rename room') as HTMLInputElement;
    await fireEvent.input(cancelInput, { target: { value: 'Other' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByLabelText('Rename room')).toBeNull();
    expect(onrename).toHaveBeenCalledTimes(1);
  });

  it('deletes a room from its row', async () => {
    const ondelete = vi.fn().mockResolvedValue(undefined);
    render(RoomsPanel, {
      props: {
        rooms: [makeRoom({ id: 'r1', name: 'Kitchen' })],
        readOnly: false,
        onadd: vi.fn(),
        onrename: vi.fn(),
        ondelete,
      },
    });
    const row = screen.getByRole('listitem');
    await fireEvent.click(within(row).getByRole('button', { name: 'Delete' }));
    await waitFor(() => {
      expect(ondelete).toHaveBeenCalledWith('r1');
    });
  });

  it('shows callback rejection errors and keeps the add form value', async () => {
    const onadd = vi.fn().mockRejectedValue(new Error('cannot add room'));
    render(RoomsPanel, {
      props: { rooms: [], readOnly: false, onadd, onrename: vi.fn(), ondelete: vi.fn() },
    });
    const input = screen.getByLabelText('New room name') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: 'Hall' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add room' }));
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('cannot add room');
    expect(input.value).toBe('Hall');
  });
});
