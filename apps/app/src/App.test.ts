import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';

describe('App shell', () => {
  it('shows the product name and required wording', () => {
    render(App);
    expect(screen.getByRole('heading', { name: /tenant-evidence/i })).toBeTruthy();
    expect(screen.getByText(/tamper-evident evidence record/i)).toBeTruthy();
    expect(screen.getByText(/not legal advice/i)).toBeTruthy();
  });
});
