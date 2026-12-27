import type { VaultContext } from '@/lib/roxif001-crypto';

type Listener = () => void;

/**
 * Unlocked vault keys live only in this tab's memory (non-extractable CryptoKey) and are
 * scoped to owner + connection so account switches can never reuse another account's key.
 */
const keys = new Map<string, CryptoKey>();
const listeners = new Set<Listener>();

function scope(context: VaultContext): string {
    return `${context.scope ?? 'connection'}:${context.userId}:${context.connectionId}`;
}

function notify() {
    for (const listener of listeners) listener();
}

export function rememberVaultKey(context: VaultContext, key: CryptoKey): void {
    keys.set(scope(context), key);
    notify();
}

export function getVaultKey(context: VaultContext): CryptoKey | null {
    return keys.get(scope(context)) ?? null;
}

export function lockVault(context: VaultContext): void {
    keys.delete(scope(context));
    notify();
}

export function lockAllVaults(): void {
    keys.clear();
    notify();
}

export function subscribeVaultLock(listener: Listener): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
}
