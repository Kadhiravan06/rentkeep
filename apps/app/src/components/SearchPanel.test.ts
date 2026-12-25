import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import SearchPanel from './SearchPanel.svelte';
import { makeEntry } from '../lib/test-fixtures';

afterEach(() => {
  cleanup();
});

const entry = makeEntry({
  seq: 2,
  id: 'entry-2',
  kind: 'condition',
  title: 'Leaking tap',
  body: 'Kitchen sink drips',
  room: 'Kitchen',
  roomId: 'room-1',
});

describe('SearchPanel', () => {
  it('searches, renders results and selects an entry', async () => {
    const onsearch = vi.fn().mockResolvedValue([entry]);
    const onselect = vi.fn();
    render(SearchPanel, { props: { onsearch, onselect } });
    const input = screen.getByLabelText('Search timeline') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: 'tap' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Search' }));
    await waitFor(() => {
      expect(onsearch).toHaveBeenCalledWith('tap');
    });
    expect(await screen.findByText('Leaking tap')).toBeTruthy();
    expect(screen.getByText('Condition')).toBeTruthy();
    expect(screen.getByText(/Kitchen/)).toBeTruthy();
    expect(screen.getByText(/#2/)).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: /Leaking tap/ }));
    expect(onselect).toHaveBeenCalledTimes(1);
    expect(onselect.mock.calls[0][0].id).toBe('entry-2');
  });

  it('clears results for a blank submit without searching', async () => {
    const onsearch = vi.fn().mockResolvedValue([entry]);
    render(SearchPanel, { props: { onsearch, onselect: vi.fn() } });
    const input = screen.getByLabelText('Search timeline') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: 'tap' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Search' }));
    expect(await screen.findByText('Leaking tap')).toBeTruthy();
    onsearch.mockClear();

    await fireEvent.input(input, { target: { value: '   ' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Search' }));
    expect(onsearch).not.toHaveBeenCalled();
    expect(screen.queryByText('Leaking tap')).toBeNull();
  });

  it('shows No results after an empty search', async () => {
    const onsearch = vi.fn().mockResolvedValue([]);
    render(SearchPanel, { props: { onsearch, onselect: vi.fn() } });
    const input = screen.getByLabelText('Search timeline') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: 'zzz' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Search' }));
    expect(await screen.findByText('No results.')).toBeTruthy();
  });

  it('ignores overlapping submits until the active search resolves', async () => {
    let resolveSearch!: (entries: typeof entry[]) => void;
    const onsearch = vi.fn().mockReturnValue(
      new Promise<typeof entry[]>((resolve) => {
        resolveSearch = resolve;
      }),
    );
    render(SearchPanel, { props: { onsearch, onselect: vi.fn() } });
    const input = screen.getByLabelText('Search timeline') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: 'tap' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Search' }));
    expect(onsearch).toHaveBeenCalledTimes(1);

    await fireEvent.input(input, { target: { value: '   ' } });
    await fireEvent.submit(screen.getByRole('searchbox').closest('form')!);
    expect(onsearch).toHaveBeenCalledTimes(1);
    expect(screen.queryByText('No results.')).toBeNull();

    resolveSearch([entry]);
    expect(await screen.findByText('Leaking tap')).toBeTruthy();
  });

  it('shows an error alert when the search rejects', async () => {
    const onsearch = vi.fn().mockRejectedValue(new Error('search failed'));
    render(SearchPanel, { props: { onsearch, onselect: vi.fn() } });
    const input = screen.getByLabelText('Search timeline') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: 'tap' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Search' }));
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('search failed');
  });
});
