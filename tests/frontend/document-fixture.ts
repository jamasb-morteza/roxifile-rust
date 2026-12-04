import { crc32, deflateRawSync } from 'node:zlib';

export function zipFixture(entries: { name: string; xml: string; declared?: number; stored?: boolean }[]) {
    const locals: Buffer[] = [];
    const directory: Buffer[] = [];
    let offset = 0;
    for (const entry of entries) {
        const name = Buffer.from(entry.name);
        const plain = Buffer.from(entry.xml);
        const packed = entry.stored ? plain : deflateRawSync(plain);
        const local = Buffer.alloc(30);
        local.writeUInt32LE(0x04034b50, 0);
        local.writeUInt16LE(20, 4);
        local.writeUInt16LE(entry.stored ? 0 : 8, 8);
        local.writeUInt32LE(crc32(plain), 14);
        local.writeUInt32LE(packed.length, 18);
        local.writeUInt32LE(entry.declared ?? plain.length, 22);
        local.writeUInt16LE(name.length, 26);
        const central = Buffer.alloc(46);
        central.writeUInt32LE(0x02014b50, 0);
        central.writeUInt16LE(20, 4);
        central.writeUInt16LE(20, 6);
        local.copy(central, 8, 6, 26);
        central.writeUInt16LE(name.length, 28);
        central.writeUInt32LE(offset, 42);
        locals.push(local, name, packed);
        directory.push(central, name);
        offset += local.length + name.length + packed.length;
    }
    const central = Buffer.concat(directory);
    const end = Buffer.alloc(22);
    end.writeUInt32LE(0x06054b50, 0);
    end.writeUInt16LE(entries.length, 8);
    end.writeUInt16LE(entries.length, 10);
    end.writeUInt32LE(central.length, 12);
    end.writeUInt32LE(offset, 16);
    return Buffer.concat([...locals, central, end]);
}

export const docxFixture = zipFixture([
    {
        name: 'word/document.xml',
        xml: '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Verified DOCX &lt;script&gt; فارسی</w:t></w:r></w:p><w:p><w:hyperlink><w:r><w:t>inert link</w:t></w:r></w:hyperlink></w:p></w:body></w:document>',
    },
    {
        name: 'word/_rels/document.xml.rels',
        xml: '<Relationships><Relationship Target="https://invalid.example/private" TargetMode="External"/></Relationships>',
    },
]);
export const odtFixture = zipFixture([
    {
        name: 'content.xml',
        stored: true,
        xml: '<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:text><text:p>Verified ODT فارسی</text:p></office:text></office:body></office:document-content>',
    },
]);
