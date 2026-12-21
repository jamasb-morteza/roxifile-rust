export const EMPTY_SELECT_VALUE = '__ROXI_EMPTY__';

export function encodeSelectValue(value: string): string {
    return value === '' ? EMPTY_SELECT_VALUE : value;
}

export function decodeSelectValue(value: string | null | undefined): string {
    if (value == null || value === EMPTY_SELECT_VALUE) return '';
    return value;
}
