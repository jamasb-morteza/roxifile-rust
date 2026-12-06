// Original deterministic raster artwork and a real four-second test video.
// Never reads a user's gallery, Telegram or production data.
import { deflateSync, crc32 } from 'node:zlib';
import { execFileSync } from 'node:child_process';
const palettes = [
    [
        [135, 178, 192],
        [231, 202, 163],
        [62, 102, 111],
        [36, 65, 66],
    ],
    [
        [169, 202, 205],
        [237, 220, 171],
        [80, 143, 147],
        [36, 84, 93],
    ],
    [
        [225, 170, 135],
        [245, 216, 173],
        [157, 103, 116],
        [67, 61, 87],
    ],
    [
        [176, 204, 182],
        [223, 223, 177],
        [76, 123, 101],
        [34, 76, 61],
    ],
    [
        [235, 201, 156],
        [252, 227, 187],
        [191, 140, 89],
        [131, 86, 67],
    ],
    [
        [181, 190, 218],
        [222, 203, 205],
        [111, 120, 164],
        [60, 68, 109],
    ],
];
function chunk(name, data) {
    const type = Buffer.from(name),
        len = Buffer.alloc(4),
        crc = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    crc.writeUInt32BE(crc32(Buffer.concat([type, data])));
    return Buffer.concat([len, type, data, crc]);
}
function artwork(id, w, h) {
    const [sky, horizon, far, near] = palettes[(id - 1) % palettes.length];
    const raw = Buffer.alloc((w * 3 + 1) * h),
        header = Buffer.alloc(13);
    header.writeUInt32BE(w);
    header.writeUInt32BE(h, 4);
    header[8] = 8;
    header[9] = 2;
    for (let x = 0; x < w; x++) {
        const u = x / w;
        const farLine = 0.53 + 0.1 * Math.sin(u * 9 + id * 0.8) + 0.065 * Math.sin(u * 19 + id);
        const nearLine = 0.76 + 0.08 * Math.sin(u * 6.4 - id * 0.65) + 0.035 * Math.sin(u * 24 + id);
        for (let y = 0; y < h; y++) {
            const v = y / h;
            const sun = (u - (0.22 + (id % 4) * 0.16)) ** 2 + (((v - 0.26) * h) / w) ** 2 < 0.065 ** 2;
            let color =
                v > nearLine
                    ? near
                    : v > farLine
                      ? far
                      : sun
                        ? [255, 235, 194]
                        : sky.map((c, i) => Math.round(c + (horizon[i] - c) * v));
            if (v > nearLine && id % 5 === 1)
                color = color.map((c) => Math.max(0, c - Math.round(6 * Math.sin(u * 38 + v * 12))));
            const at = y * (w * 3 + 1) + 1 + x * 3;
            raw.set(color, at);
        }
    }
    return Buffer.concat([
        Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
        chunk('IHDR', header),
        chunk('IDAT', deflateSync(raw)),
        chunk('IEND', Buffer.alloc(0)),
    ]);
}
export function createGalleryMedia() {
    const originals = new Map(),
        thumbs = new Map();
    for (let id = 1; id <= 30; id++) {
        if (id !== 3) originals.set(String(id), artwork(id, 640, 480));
        thumbs.set(String(id), artwork(id, 320, 240));
    }
    originals.set(
        '3',
        execFileSync(
            'ffmpeg',
            [
                '-hide_banner',
                '-loglevel',
                'error',
                '-f',
                'lavfi',
                '-i',
                'testsrc2=size=320x240:rate=12:duration=4',
                '-an',
                '-c:v',
                'libx264',
                '-threads',
                '1',
                '-pix_fmt',
                'yuv420p',
                '-movflags',
                'frag_keyframe+empty_moov',
                '-f',
                'mp4',
                'pipe:1',
            ],
            { maxBuffer: 4 * 1024 * 1024 },
        ),
    );
    const sizes = Object.fromEntries([...originals].map(([id, buffer]) => [id, String(buffer.length)]));
    function serve(req, res, u) {
        const match = /^\/gallery-media\/(\d+)\/(thumb\.png|original\.png|original\.mp4|unavailable\.png)$/.exec(
            u.pathname,
        );
        if (!match) return false;
        const [, id, name] = match;
        const video = name === 'original.mp4';
        const thumbnail = name === 'thumb.png';
        const data = thumbnail
            ? thumbs.get(id)
            : name === 'unavailable.png' || video !== (id === '3')
              ? undefined
              : originals.get(id);
        if (!data) {
            res.writeHead(404);
            res.end();
            return true;
        }
        const headers = {
            'Content-Type': video ? 'video/mp4' : 'image/png',
            'Cache-Control': 'private, no-store',
            'Accept-Ranges': 'bytes',
        };
        if (u.searchParams.get('attachment') === '1') headers['Content-Disposition'] = 'attachment';
        const range = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? '');
        if (range) {
            const start = Number(range[1]),
                end = Math.min(data.length - 1, range[2] ? Number(range[2]) : data.length - 1);
            if (start > end) {
                res.writeHead(416, { 'Content-Range': 'bytes */' + data.length });
                res.end();
                return true;
            }
            res.writeHead(206, {
                ...headers,
                'Content-Range': 'bytes ' + start + '-' + end + '/' + data.length,
                'Content-Length': end - start + 1,
            });
            res.end(data.subarray(start, end + 1));
        } else {
            res.writeHead(200, { ...headers, 'Content-Length': data.length });
            res.end(data);
        }
        return true;
    }
    return { serve, sizes, originals };
}
