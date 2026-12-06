import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';

export const png = Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jC1sAAAAASUVORK5CYII=',
    'base64',
);
export const wave = Buffer.alloc(44 + 8000 * 8);
wave.write('RIFF', 0);
wave.writeUInt32LE(wave.length - 8, 4);
wave.write('WAVEfmt ', 8);
wave.writeUInt32LE(16, 16);
wave.writeUInt16LE(1, 20);
wave.writeUInt16LE(1, 22);
wave.writeUInt32LE(8000, 24);
wave.writeUInt32LE(8000, 28);
wave.writeUInt16LE(1, 32);
wave.writeUInt16LE(8, 34);
wave.write('data', 36);
wave.writeUInt32LE(8000 * 8, 40);
wave.fill(128, 44);
export const unsafeText = '<script>window.previewExecuted=true;</script>\n<html>plain text</html>';
function pdfFixture() {
    const objects = [
        '<< /Type /Catalog /Pages 2 0 R /OpenAction << /S /JavaScript /JS (app.alert\\(unsafe\\)) >> >>',
        '<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>',
        '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 5 0 R >>',
        '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 6 0 R >>',
        '<< /Length 25 >>\nstream\n1 0 0 rg 0 0 200 200 re f\nendstream',
        '<< /Length 25 >>\nstream\n0 0 1 rg 0 0 200 200 re f\nendstream',
    ];
    let data = '%PDF-1.7\n';
    const offsets = [0];
    for (const [i, body] of objects.entries()) {
        offsets.push(data.length);
        data += i + 1 + ' 0 obj\n' + body + '\nendobj\n';
    }
    const xref = data.length;
    data += 'xref\n0 ' + offsets.length + '\n0000000000 65535 f \n';
    for (const offset of offsets.slice(1)) data += String(offset).padStart(10, '0') + ' 00000 n \n';
    return Buffer.from(
        data + 'trailer\n<< /Size ' + offsets.length + ' /Root 1 0 R >>\nstartxref\n' + xref + '\n%%EOF\n',
    );
}
export const fixturePdf = pdfFixture();

export const mediaCases = [
    { name: 'Verified.png', mime: 'image/png', kind: 'image' },
    { name: 'Verified.wav', mime: 'audio/wav', kind: 'audio' },
    { name: 'Verified.mp4', mime: 'application/mp4', kind: 'video' },
    { name: 'Verified.pdf', mime: 'application/pdf', kind: 'pdf' },
    { name: 'Literal.html', mime: 'application/octet-stream', kind: 'text' },
    { name: 'Invalid.pdf', mime: 'application/pdf', kind: 'invalid-pdf' },
    { name: 'Binary.txt', mime: 'application/octet-stream', kind: 'invalid-text' },
];

export function writeMediaFixtures(root) {
    const video = spawnSync(
        process.env.FFMPEG ?? 'ffmpeg',
        [
            '-hide_banner',
            '-loglevel',
            'error',
            '-f',
            'lavfi',
            '-i',
            'testsrc2=s=320x240:r=24',
            '-t',
            '8',
            '-c:v',
            'libx264',
            '-preset',
            'veryfast',
            '-crf',
            '12',
            '-pix_fmt',
            'yuv420p',
            '-threads',
            '1',
            '-g',
            '24',
            '-movflags',
            'frag_keyframe+empty_moov+default_base_moof',
            '-f',
            'mp4',
            'pipe:1',
        ],
        { timeout: 20000, maxBuffer: 8 * 1024 * 1024 },
    );
    assert.equal(video.status, 0, video.stderr?.toString());
    assert.ok(video.stdout.length > 512 * 1024, 'multipart video fixture required');
    const contents = [
        png,
        wave,
        video.stdout,
        fixturePdf,
        Buffer.from(unsafeText),
        Buffer.from('%PDF-1.7\ninvalid'),
        Buffer.from([0, 255, 1, 128]),
    ];
    for (const [i, item] of mediaCases.entries()) writeFileSync(join(root, item.name), contents[i]);
}
