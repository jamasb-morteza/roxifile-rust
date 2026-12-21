import assert from 'node:assert/strict';
import test from 'node:test';
import {
    HELP_FAQS,
    HELP_SECTIONS,
    adjacentHelpSections,
    resolveHelpSection,
    searchHelpTopics,
} from '../../resources/js/components/help/help-sections.ts';

void test('resolveHelpSection accepts known sections and falls back to product', () => {
    assert.equal(resolveHelpSection('/help'), 'product');
    assert.equal(resolveHelpSection('/help?section=howto-music'), 'howto-music');
    assert.equal(resolveHelpSection('/help?section=introduction#top'), 'introduction');
    assert.equal(resolveHelpSection('/help?section=unknown-section'), 'product');
});

void test('adjacentHelpSections returns previous and next bounds accurately', () => {
    const first = adjacentHelpSections(HELP_SECTIONS[0].id);
    assert.equal(first.prev, null);
    assert.equal(first.next?.id, HELP_SECTIONS[1].id);

    const last = adjacentHelpSections(HELP_SECTIONS[HELP_SECTIONS.length - 1].id);
    assert.equal(last.next, null);
    assert.equal(last.prev?.id, HELP_SECTIONS[HELP_SECTIONS.length - 2].id);
});

void test('searchHelpTopics matches Persian and English sections and FAQs including Mesh', () => {
    assert.deepEqual(searchHelpTopics('   ', 'fa'), []);
    const faHits = searchHelpTopics('آپلود', 'fa');
    assert.ok(faHits.some((hit) => hit.kind === 'section' && hit.section.id === 'howto-upload'));
    assert.ok(faHits.some((hit) => hit.kind === 'faq' && hit.faq.id === 'internet-drop'));

    const meshHits = searchHelpTopics('mesh', 'fa');
    assert.ok(meshHits.some((hit) => hit.kind === 'section' && hit.section.id === 'mesh'));
    assert.ok(meshHits.some((hit) => hit.kind === 'faq' && hit.faq.id === 'mesh-direct-vs-relay'));

    const enHits = searchHelpTopics('music channel', 'en');
    assert.ok(enHits.some((hit) => hit.kind === 'section' && hit.section.id === 'howto-music'));
    assert.ok(HELP_FAQS.length >= 7);
});
