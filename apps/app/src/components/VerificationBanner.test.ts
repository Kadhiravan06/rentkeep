import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import VerificationBanner from './VerificationBanner.svelte';
import { makeVerification } from '../lib/test-fixtures';

afterEach(() => {
  cleanup();
});

describe('VerificationBanner', () => {
  it('shows passed counts when verification is ok', () => {
    render(VerificationBanner, {
      props: {
        verification: makeVerification({ ok: true, entriesChecked: 3, mediaChecked: 2 }),
        onrecheck: vi.fn(),
      },
    });
    expect(screen.getByText(/Verification passed: 3 entries, 2 media checked/i)).toBeTruthy();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('shows vault-level wording for a chain-head failure at seq 0', () => {
    render(VerificationBanner, {
      props: {
        verification: makeVerification({
          ok: false,
          failureSeq: 0,
          failureReason: 'chain head does not match the last entry',
        }),
        onrecheck: vi.fn(),
      },
    });
    const alert = screen.getByRole('alert');
    expect(alert.textContent).toContain(
      'Verification failed: chain head does not match the last entry.',
    );
    expect(alert.textContent).not.toContain('entry 0');
  });

  it('shows a failure alert with read-only wording and no dismiss', async () => {
    const onrecheck = vi.fn();
    render(VerificationBanner, {
      props: {
        verification: makeVerification({
          ok: false,
          failureSeq: 2,
          failureReason: 'entry hash does not match payload',
        }),
        onrecheck,
      },
    });
    const alert = screen.getByRole('alert');
    expect(alert.textContent).toContain('Verification failed at entry 2');
    expect(alert.textContent).toContain('entry hash does not match payload');
    expect(alert.textContent).toContain(
      'The vault is now read-only: adding entries, changing rooms or reminders, and export are blocked.',
    );
    expect(alert.textContent).toContain('Viewing and search still work.');
    expect(screen.queryByRole('button', { name: /dismiss/i })).toBeNull();
    expect(screen.queryByRole('button', { name: /close/i })).toBeNull();
    const button = screen.getByRole('button', { name: /re-verify/i });
    expect(alert.contains(button)).toBe(true);
    await fireEvent.click(button);
    expect(onrecheck).toHaveBeenCalledTimes(1);
  });
});
