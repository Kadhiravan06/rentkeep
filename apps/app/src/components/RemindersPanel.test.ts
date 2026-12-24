import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import RemindersPanel from './RemindersPanel.svelte';
import { makeEntry, makeReminder } from '../lib/test-fixtures';
import { datetimeLocalToMs, formatTimestamp, msToDatetimeLocal } from '../lib/time';
import type { ReminderView } from '../lib/types';

afterEach(() => {
  cleanup();
});

const entries = [makeEntry({ id: 'entry-1', seq: 1, title: 'Leaking tap' })];
const DUE_MS = new Date(2026, 11, 24, 9, 5).getTime();
const DUE_LOCAL = '2026-12-24T09:05';

function baseProps() {
  return {
    reminders: [] as ReminderView[],
    entries,
    readOnly: false,
    oncreate: vi.fn().mockResolvedValue(undefined),
    onupdate: vi.fn().mockResolvedValue(undefined),
    oncomplete: vi.fn().mockResolvedValue(undefined),
    ondelete: vi.fn().mockResolvedValue(undefined),
  };
}

describe('RemindersPanel', () => {
  it('renders reminder details and completion state', () => {
    render(RemindersPanel, {
      props: {
        ...baseProps(),
        reminders: [
          makeReminder({
            id: 'r1',
            title: 'Call landlord',
            dueAt: DUE_MS,
            entryId: 'entry-1234567890',
          }),
          makeReminder({
            id: 'r2',
            title: 'Done thing',
            dueAt: DUE_MS + 120_000,
            completedAt: DUE_MS + 180_000,
          }),
        ],
      },
    });
    expect(screen.getByText('Call landlord')).toBeTruthy();
    expect(screen.getByText(`Due ${formatTimestamp(DUE_MS)}`)).toBeTruthy();
    expect(screen.getByText(/entry-12/)).toBeTruthy();
    expect(screen.getByText('Done thing')).toBeTruthy();
    expect(
      screen.getByText(`Completed ${formatTimestamp(DUE_MS + 180_000)}`),
    ).toBeTruthy();
    const rows = screen.getAllByRole('listitem');
    expect(within(rows[0]).getByRole('button', { name: 'Complete' })).toBeTruthy();
    expect(within(rows[1]).queryByRole('button', { name: 'Complete' })).toBeNull();
  });

  it('validates title and due time before creating', async () => {
    const props = baseProps();
    render(RemindersPanel, { props });
    await fireEvent.click(screen.getByRole('button', { name: 'Add reminder' }));
    expect(await screen.findByText(/Title is required/)).toBeTruthy();
    expect(props.oncreate).not.toHaveBeenCalled();

    const title = screen.getByLabelText('Title') as HTMLInputElement;
    await fireEvent.input(title, { target: { value: 'Call landlord' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add reminder' }));
    expect(await screen.findByText(/Due at is required/i)).toBeTruthy();
    expect(props.oncreate).not.toHaveBeenCalled();
  });

  it('creates a reminder without a linked entry', async () => {
    const props = baseProps();
    render(RemindersPanel, { props });
    const title = screen.getByLabelText('Title') as HTMLInputElement;
    await fireEvent.input(title, { target: { value: '  Call landlord  ' } });
    const due = screen.getByLabelText('Due at') as HTMLInputElement;
    await fireEvent.input(due, { target: { value: DUE_LOCAL } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add reminder' }));
    await waitFor(() => {
      expect(props.oncreate).toHaveBeenCalledWith(
        'Call landlord',
        datetimeLocalToMs(DUE_LOCAL),
        null,
      );
    });
    await waitFor(() => {
      expect(title.value).toBe('');
      expect(due.value).toBe('');
    });
  });

  it('creates a reminder linked to an entry', async () => {
    const props = baseProps();
    render(RemindersPanel, { props });
    const title = screen.getByLabelText('Title') as HTMLInputElement;
    await fireEvent.input(title, { target: { value: 'Send photos' } });
    const due = screen.getByLabelText('Due at') as HTMLInputElement;
    await fireEvent.input(due, { target: { value: DUE_LOCAL } });
    const link = screen.getByLabelText('Link to entry') as HTMLSelectElement;
    await fireEvent.change(link, { target: { value: 'entry-1' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add reminder' }));
    await waitFor(() => {
      expect(props.oncreate).toHaveBeenCalledWith(
        'Send photos',
        DUE_MS,
        'entry-1',
      );
    });
  });

  it('edits a reminder and supports cancelling the edit', async () => {
    const props = baseProps();
    props.reminders = [
      makeReminder({
        id: 'r1',
        title: 'Call landlord',
        dueAt: DUE_MS,
        entryId: 'entry-1',
      }),
    ];
    render(RemindersPanel, { props });
    await fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
    const title = screen.getByLabelText('Title') as HTMLInputElement;
    const due = screen.getByLabelText('Due at') as HTMLInputElement;
    const link = screen.getByLabelText('Link to entry') as HTMLSelectElement;
    expect(title.value).toBe('Call landlord');
    expect(due.value).toBe(msToDatetimeLocal(DUE_MS));
    expect(link.value).toBe('entry-1');
    expect(screen.queryByRole('button', { name: 'Add reminder' })).toBeNull();

    await fireEvent.input(title, { target: { value: 'Call landlord again' } });
    const newDue = '2026-12-25T10:30';
    await fireEvent.input(due, { target: { value: newDue } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save changes' }));
    await waitFor(() => {
      expect(props.onupdate).toHaveBeenCalledWith(
        'r1',
        'Call landlord again',
        datetimeLocalToMs(newDue),
        'entry-1',
      );
    });
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Add reminder' })).toBeTruthy();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
    const cancelTitle = screen.getByLabelText('Title') as HTMLInputElement;
    await fireEvent.input(cancelTitle, { target: { value: 'Changed again' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel edit' }));
    expect(screen.getByRole('button', { name: 'Add reminder' })).toBeTruthy();
    expect((screen.getByLabelText('Title') as HTMLInputElement).value).toBe('');
    expect(props.onupdate).toHaveBeenCalledTimes(1);
  });

  it('completes and deletes reminders from their rows', async () => {
    const props = baseProps();
    props.reminders = [
      makeReminder({ id: 'r1', title: 'Call landlord', dueAt: DUE_MS }),
    ];
    render(RemindersPanel, { props });
    const row = screen.getByRole('listitem');
    await fireEvent.click(within(row).getByRole('button', { name: 'Complete' }));
    await waitFor(() => {
      expect(props.oncomplete).toHaveBeenCalledWith('r1');
    });
    await fireEvent.click(within(row).getByRole('button', { name: 'Delete' }));
    await waitFor(() => {
      expect(props.ondelete).toHaveBeenCalledWith('r1');
    });
  });

  it('disables mutation controls and explains read-only mode', () => {
    render(RemindersPanel, {
      props: {
        ...baseProps(),
        readOnly: true,
        reminders: [
          makeReminder({ id: 'r1', title: 'Call landlord', dueAt: DUE_MS }),
        ],
      },
    });
    expect(
      screen.getByText('Verification failed: reminders are read-only.'),
    ).toBeTruthy();
    const title = screen.getByLabelText('Title') as HTMLInputElement;
    const due = screen.getByLabelText('Due at') as HTMLInputElement;
    const link = screen.getByLabelText('Link to entry') as HTMLSelectElement;
    const add = screen.getByRole('button', { name: 'Add reminder' }) as HTMLButtonElement;
    const complete = screen.getByRole('button', { name: 'Complete' }) as HTMLButtonElement;
    const edit = screen.getByRole('button', { name: 'Edit' }) as HTMLButtonElement;
    const del = screen.getByRole('button', { name: 'Delete' }) as HTMLButtonElement;
    for (const control of [title, due, link, add, complete, edit, del]) {
      expect(control.disabled).toBe(true);
    }
  });

  it('shows callback rejection errors and keeps form state', async () => {
    const props = baseProps();
    props.oncreate = vi.fn().mockRejectedValue(new Error('cannot create reminder'));
    render(RemindersPanel, { props });
    const title = screen.getByLabelText('Title') as HTMLInputElement;
    await fireEvent.input(title, { target: { value: 'Call landlord' } });
    const due = screen.getByLabelText('Due at') as HTMLInputElement;
    await fireEvent.input(due, { target: { value: DUE_LOCAL } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add reminder' }));
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('cannot create reminder');
    expect(title.value).toBe('Call landlord');
  });
});
