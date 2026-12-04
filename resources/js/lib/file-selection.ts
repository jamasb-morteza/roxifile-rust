export type ItemKind = 'file' | 'directory';
export type Item = { kind: ItemKind; id: string };
export const MAX_SELECTION = 100;
export const itemKey = (item: Item) => item.kind + ':' + item.id;

export function selectItems(
    keys: readonly string[],
    selected: ReadonlySet<string>,
    anchor: string | null,
    key: string,
    toggle: boolean,
    range: boolean,
): Set<string> {
    if (!keys.includes(key)) return new Set(selected);
    const start = anchor === null ? -1 : keys.indexOf(anchor);
    const end = keys.indexOf(key);
    if (range && start >= 0) {
        const next = new Set(toggle ? selected : []);
        for (const k of keys.slice(Math.min(start, end), Math.max(start, end) + 1)) {
            if (next.size >= MAX_SELECTION) break;
            next.add(k);
        }
        return next;
    }
    const next = new Set(toggle ? selected : []);
    if (toggle && next.has(key)) next.delete(key);
    else if (next.size < MAX_SELECTION) next.add(key);
    return next;
}
export function allLoaded(keys: readonly string[]): Set<string> {
    return new Set(keys.slice(0, MAX_SELECTION));
}
export function selectedItems<T extends Item>(entries: readonly T[], selected: ReadonlySet<string>): T[] {
    return entries.filter((entry) => selected.has(itemKey(entry)));
}
export function allowedDrop(items: readonly Item[], destination: string | null, current: string | null): boolean {
    return (
        items.length > 0 &&
        items.length <= MAX_SELECTION &&
        destination !== current &&
        !items.some((item) => item.kind === 'directory' && item.id === destination)
    );
}
