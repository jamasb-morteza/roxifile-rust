export type ProtectedCatalogItem = {
    id: string;
    kind?: 'file' | 'directory';
    name: string;
    original_name?: string | null;
    mime_type?: string | null;
    size_bytes?: number;
    created_at_unix?: number;
    updated_at_unix?: number;
    description?: string | null;
    tags?: string[];
    custom_metadata?: Record<string, string>;
    favorite?: boolean;
    provider?: string | null;
};

export type ProtectedRule =
    | { op: 'all' | 'any'; rules: ProtectedRule[] }
    | { op: 'text'; field: string; value: string; mode: 'exact' | 'prefix' | 'contains' }
    | { op: 'range'; field: string; min?: number; max?: number }
    | { op: 'metadata'; key: string; value: string }
    | { op: 'tag'; value: string; negate?: boolean };

export type ProtectedSearchQuery = {
    q?: string;
    mode?: 'contains' | 'exact' | 'prefix' | 'fuzzy' | 'fulltext';
    kind?: 'file' | 'directory';
    mime?: string;
    extension?: string;
    min_size?: number;
    max_size?: number;
    created_after?: number;
    created_before?: number;
    updated_after?: number;
    updated_before?: number;
    favorite?: boolean;
    description?: string;
    metadata_key?: string;
    metadata_value?: string;
    tags?: string[];
    tag_mode?: 'all' | 'any';
    exclude_tags?: string[];
    sort?: 'updated' | 'created' | 'name' | 'size' | 'id';
    direction?: 'asc' | 'desc';
    conditions?: ProtectedRule;
};

const MAX_RULE_DEPTH = 4;
const MAX_RULE_NODES = 32;
const MAX_GROUP_RULES = 8;

const SERVER_STRIPPED_KEYS = new Set([
    'q',
    'description',
    'metadata_key',
    'metadata_value',
    'tags',
    'tag_mode',
    'exclude_tags',
    'conditions',
    'extension',
    'mime',
]);

export function normalizeSearchText(value: string): string {
    return value
        .normalize('NFKC')
        .replace(/ي/g, 'ی')
        .replace(/ك/g, 'ک')
        .replace(/ة/g, 'ه')
        .trim()
        .toLowerCase()
        .replace(/\s+/g, ' ');
}

function itemExtension(item: ProtectedCatalogItem): string {
    if ((item.kind ?? 'file') !== 'file') return '';
    const dot = item.name.lastIndexOf('.');
    if (dot <= 0 || dot === item.name.length - 1) return '';
    return item.name.slice(dot + 1);
}

function normalizedItemTags(item: ProtectedCatalogItem): Set<string> {
    const out = new Set<string>();
    for (const tag of item.tags ?? []) {
        const norm = normalizeSearchText(tag);
        if (norm) out.add(norm);
    }
    const rawCsv = item.custom_metadata?.tags;
    if (typeof rawCsv === 'string') {
        for (const piece of rawCsv.split(',')) {
            const norm = normalizeSearchText(piece);
            if (norm) out.add(norm);
        }
    }
    return out;
}

function textMatch(
    candidate: string | null | undefined,
    needle: string,
    mode: 'exact' | 'prefix' | 'contains',
): boolean {
    if (!needle) return false;
    const hay = normalizeSearchText(candidate ?? '');
    if (!hay) return false;
    if (mode === 'exact') return hay === needle;
    if (mode === 'prefix') return hay.startsWith(needle);
    return hay.includes(needle);
}

function validateRuleTree(rule: ProtectedRule, depth = 1, counter = { count: 0 }): boolean {
    counter.count += 1;
    if (depth > MAX_RULE_DEPTH || counter.count > MAX_RULE_NODES) return false;
    switch (rule.op) {
        case 'all':
        case 'any':
            return (
                rule.rules.length > 0 &&
                rule.rules.length <= MAX_GROUP_RULES &&
                rule.rules.every((child) => validateRuleTree(child, depth + 1, counter))
            );
        case 'text':
            return normalizeSearchText(rule.value).length > 0;
        case 'metadata':
            return rule.key.trim().length > 0 && normalizeSearchText(rule.value).length > 0;
        case 'tag':
            return normalizeSearchText(rule.value).length > 0;
        case 'range':
            return (
                (rule.min !== undefined || rule.max !== undefined) &&
                (rule.min === undefined || (Number.isFinite(rule.min) && rule.min >= 0)) &&
                (rule.max === undefined || (Number.isFinite(rule.max) && rule.max >= 0)) &&
                (rule.min === undefined || rule.max === undefined || rule.min <= rule.max)
            );
    }
}

function evaluateRule(item: ProtectedCatalogItem, rule: ProtectedRule): boolean {
    switch (rule.op) {
        case 'all':
            return rule.rules.every((child) => evaluateRule(item, child));
        case 'any':
            return rule.rules.some((child) => evaluateRule(item, child));
        case 'text': {
            const needle = normalizeSearchText(rule.value);
            switch (rule.field) {
                case 'name':
                    return textMatch(item.name, needle, rule.mode) || textMatch(item.original_name, needle, rule.mode);
                case 'extension':
                    return textMatch(itemExtension(item), needle, rule.mode);
                case 'description':
                    return textMatch(item.description ?? item.custom_metadata?.description, needle, rule.mode);
                case 'mime':
                    return textMatch(item.mime_type, needle, rule.mode);
                case 'kind':
                    return textMatch(item.kind ?? 'file', needle, rule.mode);
                case 'provider':
                    return textMatch(item.provider ?? 'telegram', needle, rule.mode);
                default:
                    return false;
            }
        }
        case 'range': {
            const value =
                rule.field === 'size'
                    ? item.size_bytes
                    : rule.field === 'created'
                      ? item.created_at_unix
                      : rule.field === 'updated'
                        ? item.updated_at_unix
                        : undefined;
            if (value === undefined || !Number.isFinite(value)) return false;
            if (rule.min !== undefined && value < rule.min) return false;
            if (rule.max !== undefined && value > rule.max) return false;
            return true;
        }
        case 'metadata': {
            const raw = item.custom_metadata?.[rule.key];
            if (typeof raw !== 'string') return false;
            return textMatch(raw, normalizeSearchText(rule.value), 'contains');
        }
        case 'tag': {
            const needle = normalizeSearchText(rule.value);
            const hasTag = normalizedItemTags(item).has(needle);
            return rule.negate ? !hasTag : hasTag;
        }
    }
}

export function matchesProtectedRule(item: ProtectedCatalogItem, rule: ProtectedRule): boolean {
    if (!validateRuleTree(rule)) return false;
    return evaluateRule(item, rule);
}

function matchesQueryText(item: ProtectedCatalogItem, query: ProtectedSearchQuery): boolean {
    const rawQ = query.q?.trim();
    if (!rawQ) return true;
    const needle = normalizeSearchText(rawQ);
    if (!needle) return true;

    const mode = query.mode ?? 'contains';
    const metaValues = Object.entries(item.custom_metadata ?? {})
        .map(([k, v]) => `${k} ${v}`)
        .join(' ');
    const fields = [item.name, item.original_name ?? '', item.description ?? '', metaValues];

    if (mode === 'exact' || mode === 'prefix') {
        return textMatch(item.name, needle, mode) || textMatch(item.original_name, needle, mode);
    }
    if (mode === 'fulltext') {
        const tokens = needle.split(' ').filter(Boolean);
        const corpus = normalizeSearchText(fields.join(' '));
        return tokens.every((tok) => corpus.includes(tok));
    }
    if (mode === 'fuzzy') {
        const hay = normalizeSearchText(fields.join(' '));
        if (hay.includes(needle)) return true;
        let idx = 0;
        for (const ch of needle) {
            const found = hay.indexOf(ch, idx);
            if (found === -1) return false;
            idx = found + 1;
        }
        return true;
    }
    return fields.some((field) => textMatch(field, needle, 'contains'));
}

export function filterProtectedItems(
    items: readonly ProtectedCatalogItem[],
    query: ProtectedSearchQuery,
): ProtectedCatalogItem[] {
    if (query.conditions && !validateRuleTree(query.conditions)) {
        return [];
    }

    const filtered = items.filter((item) => {
        const kind = item.kind ?? 'file';
        if (query.kind && kind !== query.kind) return false;
        if (!matchesQueryText(item, query)) return false;
        if (query.mime && item.mime_type !== query.mime) return false;
        if (query.extension && normalizeSearchText(itemExtension(item)) !== normalizeSearchText(query.extension)) {
            return false;
        }
        if (query.min_size !== undefined && (item.size_bytes === undefined || item.size_bytes < query.min_size)) {
            return false;
        }
        if (query.max_size !== undefined && (item.size_bytes === undefined || item.size_bytes > query.max_size)) {
            return false;
        }
        if (
            query.created_after !== undefined &&
            (item.created_at_unix === undefined || item.created_at_unix < query.created_after)
        ) {
            return false;
        }
        if (
            query.created_before !== undefined &&
            (item.created_at_unix === undefined || item.created_at_unix > query.created_before)
        ) {
            return false;
        }
        if (
            query.updated_after !== undefined &&
            (item.updated_at_unix === undefined || item.updated_at_unix < query.updated_after)
        ) {
            return false;
        }
        if (
            query.updated_before !== undefined &&
            (item.updated_at_unix === undefined || item.updated_at_unix > query.updated_before)
        ) {
            return false;
        }
        if (query.favorite !== undefined && Boolean(item.favorite) !== query.favorite) return false;
        if (query.description) {
            const desc = item.description ?? item.custom_metadata?.description ?? '';
            if (!textMatch(desc, normalizeSearchText(query.description), 'contains')) return false;
        }
        if (query.metadata_key) {
            const actual = item.custom_metadata?.[query.metadata_key];
            if (typeof actual !== 'string') return false;
            if (query.metadata_value && !textMatch(actual, normalizeSearchText(query.metadata_value), 'contains')) {
                return false;
            }
        }

        const itemTags = normalizedItemTags(item);
        if (query.tags && query.tags.length > 0) {
            const expected = query.tags.map(normalizeSearchText).filter(Boolean);
            const matched =
                query.tag_mode === 'any'
                    ? expected.some((t) => itemTags.has(t))
                    : expected.every((t) => itemTags.has(t));
            if (!matched) return false;
        }
        if (query.exclude_tags && query.exclude_tags.length > 0) {
            const excluded = query.exclude_tags.map(normalizeSearchText).filter(Boolean);
            if (excluded.some((t) => itemTags.has(t))) return false;
        }

        if (query.conditions && !evaluateRule(item, query.conditions)) return false;
        return true;
    });

    const sort = query.sort ?? 'updated';
    const dir = query.direction === 'asc' ? 1 : -1;

    return [...filtered].sort((a, b) => {
        let cmp = 0;
        if (sort === 'name') {
            cmp = normalizeSearchText(a.name).localeCompare(normalizeSearchText(b.name));
        } else if (sort === 'size') {
            cmp = (a.size_bytes ?? -1) - (b.size_bytes ?? -1);
        } else if (sort === 'created') {
            cmp = (a.created_at_unix ?? 0) - (b.created_at_unix ?? 0);
        } else if (sort === 'updated') {
            cmp = (a.updated_at_unix ?? 0) - (b.updated_at_unix ?? 0);
        }
        if (cmp === 0) {
            cmp = a.id.localeCompare(b.id);
        }
        return cmp * dir;
    });
}

export function stripProtectedPredicatesForServer<T extends Record<string, unknown>>(definition: T): Partial<T> {
    const out: Record<string, unknown> = {};
    for (const [key, value] of Object.entries(definition)) {
        if (!SERVER_STRIPPED_KEYS.has(key)) {
            out[key] = value;
        }
    }
    return out as Partial<T>;
}
