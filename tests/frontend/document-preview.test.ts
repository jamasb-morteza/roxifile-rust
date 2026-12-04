import assert from 'node:assert/strict';
import { test } from 'node:test';
import { zipXml } from '../../resources/js/lib/document-preview.ts';
import { docxFixture, odtFixture, zipFixture } from './document-fixture.ts';

const signal = () => new AbortController().signal;
const read = (bytes: Buffer, name = 'word/document.xml') => zipXml(new Uint8Array(bytes), name, signal());

void test('extracts only bounded allowlisted document XML, stored or compressed', async () => {
    assert.match(await read(docxFixture), /Verified DOCX/);
    assert.match(await read(odtFixture, 'content.xml'), /Verified ODT/);
    await assert.rejects(read(docxFixture, 'word/_rels/document.xml.rels'));
});

void test('rejects malformed, oversized, duplicate, macro and entity-bearing archive content', async () => {
    const entry = { name: 'word/document.xml', xml: '<text>sample</text>' };
    for (const bytes of [
        Buffer.from('not a zip'),
        docxFixture.subarray(0, -4),
        zipFixture([entry, entry]),
        zipFixture([entry, { name: 'word/vbaProject.bin', xml: 'macro' }]),
        zipFixture([{ ...entry, declared: 2, xml: 'a'.repeat(100_000) }]),
        zipFixture([{ ...entry, declared: 2 * 1024 * 1024 + 1 }]),
        zipFixture([{ ...entry, xml: '<!DOCTYPE x [<!ENTITY z "bad">]><x>&z;</x>' }]),
    ])
        await assert.rejects(read(bytes));
    const corrupted = Buffer.from(odtFixture);
    const body = 30 + Buffer.byteLength('content.xml');
    corrupted[body] ^= 1;
    await assert.rejects(read(corrupted, 'content.xml'));
});
