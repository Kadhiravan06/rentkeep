import { open, save } from '@tauri-apps/plugin-dialog';

const VAULT_FILTER = {
  name: 'tenant-evidence vault',
  extensions: ['sqlite3', 'db'],
};

export async function pickVaultToOpen(): Promise<string | null> {
  const selected = await open({
    multiple: false,
    directory: false,
    filters: [VAULT_FILTER],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function pickVaultToCreate(): Promise<string | null> {
  const selected = await save({
    title: 'Create vault',
    defaultPath: 'vault.sqlite3',
    filters: [VAULT_FILTER],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function pickMediaPaths(): Promise<string[]> {
  const selected = await open({
    multiple: true,
    directory: false,
    filters: [
      {
        name: 'photos',
        extensions: ['jpg', 'jpeg', 'png', 'webp'],
      },
    ],
  });
  if (Array.isArray(selected)) {
    return selected;
  }
  return typeof selected === 'string' ? [selected] : [];
}

export async function pickExportDirectory(): Promise<string | null> {
  const selected = await open({
    title: 'Choose export folder',
    directory: true,
    multiple: false,
  });
  return typeof selected === 'string' ? selected : null;
}
