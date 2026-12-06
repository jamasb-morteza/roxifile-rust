/// <reference types="node" />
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

const sheet = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main';
const slide = 'http://schemas.openxmlformats.org/presentationml/2006/main';
const drawing = 'http://schemas.openxmlformats.org/drawingml/2006/main';
const office = 'urn:oasis:names:tc:opendocument:xmlns:office:1.0';
const text = 'urn:oasis:names:tc:opendocument:xmlns:text:1.0';
const table = 'urn:oasis:names:tc:opendocument:xmlns:table:1.0';
const draw = 'urn:oasis:names:tc:opendocument:xmlns:drawing:1.0';
const workbook = { name: 'xl/workbook.xml', xml: '<workbook xmlns="' + sheet + '"/>' };
const worksheet = (n: number, rows: string) => ({
    name: 'xl/worksheets/sheet' + n + '.xml',
    xml: '<worksheet xmlns="' + sheet + '"><sheetData>' + rows + '</sheetData></worksheet>',
});
const presentation = { name: 'ppt/presentation.xml', xml: '<p:presentation xmlns:p="' + slide + '"/>' };
const slidePart = (n: number, value: string) => ({
    name: 'ppt/slides/slide' + n + '.xml',
    xml:
        '<p:sld xmlns:p="' +
        slide +
        '" xmlns:a="' +
        drawing +
        '"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>' +
        value +
        '</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>',
});
const odsContent = (body: string) => ({
    name: 'content.xml',
    xml:
        '<office:document-content xmlns:office="' +
        office +
        '" xmlns:text="' +
        text +
        '" xmlns:table="' +
        table +
        '"><office:body><office:spreadsheet>' +
        body +
        '</office:spreadsheet></office:body></office:document-content>',
});
export const xlsxFixture = zipFixture([
    workbook,
    {
        name: 'xl/sharedStrings.xml',
        xml: '<sst xmlns="' + sheet + '"><si><r><t>Verified XLSX</t></r><r><t> فارسی &lt;script&gt;</t></r></si></sst>',
    },
    worksheet(10, '<row><c r="A1"><v>10</v></c></row>'),
    worksheet(
        2,
        '<row><c r="A1" t="s"><v>0</v></c><c r="B1" t="inlineStr"><is><t>literal cell</t></is></c><c r="C1"><f>WEBSERVICE("https://invalid.example/private")</f><v>42</v></c><c r="D1"><f>1+2</f></c></row>',
    ),
    {
        name: 'xl/_rels/workbook.xml.rels',
        xml: '<Relationships><Relationship Target="https://invalid.example/private" TargetMode="External"/></Relationships>',
    },
]);
export const pptxFixture = zipFixture([
    presentation,
    slidePart(10, 'Last slide'),
    slidePart(2, 'Verified PPTX فارسی &lt;script&gt;'),
]);
export const odsFixture = zipFixture([
    odsContent(
        '<table:table table:name="Verified ODS"><table:table-row table:number-rows-repeated="1000000000"><table:table-cell table:number-columns-repeated="1000000000"><text:p>فارسی &lt;script&gt;</text:p></table:table-cell><table:table-cell table:formula="of:=WEBSERVICE()" office:value="23"/></table:table-row></table:table>',
    ),
]);
export const odpFixture = zipFixture([
    {
        name: 'content.xml',
        xml:
            '<office:document-content xmlns:office="' +
            office +
            '" xmlns:text="' +
            text +
            '" xmlns:draw="' +
            draw +
            '"><office:body><office:presentation><draw:page draw:name="Verified ODP"><draw:frame><draw:text-box><text:p>فارسی &lt;script&gt;</text:p></draw:text-box></draw:frame></draw:page></office:presentation></office:body></office:document-content>',
    },
]);
export const documentCases = [
    { name: 'Safe.docx', bytes: docxFixture, expected: 'Verified DOCX <script> فارسی\ninert link' },
    { name: 'Safe.odt', bytes: odtFixture, expected: 'Verified ODT فارسی' },
    {
        name: 'Safe.xlsx',
        bytes: xlsxFixture,
        expected:
            'Sheet part 2\nA1: Verified XLSX فارسی <script>\nB1: literal cell\nC1: 42\nD1: [no cached value]\nSheet part 10\nA1: 10',
    },
    {
        name: 'Safe.pptx',
        bytes: pptxFixture,
        expected: 'Slide part 2\nVerified PPTX فارسی <script>\nSlide part 10\nLast slide',
    },
    { name: 'Safe.ods', bytes: odsFixture, expected: 'Sheet: Verified ODS\nفارسی <script>\n23' },
    { name: 'Safe.odp', bytes: odpFixture, expected: 'Slide: Verified ODP\nفارسی <script>' },
    {
        name: 'Bad-index.xlsx',
        bytes: zipFixture([workbook, worksheet(1, '<row><c t="s"><v>999</v></c></row>')]),
        expected: null,
    },
    {
        name: 'Bad-entity.docx',
        bytes: zipFixture([
            {
                name: 'word/document.xml',
                xml: '<!DOCTYPE x [<!ENTITY z SYSTEM "https://invalid.example/private">]><x>&z;</x>',
            },
        ]),
        expected: null,
    },
    {
        name: 'Bad-macro.pptx',
        bytes: zipFixture([presentation, slidePart(1, 'Macro'), { name: 'ppt/vbaProject.bin', xml: 'macro' }]),
        expected: null,
    },
    {
        name: 'Bad-budget.xlsx',
        bytes: zipFixture([workbook, ...Array.from({ length: 33 }, (_, i) => worksheet(i + 1, '<row/>'))]),
        expected: null,
    },
    { name: 'Bad-type.ods', bytes: odtFixture, expected: null },
    {
        name: 'Bad-output.xlsx',
        bytes: zipFixture([
            workbook,
            {
                name: 'xl/sharedStrings.xml',
                xml: '<sst xmlns="' + sheet + '"><si><t>' + 'x'.repeat(5000) + '</t></si></sst>',
            },
            worksheet(1, '<row>' + '<c t="s"><v>0</v></c>'.repeat(50) + '</row>'),
        ]),
        expected: null,
    },
    {
        name: 'Bad-depth.docx',
        bytes: zipFixture([
            {
                name: 'word/document.xml',
                xml:
                    '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>' +
                    '<w:p>'.repeat(70) +
                    '<w:t>nested</w:t>' +
                    '</w:p>'.repeat(70) +
                    '</w:body></w:document>',
            },
        ]),
        expected: null,
    },
    {
        name: 'Bad-script.ods',
        bytes: zipFixture([
            odsContent(
                '<table:table table:name="Macro sheet"><table:table-row><table:table-cell><text:p>data</text:p></table:table-cell></table:table-row></table:table>',
            ),
            { name: 'Scripts/python/macro.py', xml: 'ignored macro' },
        ]),
        expected: null,
    },
    {
        name: 'Bad-total.xlsx',
        bytes: zipFixture([
            workbook,
            ...Array.from({ length: 5 }, (_, i) => worksheet(i + 1, '<!--' + 'x'.repeat(1_800_000) + '-->')),
        ]),
        expected: null,
    },
];
