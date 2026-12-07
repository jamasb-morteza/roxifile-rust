import assert from 'node:assert/strict';
import test from 'node:test';
import {
    filterProtectedItems,
    matchesProtectedRule,
    normalizeSearchText,
    stripProtectedPredicatesForServer,
    type ProtectedCatalogItem,
    type ProtectedRule,
} from '../../resources/js/lib/protected-metadata-search.ts';

const fixtureItems: ProtectedCatalogItem[] = [
    {
        id: '10',
        kind: 'file',
        name: 'کتاب_حساب.pdf',
        size_bytes: 2048,
        created_at_unix: 1000,
        updated_at_unix: 3000,
        description: 'Protected tax archive',
        tags: ['Finance', 'کد'],
        custom_metadata: { author: 'Sara', department: 'Legal' },
        favorite: true,
    },
    {
        id: '20',
        kind: 'file',
        name: 'Passport-Scan.png',
        size_bytes: 4096,
        created_at_unix: 2000,
        updated_at_unix: 2000,
        description: 'Identity card copy',
        custom_metadata: { tags: 'Identity, Urgent' },
        favorite: false,
    },
    {
        id: '30',
        kind: 'directory',
        name: 'Vault Notes',
        created_at_unix: 500,
        updated_at_unix: 4000,
        tags: ['Urgent', 'Draft'],
    },
];

void test('normalizeSearchText folds NFKC and Arabic/Persian characters consistently', () => {
    assert.equal(normalizeSearchText('  كتاب   يادداشت  '), 'کتاب یادداشت');
});

void test('matchesProtectedRule handles nested all/any, text, range, metadata, and tag negation', () => {
    const rule: ProtectedRule = {
        op: 'all',
        rules: [
            { op: 'tag', value: 'urgent' },
            { op: 'tag', value: 'draft', negate: true },
            {
                op: 'any',
                rules: [
                    { op: 'text', field: 'extension', value: 'png', mode: 'exact' },
                    { op: 'metadata', key: 'author', value: 'sara' },
                ],
            },
            { op: 'range', field: 'size', min: 1024, max: 5000 },
        ],
    };

    assert.equal(matchesProtectedRule(fixtureItems[0], rule), false);
    assert.equal(matchesProtectedRule(fixtureItems[1], rule), true);
    assert.equal(matchesProtectedRule(fixtureItems[2], rule), false);
});

void test('matchesProtectedRule fails closed when nesting depth > 4 or node count > 32', () => {
    const tooDeep: ProtectedRule = {
        op: 'all',
        rules: [
            {
                op: 'all',
                rules: [
                    {
                        op: 'all',
                        rules: [
                            {
                                op: 'all',
                                rules: [{ op: 'tag', value: 'Finance' }],
                            },
                        ],
                    },
                ],
            },
        ],
    };
    assert.equal(matchesProtectedRule(fixtureItems[0], tooDeep), false);
    assert.deepEqual(filterProtectedItems(fixtureItems, { conditions: tooDeep }), []);

    const manyLeaves = Array.from({ length: 8 }, () => ({ op: 'tag' as const, value: 'Finance' }));
    const tooManyNodes: ProtectedRule = {
        op: 'all',
        rules: [
            { op: 'any', rules: manyLeaves },
            { op: 'any', rules: manyLeaves },
            { op: 'any', rules: manyLeaves },
            { op: 'any', rules: manyLeaves },
        ],
    };
    assert.equal(matchesProtectedRule(fixtureItems[0], tooManyNodes), false);
});

void test('filterProtectedItems supports Persian normalization, tag all/any/exclude, and deterministic sorting', () => {
    const byArabicInput = filterProtectedItems(fixtureItems, { q: 'كتاب' });
    assert.deepEqual(
        byArabicInput.map((i) => i.id),
        ['10'],
    );

    const anyUrgentNotDraft = filterProtectedItems(fixtureItems, {
        tags: ['urgent', 'finance'],
        tag_mode: 'any',
        exclude_tags: ['draft'],
        sort: 'size',
        direction: 'asc',
    });
    assert.deepEqual(
        anyUrgentNotDraft.map((i) => i.id),
        ['10', '20'],
    );

    const favoriteMeta = filterProtectedItems(fixtureItems, {
        favorite: true,
        metadata_key: 'department',
        metadata_value: 'leg',
    });
    assert.deepEqual(
        favoriteMeta.map((i) => i.id),
        ['10'],
    );
});

void test('stripProtectedPredicatesForServer removes plaintext search terms and retains structural bounds', () => {
    const stripped = stripProtectedPredicatesForServer({
        version: 1,
        q: 'passport',
        mode: 'contains',
        directory: 42,
        trash: false,
        sort: 'updated',
        direction: 'desc',
        extension: 'pdf',
        mime: 'application/pdf',
        description: 'secret note',
        metadata_key: 'author',
        metadata_value: 'alice',
        tags: ['classified'],
        tag_mode: 'all',
        exclude_tags: ['draft'],
        conditions: { op: 'tag', value: 'classified' },
    });

    assert.deepEqual(stripped, {
        version: 1,
        mode: 'contains',
        directory: 42,
        trash: false,
        sort: 'updated',
        direction: 'desc',
    });
});
