import {
    chooseLocale,
    chooseTheme,
    inspectPersianFont,
    runMenuUXAudit,
    runProductionUXAudit,
} from './ux-audit-browser.mjs';
// Local Chromium smoke test using the real production-built Inertia page.
// No application database, live sessions, Telegram or external network.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { spawn, spawnSync } from 'node:child_process';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve, extname } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { png, wave, unsafeText, fixturePdf } from './media-fixture.mjs';
import { docxFixture, odtFixture, zipFixture, documentCases } from './document-fixture.ts';

const root = resolve('public/build');
const manifest = JSON.parse(await readFile(join(root, 'manifest.json'), 'utf8'));
const app = manifest['resources/js/app.tsx'];
const folder = (id, name, parent_id = null, trashed = false) => ({ id, name, parent_id, trashed });
const file = (id, name, directory_id = null, trashed = false) => ({
    id,
    name,
    original_name: name,
    directory_id,
    trashed,
    size_bytes: '9007199254740993',
    mime_type: 'text/plain',
    extension: 'txt',
    sha256: '0'.repeat(64),
    favorite: false,
    tags: id === '7' ? ['notes', 'فارسی'] : [],
});
let folders = [
    folder('7', 'Projects'),
    folder('8', 'Archive'),
    folder('9', 'Old', null, true),
    folder('10', 'Nested', '7'),
];
let files = [file('7', 'Notes.txt'), file('9007199254740993', 'Big.txt'), file('11', 'Trash.txt', null, true)];
const browserDownload = Buffer.from('verified browser download fixture\n');
let browserDownloadRequests = 0;
const videoFixture = spawnSync(
    process.env.FFMPEG ?? 'ffmpeg',
    [
        '-hide_banner',
        '-loglevel',
        'error',
        '-f',
        'lavfi',
        '-i',
        'color=c=black:s=64x64:r=10',
        '-t',
        '1',
        '-c:v',
        'libx264',
        '-pix_fmt',
        'yuv420p',
        '-threads',
        '1',
        '-movflags',
        'frag_keyframe+empty_moov+default_base_moof',
        '-f',
        'mp4',
        'pipe:1',
    ],
    { timeout: 10000, maxBuffer: 256 * 1024 },
);
assert.equal(videoFixture.status, 0, 'FFmpeg synthetic video fixture: ' + videoFixture.stderr?.toString());
const previews = new Map([
    ['12', { mime: 'application/octet-stream', bytes: Buffer.from(unsafeText), name: 'literal.html' }],
    ['13', { mime: 'image/png', bytes: png, name: 'Pixel.png' }],
    ['14', { mime: 'audio/wav', bytes: wave, name: 'Tone.wav' }],
    ['15', { mime: 'application/pdf', bytes: fixturePdf, name: 'Document.pdf' }],
    ['16', { mime: 'application/mp4', bytes: videoFixture.stdout, name: 'Clip.mp4' }],
    ['17', { mime: 'application/zip', bytes: docxFixture, name: 'Safe.docx' }],
    ['18', { mime: 'application/zip', bytes: odtFixture, name: 'Safe.odt' }],
    [
        '19',
        {
            mime: 'application/zip',
            bytes: zipFixture([{ name: 'word/document.xml', xml: '<!DOCTYPE x [<!ENTITY a "bad">]><x>&a;</x>' }]),
            name: 'Bad.docx',
        },
    ],
    ['20', { mime: 'application/pdf', bytes: Buffer.from('%PDF-1.7\ninvalid'), name: 'Bad.pdf' }],
]);
const prepared = new Set(['13', '14', '15', '16', '17', '18', '19', '20']);
const extraDocs = documentCases.slice(2).map((doc, i) => ({ ...doc, id: String(300 + i) }));
for (const doc of extraDocs) {
    previews.set(doc.id, { mime: 'application/zip', bytes: doc.bytes, name: doc.name });
    prepared.add(doc.id);
}

for (const [id, p] of previews)
    files.push({
        ...file(id, p.name, '7'),
        mime_type: p.mime,
        extension: p.name.split('.').at(-1),
        size_bytes: String(p.bytes.length),
        sha256: createHash('sha256').update(p.bytes).digest('hex'),
        current_version: 1,
    });
const requests = [];
const meshQosUpdates = [];
let meshQosSnapshot = {
    policy: {
        revision: 1,
        global_limit: 16,
        account_limit: 4,
        direction_limit: 1,
        peer_limit: 1,
        free_reserve_mib: 64,
        upload_mib: 8,
        download_mib: 8,
        adaptive_enabled: false,
        fleet_mib: 0,
    },
    sampled_at: Math.floor(Date.now() / 1000),
    occupied: 3,
    available: 13,
    draining: 1,
    queued: 2,
    queued_high: 1,
    queued_normal: 1,
    queued_low: 0,
    backpressure_agents: 1,
    interactive_agents: 1,
    fleet_agents: 0,
    bandwidth_leases: 3,
    lease_wait_agents: 1,
    leased_upload_bps: '1048576',
    leased_download_bps: '2097152',
    music_agents: 1,
    music_risk_agents: 0,
    admitted: 3,
    reserved_bytes: '10485760',
    transferred_bytes: '5242880',
    saturated_accounts: 0,
    saturated_outgoing: 0,
    saturated_incoming: 0,
    saturated_peers: 0,
    online_quic_agents: 2,
    reporting_agents: 2,
    outdated_agents: 0,
    upload_bps: '4194304',
    download_bps: '8388608',
    min_upload_limit: 8388608,
    max_upload_limit: 8388608,
    min_download_limit: 8388608,
    max_download_limit: 8388608,
    paced_agents: 1,
    locally_paced_agents: 1,
    centrally_paced_agents: 0,
};
const playbackReports = [];
let musicAware = false;
const metadataById = new Map();
function properties(id) {
    const f = files.find((f) => f.id === id);
    const m = metadataById.get(id) ?? { custom_metadata: {}, metadata_revision: '0' };
    return {
        ...f,
        mime_source: 'unknown',
        created_at_unix: '1796380000',
        updated_at_unix: '1796380000',
        verified_at_unix: '1796380000',
        provider: 'telegram',
        connection_id: '42',
        connection_kind: 'personal',
        connection_state: 'authorized',
        encryption_status: 'not_managed',
        ...m,
    };
}
let failNext = false;
let nextId = 100;
let deletionRequests = [];
let offlineOwner = '42';
let accountErrors = {};
let quotaFailure = false;
let quotaInvalid = false;
let quotaRequests = 0;
const quotaFixture = {
    limit_bytes: '1073741824',
    charged_bytes: '536870912',
    remaining_bytes: '536870912',
    reserved_bytes: '134217728',
    verified_bytes: '268435456',
    retirement_pending_bytes: '134217728',
    logical_file_bytes: '18446744073709551614',
    logical_file_count: '5',
};
let searchFailure = false;
let savedFailure = false;
let catalogFailure = false;
let savedViews = [
    {
        id: '90',
        name: 'Initial view',
        kind: 'search',
        definition: { version: 1, q: 'Notes', mode: 'contains', sort: 'updated', direction: 'desc' },
    },
];
let nextSavedView = 91;
const searchRequests = [];
let nextTagId = 202;
let tags = [
    {
        id: '201',
        parent_id: null,
        name: 'Projects',
        category: 'Work',
        color: 'blue',
        aliases: ['proj'],
        item_count: 2,
    },
];
const result = (id, name, kind = 'file', directory_id = null) => ({
    id,
    kind,
    name,
    original_name: name,
    directory_id,
    size_bytes: kind === 'file' ? '9007199254740993' : null,
    mime_type: kind === 'file' ? 'text/plain' : null,
    created_at_unix: '1796380000',
    updated_at_unix: '1796380000',
    trashed: false,
});
const authModes = new Map([
    ['/login', 'login'],
    ['/register', 'register'],
    ['/forgot-password', 'forgot'],
    ['/reset-password/fixture-token', 'reset'],
    ['/reset-password/expired', 'expired'],
    ['/verify-email', 'verify'],
]);
const page = (u) => ({
    component:
        u.pathname === '/'
            ? 'Welcome'
            : u.pathname === '/missing-page'
              ? 'Error'
              : authModes.has(u.pathname)
                ? 'Auth/AccountForm'
                : u.pathname === '/search'
                  ? 'Search/Index'
                  : u.pathname === '/tags/explorer'
                    ? 'Tags/Index'
                    : u.pathname === '/sharing'
                      ? 'Sharing/Index'
                      : u.pathname === '/sharing/workspaces'
                        ? 'Workspaces/Index'
                        : u.pathname === '/music'
                          ? 'Music/Index'
                          : u.pathname === '/gallery'
                            ? 'Gallery/Index'
                            : u.pathname === '/account'
                              ? 'Auth/AccountSettings'
                              : 'Files/Index',
    props:
        u.pathname === '/'
            ? { laravelVersion: 'fixture' }
            : u.pathname === '/missing-page'
              ? { error: { status: 404, message: 'Fixture missing resource' } }
              : authModes.has(u.pathname)
                ? {
                      mode: authModes.get(u.pathname),
                      google: ['/login', '/register'].includes(u.pathname),
                      email: ['/verify-email', '/reset-password/fixture-token'].includes(u.pathname)
                          ? 'fixture@example.test'
                          : undefined,
                      token: u.pathname === '/reset-password/fixture-token' ? 'fixture-token' : undefined,
                      errors: {},
                  }
                : u.pathname === '/account'
                  ? {
                        name: 'Fixture',
                        email: 'fixture@example.test',
                        verified: true,
                        owner_id: '7',
                        session_inventory_supported: true,
                        sessions: [
                            {
                                current: true,
                                ip_address: '192.0.2.1',
                                user_agent: 'Fixture browser',
                                last_activity_unix: '1796380000',
                            },
                        ],
                        telegram_connections: [
                            {
                                id: '42',
                                kind: 'personal',
                                state: 'authorized',
                                account_id: '12345',
                                home_dc: 2,
                                in_use: true,
                            },
                        ],
                        errors: (() => {
                            const out = accountErrors;
                            accountErrors = {};
                            return out;
                        })(),
                    }
                  : {
                        offline_owner: offlineOwner,
                        directory: u.searchParams.get('directory'),
                        trash: u.searchParams.get('trash') === '1',
                        global_trash: u.searchParams.get('trash_scope') === 'all',
                        collection: u.searchParams.get('collection'),
                        errors: {},
                    },
    url: u.pathname + u.search,
    version: 'fixture',
    clearHistory: false,
    encryptHistory: false,
});
const send = (res, status, data, headers = {}) => {
    res.writeHead(status, { 'Content-Type': 'application/json', ...headers });
    res.end(JSON.stringify(data));
};
let logoutRequests = 0;
let catalogLatency = 0;
let protectionDevices = [
    {
        id: '101',
        name: 'Existing desktop',
        fingerprint: 'b'.repeat(64),
        public_key_spki: 'A'.repeat(390),
        algorithm: 'RSA-OAEP-256',
        status: 'active',
        challenge_nonce: null,
        verified_at_unix: '1765110000',
        revoked_at_unix: null,
        rotated_from_device_id: null,
    },
];
let trustedRecipients = [
    {
        id: '201',
        recipient_user_id: '9',
        recipient_device_id: '301',
        verified_fingerprint: 'c'.repeat(64),
        label: 'Alice laptop',
        device_status: 'active',
    },
];
let nextDeviceId = 102;
let shareLinks = [
    {
        id: '301',
        target_kind: 'file',
        target_id: '7',
        audience: 'public',
        recipient_user_id: null,
        has_password: false,
        allow_download: true,
        max_downloads: 5,
        download_count: 1,
        expires_at_unix: null,
        revoked_at_unix: null,
    },
];
let incomingShares = [
    {
        id: '401',
        owner_id: '9',
        target_kind: 'file',
        target_id: '77',
        audience: 'recipient',
        allow_download: true,
        has_password: false,
        max_downloads: null,
        download_count: 0,
        expires_at_unix: null,
    },
];
let fileRequests = [
    {
        id: '501',
        directory_id: null,
        name: 'Client invoices',
        has_password: false,
        max_submissions: 10,
        submission_count: 1,
        max_total_bytes: '10485760',
        used_bytes: '2048',
        expires_at_unix: null,
        revoked_at_unix: null,
    },
];
let nextShareId = 302;
let nextRequestId = 502;
let workspaceList = [
    {
        id: '801',
        name: 'Team Vault',
        description: 'Shared engineering docs',
        encrypted: false,
        role: 'owner',
        unread_count: 1,
    },
];
let workspaceDetail = {
    id: '801',
    name: 'Team Vault',
    description: 'Shared engineering docs',
    encrypted: false,
    actor_id: '7',
    role: 'owner',
    unread_count: 1,
    members: [{ user_id: '7', name: 'Fixture', email: 'fixture@example.test', role: 'owner' }],
    invitations: [],
    items: [{ file_id: '7', added_by_user_id: '7', display_name: 'Notes.txt' }],
    comments: [{ id: '901', file_id: '7', author_user_id: '7', body: 'Initial review', created_at_unix: '1765110000' }],
    activity: [
        {
            id: '951',
            actor_user_id: '7',
            action: 'workspace_created',
            summary: 'Workspace created',
            created_at_unix: '1765110000',
        },
    ],
};
let mediaTracks = [
    {
        id: '1001',
        owner_user_id: '7',
        source_kind: 'storage',
        file_id: '14',
        media_chat_id: null,
        external_message_id: null,
        copied_from_track_id: null,
        track_identity: 'storage:14',
        title: 'Midnight Prelude',
        artist: 'Roxi Ensemble',
        album: 'Night Tapes',
        genre: 'Ambient',
        duration_seconds: 185,
        size_bytes: 2048000,
        mime_type: 'audio/mpeg',
        cover_file_id: null,
        favorite: false,
        rating: 5,
        play_count: 3,
        total_listened_seconds: 410,
        completed_count: 2,
        skip_count: 0,
        last_played_at_unix: '1765110000',
        tags: [],
    },
];
let mediaPlaylists = [
    {
        id: '1101',
        owner_id: '7',
        folder_id: null,
        name: 'Focus Mix',
        description: 'Late night focus',
        kind: 'manual',
        cover_file_id: null,
        visibility: 'private',
        collaborative: false,
        allow_guest_playback: false,
        allow_contributor_copy: false,
        encrypted: false,
        follower_count: 0,
        like_count: 0,
        track_count: 1,
        tags: [],
    },
];
let mediaChats = [];
let mediaChatNextId = 1201;
const telegramDialogsFixture = [
    {
        peer_kind: 'channel',
        external_chat_id: '70001',
        title: 'Synth Radio',
        username: 'synthradio',
        unread_count: 2,
    },
    {
        peer_kind: 'chat',
        external_chat_id: '70002',
        title: 'Ambient Collectors',
        username: 'ambientclub',
        unread_count: 0,
    },
    {
        peer_kind: 'saved_messages',
        external_chat_id: '70003',
        title: 'Saved Messages',
        username: null,
        unread_count: 0,
    },
    {
        peer_kind: 'channel',
        external_chat_id: '-100999888777',
        title: 'Special Choices Audio',
        username: 'special_choices',
        unread_count: 0,
    },
];
const telegramDialogRequests = [];
let telegramBusy = false;
let musicAccount = '12345';
let musicDocumentsRequests = 0;
let musicStreamUnavailable = true;
let musicStreamReads = 0;
let syncBusyOnce = true;
const syncedMediaChatIds = [];
let galleryItems = [
    {
        id: '13',
        name: 'Pixel.png',
        mime_type: 'image/png',
        size_bytes: String(png.length),
        favorite: false,
        created_at_unix: '1765110000',
        preview_url: '/files/13/preview',
        download_url: '/files/13/download',
    },
    {
        id: '16',
        name: 'Clip.mp4',
        mime_type: 'video/mp4',
        size_bytes: String(videoFixture.stdout.length),
        favorite: true,
        created_at_unix: '1765110100',
        preview_url: '/files/16/preview',
        download_url: '/files/16/download',
    },
];
let managedMode = 'paused';
let managedAllowChannelDrives = false;
let managedAllowInbox = false;
let inboxDrives = [];
let inboxReceipts = [];
let policyPreviews = 0;
let quickState = null;
const quickCode = 'abc12345'.repeat(4);
let channelChallengeState = null;
let channelDrives = [];
const channelCode = 'ROXI-CH-' + 'def98765'.repeat(4);
const server = createServer(async (req, res) => {
    const u = new URL(req.url, 'http://127.0.0.1');
    try {
        if (req.method === 'GET' && ['/directories', '/files/verified'].includes(u.pathname) && catalogLatency)
            await sleep(catalogLatency);
        if (u.pathname === '/icon-192.png') {
            res.writeHead(200, { 'Content-Type': 'image/png' });
            res.end(await readFile(resolve('public/icon-192.png')));
            return;
        }
        if (u.pathname.startsWith('/build/')) {
            const path = resolve(root, u.pathname.slice(7));
            assert.ok(path.startsWith(root + '/'));
            const type =
                { '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css' }[extname(path)] ??
                'application/octet-stream';
            res.writeHead(200, { 'Content-Type': type });
            res.end(await readFile(path));
            return;
        }
        if (
            (authModes.has(u.pathname) ||
                [
                    '/',
                    '/missing-page',
                    '/files',
                    '/search',
                    '/tags/explorer',
                    '/sharing',
                    '/sharing/workspaces',
                    '/storage-network',
                    '/music',
                    '/gallery',
                    '/account',
                    '/admin',
                    '/admin/users',
                ].includes(u.pathname)) &&
            req.method === 'GET'
        ) {
            const responsePage =
                u.pathname === '/admin'
                    ? {
                          ...page(u),
                          component: 'Admin/Dashboard',
                          props: {
                              administrator: true,
                              overview: {
                                  database_ok: true,
                                  database_latency_ms: 2,
                                  users_total: 4,
                                  users_verified: 3,
                                  users_administrators: 1,
                                  users_suspended: 0,
                                  sessions_total: 2,
                                  sessions_authorized: 1,
                                  sessions_pending: 1,
                                  sessions_invalidated: 0,
                                  upload_queued: 1,
                                  upload_active: 0,
                                  upload_retry_waiting: 0,
                                  upload_failed: 0,
                                  upload_completed: 5,
                                  download_queued: 0,
                                  download_ready: 2,
                                  download_failed: 0,
                                  storage_verified_objects: 8,
                                  storage_total_bytes: 1048576,
                                  storage_active_files: 8,
                                  proxies_total: 2,
                                  proxies_enabled: 2,
                                  proxies_recent_probe_failures: 0,
                                  jobs_pending: 0,
                                  jobs_failed: 0,
                                  worker_reserved_jobs: 1,
                                  worker_oldest_pending_age_secs: null,
                                  workflows_active: 0,
                                  workflows_failed: 0,
                                  redis_configured: true,
                                  redis_ok: true,
                                  redis_latency_ms: 3,
                                  spool_path: '/fixture/spool',
                                  spool_reserved_bytes: '1048576',
                                  spool_active_reservations: 2,
                                  spool_disk_total_bytes: '1073741824',
                                  spool_disk_free_bytes: '536870912',
                                  mesh_devices_online: 2,
                                  mesh_transfers_active: 1,
                                  host_load_1m: 0.75,
                                  host_mem_total_bytes: '8589934592',
                                  host_mem_available_bytes: '4294967296',
                                  ...(u.searchParams.get('telemetry') === 'missing'
                                      ? {
                                            host_load_1m: undefined,
                                            host_mem_total_bytes: null,
                                            host_mem_available_bytes: null,
                                            redis_latency_ms: undefined,
                                            worker_oldest_pending_age_secs: undefined,
                                            spool_disk_free_bytes: undefined,
                                        }
                                      : {}),
                                  recent_security_events: [],
                              },
                              audit_logs: [
                                  {
                                      id: '10',
                                      actor_user_id: '1',
                                      target_user_id: '18',
                                      event_type: 'administrator_user_updated',
                                      summary: 'Administrator verified account email',
                                      created_at_unix: '1765110000',
                                  },
                              ],
                          },
                      }
                    : u.pathname === '/admin/users'
                      ? {
                            ...page(u),
                            component: 'Admin/Users',
                            props: {
                                administrator: true,
                                users: [
                                    {
                                        id: '18',
                                        name: 'کاربر نمونه',
                                        email: 'review@example.test',
                                        verified: false,
                                        administrator: false,
                                        current: false,
                                        suspended: false,
                                    },
                                ],
                                next: null,
                            },
                        }
                      : page(u);
            if (u.pathname === '/storage-network') {
                responsePage.component = 'StorageNetwork/Index';
                responsePage.props.network = {
                    providers: [],
                    devices: [],
                    active_pairings: [],
                    transfers: [],
                    clipboard_items: [],
                    s3_connections: [],
                };
            }
            if (req.headers['x-inertia']) {
                send(res, 200, responsePage, { 'X-Inertia': 'true', Vary: 'X-Inertia' });
                return;
            }
            res.writeHead(200, {
                'Content-Type': 'text/html',
                'Content-Security-Policy':
                    "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; script-src 'self';",
            });
            res.end(
                '<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="csrf-token" content="fixture-token">' +
                    app.css.map((c) => '<link rel="stylesheet" href="/build/' + c + '">').join('') +
                    '<script type="module" src="/build/' +
                    app.file +
                    '"></script></head><body><script data-page="app" type="application/json">' +
                    JSON.stringify(responsePage) +
                    '</script><div id="app"></div></body></html>',
            );
            return;
        }
        if (req.method === 'POST' && u.pathname === '/logout') {
            logoutRequests++;
            res.writeHead(303, { Location: '/login' });
            res.end();
            return;
        }
        if (req.method === 'PUT' && u.pathname === '/account/password') {
            accountErrors = { current_password: 'Current password is incorrect.' };
            res.writeHead(303, { Location: '/account' });
            res.end();
            return;
        }
        if (req.method === 'GET' && u.pathname === '/files/quota') {
            quotaRequests++;
            if (quotaFailure) {
                quotaFailure = false;
                send(res, 503, {});
                return;
            }
            if (quotaInvalid) {
                quotaInvalid = false;
                send(res, 200, { ...quotaFixture, remaining_bytes: '0' });
                return;
            }
            send(res, 200, quotaFixture);
            return;
        }
        if (req.method === 'GET' && u.pathname === '/search/results') {
            const spec = JSON.parse(u.searchParams.get('spec'));
            const cursor = u.searchParams.get('cursor');
            searchRequests.push({ spec, cursor });
            if (searchFailure || spec.q === 'error') {
                searchFailure = false;
                send(res, 503, {});
                return;
            }
            if (spec.q === 'none') {
                send(res, 200, { data: [], next_cursor: null });
                return;
            }
            if (cursor === 'next-fixture') {
                send(res, 200, { data: [result('9007199254740993', 'Second result', 'directory')], next_cursor: null });
                return;
            }
            send(res, 200, {
                data: [result('7', 'Notes.txt'), result('8', 'Archive', 'directory')],
                next_cursor: 'next-fixture',
            });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/search/saved') {
            if (savedFailure) {
                savedFailure = false;
                send(res, 503, {});
                return;
            }
            send(res, 200, savedViews);
            return;
        }
        if (req.method === 'DELETE' && /^\/search\/saved\/\d+$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            savedViews = savedViews.filter((item) => item.id !== u.pathname.split('/').at(-1));
            send(res, 200, { deleted: true });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/tags') {
            send(res, 200, { data: tags });
            return;
        }
        if (req.method === 'DELETE' && /^\/tags\/\d+\/aliases$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            const id = u.pathname.split('/')[2];
            const tag = tags.find((t) => t.id === id);
            if (!tag) {
                send(res, 404, {});
                return;
            }
            tag.aliases = tag.aliases.filter(
                (a) =>
                    a.toLowerCase() !==
                    String(body.alias ?? '')
                        .trim()
                        .toLowerCase(),
            );
            send(res, 200, tag);
            return;
        }
        if (req.method === 'DELETE' && /^\/tags\/\d+$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/').at(-1);
            tags = tags.filter((t) => t.id !== id);
            send(res, 200, { deleted: true });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/files/verified' && catalogFailure) {
            catalogFailure = false;
            send(res, 503, {});
            return;
        }
        if (req.method === 'GET' && u.pathname === '/protection/devices') {
            send(res, 200, { data: protectionDevices });
            return;
        }
        if (req.method === 'POST' && u.pathname === '/protection/devices') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            const created = {
                id: String(nextDeviceId++),
                name: String(body.name ?? ''),
                fingerprint: String(body.fingerprint ?? ''),
                public_key_spki: String(body.public_key_spki ?? ''),
                algorithm: 'RSA-OAEP-256',
                status: 'pending_proof',
                challenge_nonce: 'fixture-nonce-1',
                verified_at_unix: null,
                revoked_at_unix: null,
                rotated_from_device_id: null,
            };
            protectionDevices = [created, ...protectionDevices];
            send(res, 201, created);
            return;
        }
        if (req.method === 'POST' && /^\/protection\/devices\/\d+\/verify$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            const found = protectionDevices.find((d) => d.id === id);
            if (!found) {
                send(res, 404, {});
                return;
            }
            found.status = 'active';
            found.challenge_nonce = null;
            found.verified_at_unix = '1765110500';
            send(res, 200, found);
            return;
        }
        if (req.method === 'POST' && /^\/protection\/devices\/\d+\/rotate$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            const found = protectionDevices.find((d) => d.id === id);
            if (!found) {
                send(res, 404, {});
                return;
            }
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            found.status = 'rotated';
            const rotated = {
                id: String(nextDeviceId++),
                name: String(body.name ?? ''),
                fingerprint: String(body.fingerprint ?? ''),
                public_key_spki: String(body.public_key_spki ?? ''),
                algorithm: 'RSA-OAEP-256',
                status: 'pending_proof',
                challenge_nonce: 'fixture-nonce-2',
                verified_at_unix: null,
                revoked_at_unix: null,
                rotated_from_device_id: id,
            };
            protectionDevices = [rotated, ...protectionDevices];
            send(res, 201, rotated);
            return;
        }
        if (req.method === 'DELETE' && /^\/protection\/devices\/\d+$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            const found = protectionDevices.find((d) => d.id === id);
            if (!found) {
                send(res, 404, {});
                return;
            }
            found.status = 'revoked';
            found.revoked_at_unix = '1765110900';
            send(res, 200, found);
            return;
        }
        if (req.method === 'GET' && u.pathname === '/protection/trusted-recipients') {
            send(res, 200, { data: trustedRecipients });
            return;
        }
        if (req.method === 'DELETE' && /^\/protection\/trusted-recipients\/\d+$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            trustedRecipients = trustedRecipients.filter((r) => r.id !== id);
            send(res, 200, { revoked: true });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/sharing/links') {
            send(res, 200, { data: shareLinks });
            return;
        }
        if (req.method === 'POST' && u.pathname === '/sharing/links') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            const created = {
                id: String(nextShareId++),
                target_kind: String(body.target_kind ?? 'file'),
                target_id: String(body.target_id ?? '7'),
                audience: String(body.audience ?? 'public'),
                recipient_user_id: body.recipient_user_id ? String(body.recipient_user_id) : null,
                has_password: Boolean(body.password),
                allow_download: body.allow_download !== false,
                max_downloads: body.max_downloads ?? null,
                download_count: 0,
                expires_at_unix: null,
                revoked_at_unix: null,
            };
            shareLinks = [created, ...shareLinks];
            send(res, 201, { link: created, token: 'share-token-fixture-' + created.id });
            return;
        }
        if (req.method === 'DELETE' && /^\/sharing\/links\/\d+$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            const found = shareLinks.find((l) => l.id === id);
            if (!found) {
                send(res, 404, {});
                return;
            }
            found.revoked_at_unix = '1765111000';
            send(res, 200, found);
            return;
        }
        if (req.method === 'GET' && u.pathname === '/sharing/incoming') {
            send(res, 200, { data: incomingShares });
            return;
        }
        if (req.method === 'POST' && /^\/sharing\/links\/\d+\/save$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            const linkId = u.pathname.split('/')[3];
            send(res, 201, {
                id: '601',
                share_link_id: linkId,
                source_owner_id: '9',
                source_file_id: '77',
                destination_directory_id: body.destination_directory_id ? String(body.destination_directory_id) : null,
                copied_name: String(body.copied_name ?? 'saved-copy'),
                size_bytes: '4096',
                expected_sha256: '11'.repeat(32),
                status: 'queued',
            });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/sharing/requests') {
            send(res, 200, { data: fileRequests });
            return;
        }
        if (req.method === 'POST' && u.pathname === '/sharing/requests') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            const created = {
                id: String(nextRequestId++),
                directory_id: body.directory_id ? String(body.directory_id) : null,
                name: String(body.name ?? 'Request'),
                has_password: Boolean(body.password),
                max_submissions: body.max_submissions ?? null,
                submission_count: 0,
                max_total_bytes: body.max_total_bytes ? String(body.max_total_bytes) : null,
                used_bytes: '0',
                expires_at_unix: null,
                revoked_at_unix: null,
            };
            fileRequests = [created, ...fileRequests];
            send(res, 201, { request: created, token: 'request-token-fixture-' + created.id });
            return;
        }
        if (req.method === 'DELETE' && /^\/sharing\/requests\/\d+$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            const found = fileRequests.find((r) => r.id === id);
            if (!found) {
                send(res, 404, {});
                return;
            }
            found.revoked_at_unix = '1765111000';
            send(res, 200, found);
            return;
        }
        if (req.method === 'GET' && /^\/sharing\/requests\/\d+\/submissions$/.test(u.pathname)) {
            send(res, 200, {
                data: [
                    {
                        id: '701',
                        filename: 'invoice-dec.pdf',
                        size_bytes: '2048',
                        sha256: 'ab'.repeat(32),
                        submitted_by_user_id: null,
                        created_at_unix: '1765110000',
                    },
                ],
            });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/workspaces') {
            send(res, 200, { data: workspaceList });
            return;
        }
        if (req.method === 'POST' && u.pathname === '/workspaces') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            const created = {
                id: '802',
                name: String(body.name ?? 'New Workspace'),
                description: String(body.description ?? ''),
                encrypted: Boolean(body.encrypted),
                role: 'owner',
                unread_count: 0,
            };
            workspaceList = [created, ...workspaceList];
            send(res, 201, created);
            return;
        }
        if (req.method === 'GET' && /^\/workspaces\/\d+$/.test(u.pathname)) {
            send(res, 200, workspaceDetail);
            return;
        }
        if (req.method === 'POST' && /^\/workspaces\/\d+\/comments$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            const c = {
                id: '902',
                file_id: body.file_id ? String(body.file_id) : null,
                author_user_id: '7',
                body: String(body.body ?? ''),
                created_at_unix: '1765110600',
            };
            workspaceDetail = { ...workspaceDetail, comments: [c, ...workspaceDetail.comments] };
            send(res, 201, c);
            return;
        }
        if (req.method === 'POST' && /^\/workspaces\/\d+\/read$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            workspaceDetail = { ...workspaceDetail, unread_count: 0 };
            workspaceList = workspaceList.map((w) => ({ ...w, unread_count: 0 }));
            send(res, 200, { last_read_activity_id: '951' });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/media/tracks') {
            const favOnly = u.searchParams.get('favorite') === 'true';
            const rows = favOnly ? mediaTracks.filter((t) => t.favorite) : mediaTracks;
            send(res, 200, { data: rows, total: rows.length, page: 1, per_page: 50, has_more: false });
            return;
        }
        if (req.method === 'PATCH' && /^\/media\/tracks\/\d+\/preferences$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            mediaTracks = mediaTracks.map((t) => (t.id === id ? { ...t, favorite: Boolean(body.favorite) } : t));
            send(
                res,
                200,
                mediaTracks.find((t) => t.id === id),
            );
            return;
        }
        if (req.method === 'GET' && u.pathname === '/media/playlists') {
            send(res, 200, { data: mediaPlaylists });
            return;
        }
        if (req.method === 'GET' && /^\/media\/playlists\/\d+$/.test(u.pathname)) {
            send(res, 200, {
                playlist: mediaPlaylists[0],
                role: 'owner',
                followed_by_actor: false,
                liked_by_actor: false,
                tracks: mediaTracks,
            });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/media/stats') {
            send(res, 200, {
                total_plays: 3,
                total_listened_seconds: 410,
                unique_tracks_played: 1,
                shared_plays: 0,
                shared_listened_seconds: 0,
                completed_plays: 2,
                skipped_plays: 0,
                completion_rate_pct: 67,
                top_tracks: mediaTracks,
            });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/media/gallery') {
            const k = u.searchParams.get('kind');
            const fav = u.searchParams.get('favorite') === 'true';
            const q = (u.searchParams.get('q') ?? '').trim().toLowerCase();
            let rows = galleryItems;
            if (k === 'image') rows = rows.filter((x) => x.mime_type.startsWith('image/'));
            if (k === 'video') rows = rows.filter((x) => x.mime_type.startsWith('video/'));
            if (fav) rows = rows.filter((x) => x.favorite);
            if (q) rows = rows.filter((x) => x.name.toLowerCase().includes(q));
            send(res, 200, { data: rows, total: rows.length, page: 1, per_page: 48, has_more: false });
            return;
        }
        if (u.pathname === '/admin/managed-telegram-accounts' && req.method === 'GET') {
            return send(res, 200, [
                {
                    id: '47',
                    session_id: '42',
                    telegram_account_id: '12345',
                    state: managedMode,
                    label: 'Dedicated fixture',
                    username: 'roxi_fixture',
                    username_verified: false,
                    healthy: true,
                    quota_mib: 1024,
                    max_file_mib: 64,
                    max_users: 50,
                    allow_channel_drives: managedAllowChannelDrives,
                    allow_inbox: managedAllowInbox,
                },
            ]);
        }
        if (u.pathname === '/admin/managed-telegram-accounts/47' && req.method === 'PATCH') {
            if (req.headers.precognition === 'true') {
                policyPreviews++;
                res.writeHead(204, { Precognition: 'true', 'Precognition-Success': 'true' });
                return res.end();
            }
            let raw = '';
            for await (const data of req) raw += data;
            const parsed = JSON.parse(raw);
            managedMode = parsed.state;
            managedAllowChannelDrives = Boolean(parsed.allow_channel_drives);
            managedAllowInbox = Boolean(parsed.allow_inbox);
            return send(res, 200, {
                state: managedMode,
                allow_channel_drives: managedAllowChannelDrives,
                allow_inbox: managedAllowInbox,
            });
        }
        if (u.pathname === '/account/telegram-channel-drives' && req.method === 'GET') {
            return send(res, 200, {
                paired: quickState === 'paired',
                channel_drives_allowed: managedAllowChannelDrives,
                service_username: 'roxi_fixture',
                active_challenge: channelChallengeState
                    ? {
                          id: '33',
                          label: 'Archive Vault',
                          state: channelChallengeState,
                          channel_chat_id: channelChallengeState === 'issued' ? null : '-1007778889991',
                          channel_title: channelChallengeState === 'issued' ? null : 'My Private Archive',
                          owner_verified: channelChallengeState !== 'issued',
                          service_rights_verified: channelChallengeState !== 'issued',
                          channel_private_verified: channelChallengeState !== 'issued',
                      }
                    : null,
                drives: channelDrives,
            });
        }
        if (u.pathname === '/account/telegram-channel-drives/challenges' && req.method === 'POST') {
            if (req.headers.precognition === 'true') {
                res.writeHead(204, { Precognition: 'true', 'Precognition-Success': 'true' });
                return res.end();
            }
            channelChallengeState = 'issued';
            return send(res, 201, {
                id: '33',
                label: 'Archive Vault',
                service_username: 'roxi_fixture',
                code: channelCode,
                quota_mib: 1024,
                max_file_mib: 64,
            });
        }
        if (u.pathname === '/account/telegram-channel-drives/challenges/33/confirm' && req.method === 'POST') {
            let raw = '';
            for await (const data of req) raw += data;
            if (channelChallengeState !== 'observed' || JSON.parse(raw).channel_chat_id !== '-1007778889991') {
                return send(res, 409, {});
            }
            channelChallengeState = null;
            const drive = {
                id: '98',
                label: 'Archive Vault',
                destination_chat_id: '-1007778889991',
                destination_title: 'My Private Archive',
                state: 'active',
                permission_loss_reason: null,
                recovery_requested: false,
                rights_verified_at_unix: '1765110200',
                quota_mib: 1024,
                max_file_mib: 64,
                used_bytes: '0',
                transfers_enabled: true,
            };
            channelDrives = [drive];
            return send(res, 200, drive);
        }
        if (u.pathname === '/account/telegram-channel-drives/challenges/33' && req.method === 'DELETE') {
            channelChallengeState = null;
            res.writeHead(204);
            return res.end();
        }
        if (u.pathname === '/account/telegram-channel-drives/98/recover' && req.method === 'POST') {
            channelDrives = channelDrives.map((d) => (d.id === '98' ? { ...d, recovery_requested: true } : d));
            return send(res, 200, channelDrives[0]);
        }
        if (u.pathname === '/account/telegram-channel-drives/98' && req.method === 'DELETE') {
            channelDrives = [];
            res.writeHead(204);
            return res.end();
        }
        if (u.pathname === '/account/telegram-inbox' && req.method === 'GET') {
            return send(res, 200, {
                inbox_allowed: managedAllowInbox,
                drives: inboxDrives,
                receipts: inboxReceipts,
            });
        }
        if (u.pathname === '/account/telegram-inbox/drives/97' && req.method === 'PATCH') {
            let raw = '';
            for await (const data of req) raw += data;
            const parsed = JSON.parse(raw);
            inboxDrives = inboxDrives.map((d) =>
                d.id === '97' ? { ...d, inbox_enabled: Boolean(parsed.inbox_enabled) } : d,
            );
            return send(res, 200, inboxDrives[0]);
        }
        if (u.pathname === '/account/telegram-inbox/receipts/502/retry' && req.method === 'POST') {
            inboxReceipts = inboxReceipts.map((r) =>
                r.id === '502' ? { ...r, state: 'pending', failure_reason: null } : r,
            );
            return send(
                res,
                200,
                inboxReceipts.find((r) => r.id === '502'),
            );
        }
        if (u.pathname === '/account/telegram-pairings') {
            if (req.method === 'POST') {
                quickState = 'issued';
                return send(res, 201, {
                    id: '22',
                    username: 'roxi_fixture',
                    code: quickCode,
                    quota_mib: 8192,
                    max_file_mib: 1024,
                });
            }
            return send(res, 200, {
                id: quickState ? '22' : null,
                state: quickState,
                username: 'roxi_fixture',
                peer_id: quickState === 'issued' ? null : '71623',
                drive_id: quickState === 'paired' ? '97' : null,
            });
        }
        if (u.pathname === '/account/telegram-pairings/22/confirm' && req.method === 'POST') {
            let raw = '';
            for await (const data of req) raw += data;
            if (quickState !== 'observed' || JSON.parse(raw).peer_id !== '71623') return send(res, 409, {});
            quickState = 'paired';
            return send(res, 200, {
                id: '22',
                state: quickState,
                username: 'roxi_fixture',
                peer_id: '71623',
                drive_id: '97',
            });
        }
        if (req.method === 'GET' && u.pathname === '/account/telegram-connections') {
            send(res, 200, {
                live_auth_enabled: true,
                is_admin: true,
                connections: [
                    {
                        id: '42',
                        kind: 'personal',
                        label: 'Personal account #42',
                        state: 'authorized',
                        account_id: '12345',
                        home_dc: 2,
                        in_use: true,
                        is_default: true,
                        destination_kind: 'saved_messages',
                        destination_chat_id: null,
                        destination_title: null,
                        quota_bytes: null,
                        used_bytes: '0',
                        max_upload_bytes: null,
                        shared_enabled: false,
                        proxy_id: null,
                        authentication_required: false,
                        dc_migration_required: false,
                    },
                ],
                drives: [],
                shared_with_me: [],
                invites: [],
                grants: [],
            });
            return;
        }
        if (req.method === 'GET' && /^\/account\/telegram-connections\/\d+\/dialogs$/.test(u.pathname)) {
            telegramDialogRequests.push(u.search);
            if (telegramBusy) {
                send(res, 409, { message: 'Telegram connection is currently busy in another process.' });
                return;
            }
            const q = (u.searchParams.get('q') ?? '').trim().toLowerCase().replace(/^@+/, '');
            const offset = Math.max(0, Number(u.searchParams.get('offset') ?? '0') || 0);
            const allRows = q
                ? telegramDialogsFixture.filter(
                      (d) =>
                          d.title.toLowerCase().includes(q) ||
                          (d.username && d.username.toLowerCase().includes(q)) ||
                          d.external_chat_id.toLowerCase().includes(q),
                  )
                : telegramDialogsFixture;
            const pageSize = q ? 200 : 3;
            const rows = allRows.slice(offset, offset + pageSize);
            send(res, 200, {
                data: rows,
                total: allRows.length,
                offset,
                limit: pageSize,
                has_more: offset + rows.length < allRows.length,
            });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/media/telegram-connections') {
            return send(res, 200, {
                data: [{ id: '42', account_id: musicAccount, label: 'Personal account #42', is_default: true }],
            });
        }
        if (req.method === 'GET' && u.pathname === '/telegram/documents') {
            musicDocumentsRequests++;
            send(res, 200, {
                data: [
                    {
                        id: '8801',
                        session_id: '42',
                        filename: 'Radio Test.wav',
                        chat_title: 'Synth Radio',
                        size_bytes: 48000,
                        media_kind: 'audio',
                        imported_file_id: null,
                    },
                ],
            });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/media/chats') {
            send(res, 200, { data: mediaChats });
            return;
        }
        if (req.method === 'POST' && u.pathname === '/media/chats') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            let chat = mediaChats.find((c) => c.external_chat_id === String(body.external_chat_id ?? ''));
            if (!chat) {
                chat = {
                    id: String(mediaChatNextId++),
                    session_id: body.session_id ? String(body.session_id) : null,
                    peer_kind: String(body.peer_kind ?? 'chat'),
                    external_chat_id: String(body.external_chat_id ?? ''),
                    title: String(body.title ?? ''),
                    username: body.username ? String(body.username) : null,
                    last_synced_message_id: 0,
                    synced_track_count: 0,
                    last_synced_at_unix: null,
                };
                mediaChats = [...mediaChats, chat];
            }
            send(res, 200, chat);
            return;
        }
        if (req.method === 'POST' && /^\/media\/chats\/\d+\/sync-live$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            if (syncBusyOnce) {
                syncBusyOnce = false;
                return send(res, 409, { message: 'Telegram connection is currently busy in another process.' });
            }
            syncedMediaChatIds.push(id);
            if (!mediaTracks.some((track) => track.id === '1002')) {
                mediaTracks.push({
                    ...mediaTracks[0],
                    id: '1002',
                    file_id: null,
                    telegram_document_id: '8801',
                    source_kind: 'chat',
                    title: 'Radio Test',
                    favorite: false,
                });
            }
            mediaChats = mediaChats.map((c) =>
                c.id === id
                    ? {
                          ...c,
                          last_synced_message_id: 50,
                          synced_track_count: c.synced_track_count + 2,
                          last_synced_at_unix: '1765110000',
                      }
                    : c,
            );
            const chat = mediaChats.find((c) => c.id === id);
            send(res, 200, { chat, inserted: 2, duplicates_skipped: 0, skipped_before_cursor: 0 });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/files/offline-owner') {
            send(res, 200, { owner: offlineOwner });
            return;
        }
        const parent = u.searchParams.get('directory'),
            trash = u.searchParams.get('trash') === '1';
        if (u.pathname === '/files/7/download' && ['GET', 'HEAD'].includes(req.method)) {
            browserDownloadRequests++;
            res.writeHead(200, {
                'Content-Type': 'text/plain',
                'Content-Length': String(browserDownload.length),
                'Content-Disposition': 'attachment; filename="' + files.find((f) => f.id === '7').name + '"',
                'Cache-Control': 'private, no-store',
            });
            res.end(req.method === 'HEAD' ? undefined : browserDownload);
            return;
        }
        if (u.pathname === '/files/14/playback-feedback' && req.method === 'POST') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            assert.ok([null, '1'].includes(u.searchParams.get('version')));
            let body = '';
            for await (const chunk of req) body += chunk;
            playbackReports.push(JSON.parse(body));
            res.writeHead(204);
            res.end();
            return;
        }
        if (u.pathname === '/telegram/documents/8801/stream') {
            musicStreamReads++;
            if (musicStreamUnavailable)
                return send(res, 409, { message: 'Telegram connection is currently busy in another process.' });
            res.writeHead(200, { 'Content-Type': 'audio/wav', 'Content-Length': String(wave.length) });
            return res.end(wave);
        }
        const previewMatch = u.pathname.match(/^\/files\/(\d+)\/(preview|preview-text|download-status|download)$/);
        if (previewMatch && previews.has(previewMatch[1]) && ['HEAD', 'GET'].includes(req.method)) {
            const [, id, action] = previewMatch,
                p = previews.get(id);
            if (action === 'download-status') {
                send(res, 200, {
                    state: prepared.has(id) ? 'local' : 'missing',
                    confirmed_bytes: prepared.has(id) ? String(p.bytes.length) : '0',
                    total_bytes: String(p.bytes.length),
                });
                return;
            }
            if (!prepared.has(id)) {
                send(res, 503, {});
                return;
            }
            if (action === 'preview-text') {
                send(res, 200, { text: unsafeText });
                return;
            }
            const headers = {
                'Content-Type':
                    action === 'download'
                        ? 'application/octet-stream'
                        : p.mime === 'application/mp4'
                          ? 'video/mp4'
                          : p.mime,
                'Content-Length': String(p.bytes.length),
                'Content-Disposition': 'inline',
                'X-Content-Type-Options': 'nosniff',
                'Content-Security-Policy': "sandbox; default-src 'none'; frame-ancestors 'self'",
                'Cross-Origin-Resource-Policy': 'same-origin',
                ...(musicAware && id === '14' ? { 'X-Roxi-Music-Aware': '1' } : {}),
            };
            const match = req.headers.range?.match(/^bytes=(\d+)-(\d*)$/);
            if (req.method === 'GET' && match) {
                const start = Number(match[1]),
                    end = match[2] ? Math.min(Number(match[2]), p.bytes.length - 1) : p.bytes.length - 1;
                if (start >= p.bytes.length || end < start) {
                    res.writeHead(416, { 'Content-Range': 'bytes */' + p.bytes.length });
                    res.end();
                    return;
                }
                res.writeHead(206, {
                    ...headers,
                    'Accept-Ranges': 'bytes',
                    'Content-Range': 'bytes ' + start + '-' + end + '/' + p.bytes.length,
                    'Content-Length': String(end - start + 1),
                });
                res.end(p.bytes.subarray(start, end + 1));
            } else {
                res.writeHead(200, { ...headers, 'Accept-Ranges': 'bytes' });
                res.end(req.method === 'HEAD' ? undefined : p.bytes);
            }
            return;
        }
        if (req.method === 'GET' && u.pathname === '/files/7/versions') {
            send(res, 200, {
                current_version: 2,
                trashed: false,
                versions: [
                    {
                        number: 2,
                        original_name: 'Notes.txt',
                        mime_type: 'text/plain',
                        size_bytes: '9007199254740993',
                        sha256: '0'.repeat(64),
                        created_at_unix: '1796380000',
                    },
                    {
                        number: 1,
                        original_name: 'Original.txt',
                        mime_type: 'text/plain',
                        size_bytes: '12',
                        sha256: '1'.repeat(64),
                        created_at_unix: '1796370000',
                    },
                ],
            });
            return;
        }
        if (req.method === 'GET') {
            if (u.pathname === '/admin/mesh-qos') {
                send(res, 200, meshQosSnapshot, { 'Cache-Control': 'private, no-store' });
                return;
            }
            const propMatch = u.pathname.match(/^\/files\/(\d+)\/properties$/);
            if (propMatch) {
                send(res, 200, properties(propMatch[1]));
                return;
            }
            if (u.pathname === '/files/deletion-requests') {
                send(res, 200, { data: deletionRequests, next_cursor: null });
                return;
            }
            if (u.pathname === '/directories' || u.pathname === '/files/verified') {
                const globalTrash = trash && u.searchParams.get('trash_scope') === 'all';
                const locationOf = (parentId) => {
                    const path = [];
                    const visited = new Set();
                    while (parentId !== null) {
                        if (visited.has(parentId) || visited.size >= 64) return null;
                        visited.add(parentId);
                        const parent = folders.find((f) => f.id === parentId && !f.trashed);
                        if (!parent) return null;
                        path.unshift(parent.name);
                        parentId = parent.parent_id;
                    }
                    return '/' + path.join('/');
                };
                const data = globalTrash
                    ? (u.pathname === '/directories' ? folders : files)
                          .filter((f) => f.trashed)
                          .map((f) => ({
                              ...f,
                              original_location: locationOf(
                                  u.pathname === '/directories' ? f.parent_id : f.directory_id,
                              ),
                          }))
                          .filter((f) => f.original_location !== null)
                    : u.pathname === '/directories'
                      ? folders.filter((f) => f.parent_id === parent && f.trashed === trash)
                      : u.searchParams.get('collection')
                        ? files.filter(
                              (f) =>
                                  !f.trashed &&
                                  (u.searchParams.get('collection') !== 'favorites' || f.favorite) &&
                                  (u.searchParams.get('collection') !== 'duplicates' ||
                                      files.some(
                                          (other) =>
                                              other.id !== f.id &&
                                              !other.trashed &&
                                              other.sha256 === f.sha256 &&
                                              other.size_bytes === f.size_bytes,
                                      )),
                          )
                        : files.filter((f) => f.directory_id === parent && f.trashed === trash);
                const before = u.searchParams.get('before');
                const perPage = Number(u.searchParams.get('per_page') || '50') || 50;
                const pageParam = u.searchParams.get('page');
                const page = pageParam ? Number(pageParam) : null;
                const ordered =
                    globalTrash || page !== null || perPage !== 50
                        ? data
                              .filter((f) => !before || BigInt(f.id) < BigInt(before))
                              .sort((a, b) => (BigInt(a.id) > BigInt(b.id) ? -1 : 1))
                        : data;
                const total = ordered.length;
                const start = page !== null && page >= 1 ? (page - 1) * perPage : 0;
                const visible =
                    page !== null && page >= 1
                        ? ordered.slice(start, start + perPage)
                        : globalTrash || perPage !== 50
                          ? ordered.slice(0, perPage)
                          : ordered;
                const moreCursor = start + visible.length < total ? (visible.at(-1)?.id ?? null) : null;
                send(res, 200, {
                    data:
                        u.pathname === '/files/verified'
                            ? visible.map((f) => ({ ...f, metadata_revision: properties(f.id).metadata_revision }))
                            : visible,
                    next_cursor: page === null && (globalTrash || perPage !== 50) ? moreCursor : null,
                    total,
                    per_page: perPage,
                    ...(page !== null ? { page } : {}),
                });
                return;
            }
            const match = u.pathname.match(/^\/directories\/(\d+)\/breadcrumbs$/);
            if (match) {
                const data = [];
                let id = match[1];
                while (id) {
                    const f = folders.find((f) => f.id === id);
                    if (!f) break;
                    data.unshift({ id: f.id, name: f.name });
                    id = f.parent_id;
                }
                send(res, 200, { data });
                return;
            }
            if (u.pathname === '/favicon.ico') {
                res.writeHead(204);
                res.end();
                return;
            }
        }
        if (req.method === 'POST' || req.method === 'PATCH') {
            let raw = '';
            for await (const chunk of req) raw += chunk;
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const body = raw ? JSON.parse(raw) : null;
            if (!u.pathname.startsWith('/search/saved') && !u.pathname.startsWith('/tags')) {
                requests.push({ path: u.pathname, body });
            }
            if (failNext) {
                failNext = false;
                send(res, 409, {});
                return;
            }
            if (u.pathname === '/admin/mesh-qos' && req.method === 'PATCH') {
                assert.equal(body.password, 'fixture-current-password');
                assert.equal(body.revision, meshQosSnapshot.policy.revision);
                const { password, ...policy } = body;
                meshQosUpdates.push({ ...policy, password_present: Boolean(password) });
                meshQosSnapshot = {
                    ...meshQosSnapshot,
                    sampled_at: Math.floor(Date.now() / 1000),
                    policy: { ...policy, revision: policy.revision + 1 },
                };
                send(res, 200, meshQosSnapshot.policy);
                return;
            }
            if (u.pathname === '/tags' && req.method === 'POST') {
                const created = {
                    id: String(nextTagId++),
                    parent_id: body.parent_id ? String(body.parent_id) : null,
                    name: String(body.name).trim(),
                    category: body.category ? String(body.category).trim() : null,
                    color: body.color ? String(body.color).trim() : null,
                    aliases: [],
                    item_count: 0,
                };
                tags = [...tags, created];
                send(res, 201, created);
                return;
            }
            if (u.pathname === '/tags/cleanup-duplicates' && req.method === 'POST') {
                send(res, 200, { merged_tags: 0, reassigned_items: 0 });
                return;
            }
            const tagAliasPost = u.pathname.match(/^\/tags\/(\d+)\/aliases$/);
            if (tagAliasPost && req.method === 'POST') {
                const tag = tags.find((t) => t.id === tagAliasPost[1]);
                if (!tag) {
                    send(res, 404, {});
                    return;
                }
                const alias = String(body.alias ?? '').trim();
                if (!tag.aliases.includes(alias)) tag.aliases = [...tag.aliases, alias];
                send(res, 200, tag);
                return;
            }
            const tagMergePost = u.pathname.match(/^\/tags\/(\d+)\/merge$/);
            if (tagMergePost && req.method === 'POST') {
                const source = tags.find((t) => t.id === tagMergePost[1]);
                const target = tags.find((t) => t.id === String(body.target_id));
                if (!source || !target) {
                    send(res, 404, {});
                    return;
                }
                target.aliases = Array.from(new Set([...target.aliases, source.name, ...source.aliases]));
                target.item_count += source.item_count;
                tags = tags.filter((t) => t.id !== source.id);
                send(res, 200, target);
                return;
            }
            const tagPatch = u.pathname.match(/^\/tags\/(\d+)$/);
            if (tagPatch && req.method === 'PATCH') {
                const tag = tags.find((t) => t.id === tagPatch[1]);
                if (!tag) {
                    send(res, 404, {});
                    return;
                }
                if (body.name !== undefined) tag.name = String(body.name).trim();
                if (body.category !== undefined) tag.category = body.category;
                if (body.color !== undefined) tag.color = body.color;
                if (body.parent_id !== undefined) tag.parent_id = body.parent_id ? String(body.parent_id) : null;
                send(res, 200, tag);
                return;
            }
            if (u.pathname === '/search/saved' || /^\/search\/saved\/\d+$/.test(u.pathname)) {
                const definition = JSON.parse(body.definition);
                assert.equal(definition.version, 1);
                const id = req.method === 'POST' ? String(nextSavedView++) : u.pathname.split('/').at(-1);
                savedViews = [
                    ...savedViews.filter((item) => item.id !== id),
                    { id, name: body.name, kind: body.kind, definition },
                ];
                send(res, 200, { saved: true });
                return;
            }
            if (u.pathname === '/files/bulk-metadata') {
                if (body.items.some((i) => properties(i.id).metadata_revision !== i.revision)) {
                    send(res, 409, {});
                    return;
                }
                for (const i of body.items) {
                    const old = properties(i.id);
                    const metadata = { ...old.custom_metadata };
                    if (body.action === 'remove') delete metadata[body.key];
                    else metadata[body.key] = body.value;
                    metadataById.set(i.id, {
                        custom_metadata: metadata,
                        metadata_revision: String(BigInt(old.metadata_revision) + 1n),
                    });
                }
                send(res, 200, { updated: body.items.length });
                return;
            }
            const favMatch = u.pathname.match(/^\/files\/(\d+)\/favorite$/);
            if (favMatch) {
                files.find((f) => f.id === favMatch[1]).favorite = body.favorite;
                send(res, 200, properties(favMatch[1]));
                return;
            }
            const metaMatch = u.pathname.match(/^\/files\/(\d+)\/metadata$/);
            if (metaMatch) {
                const id = metaMatch[1];
                const old = properties(id);
                if (body.revision !== old.metadata_revision) {
                    send(res, 409, {});
                    return;
                }
                metadataById.set(id, {
                    custom_metadata: Object.fromEntries(body.entries.map((e) => [e.key, e.value])),
                    metadata_revision: String(BigInt(old.metadata_revision) + 1n),
                });
                send(res, 200, properties(id));
                return;
            }
            if (u.pathname === '/files/7/versions') {
                assert.deepEqual(body, { expected_version: 2, restore_version: 1 });
                files.find((f) => f.id === '7').current_version = 3;
                send(res, 200, { current_version: 3, trashed: false, versions: [] });
                return;
            }
            if (u.pathname === '/files/bulk') {
                for (const item of body.items) {
                    const record = (item.kind === 'directory' ? folders : files).find((f) => f.id === item.id);
                    assert.ok(record);
                    if (body.action === 'move')
                        record[item.kind === 'directory' ? 'parent_id' : 'directory_id'] = body.parent_id;
                    else if (body.action === 'trash') record.trashed = true;
                    else if (body.action === 'restore') record.trashed = false;
                    else if (body.action === 'copy') {
                        const copy = {
                            ...record,
                            id: String(nextId++),
                            [item.kind === 'directory' ? 'parent_id' : 'directory_id']: body.parent_id,
                        };
                        (item.kind === 'directory' ? folders : files).push(copy);
                    }
                }
                send(res, 200, { data: [] });
                return;
            }
            if (u.pathname === '/files/purge') {
                assert.equal(body.confirmation, 'PERMANENTLY_DELETE');
                for (const item of body.items) {
                    if (item.kind === 'file') files = files.filter((f) => f.id !== item.id);
                    else folders = folders.filter((f) => f.id !== item.id);
                }
                deletionRequests.push({
                    object_id: '77',
                    size_bytes: '9007199254740993',
                    state: 'pending_provider_deletion',
                });
                send(res, 200, {
                    deleted_files: 1,
                    deleted_directories: 0,
                    objects_pending_provider_deletion: 1,
                    provider_deletion_confirmed: false,
                });
                return;
            }
            if (u.pathname === '/files/12/download-status') {
                prepared.add('12');
                send(res, 200, {
                    state: 'ready',
                    confirmed_bytes: String(previews.get('12').bytes.length),
                    total_bytes: String(previews.get('12').bytes.length),
                });
                return;
            }
            if (u.pathname.endsWith('/download-status')) {
                send(res, 200, {
                    state: 'ready',
                    confirmed_bytes: '9007199254740993',
                    total_bytes: '9007199254740993',
                });
                return;
            }
            const copy = u.pathname.match(/^\/files\/(\d+)\/copy$/);
            if (copy) {
                files.push({
                    ...files.find((f) => f.id === copy[1]),
                    id: String(nextId++),
                    name: body.name,
                    directory_id: body.parent_id,
                });
                send(res, 201, { id: String(nextId - 1) });
                return;
            }
            const m = u.pathname.match(/^\/files\/(\d+)$/);
            if (m && body.action === 'rename') {
                files.find((f) => f.id === m[1]).name = body.name;
                res.writeHead(204);
                res.end();
                return;
            }
        }
        send(res, 404, {});
    } catch (error) {
        console.error(error);
        send(res, 500, {});
    }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const base = 'http://127.0.0.1:' + server.address().port;
const temp = await mkdtemp(join(tmpdir(), 'roxifile-browser-'));
const downloadPath = join(temp, 'downloads');
await mkdir(downloadPath);
const profile = join(temp, 'profile');
const child = spawn(
    process.env.CHROMIUM ?? 'chromium',
    [
        '--headless',
        '--disable-gpu',
        '--disable-dev-shm-usage',
        '--no-first-run',
        '--no-default-browser-check',
        '--disable-background-networking',
        '--remote-debugging-address=127.0.0.1',
        '--remote-debugging-port=0',
        '--user-data-dir=' + profile,
        '--window-size=1280,900',
        'about:blank',
    ],
    { stdio: ['ignore', 'ignore', 'pipe'] },
);
let stderr = '';
child.stderr.on('data', (d) => {
    stderr = (stderr + d).slice(-4096);
});
let ws;
try {
    let port;
    for (let i = 0; i < 100; i++) {
        try {
            port = (await readFile(join(profile, 'DevToolsActivePort'), 'utf8')).split('\n')[0];
            break;
        } catch {
            if (child.exitCode !== null) throw new Error(stderr);
            await sleep(100);
        }
    }
    assert.ok(port, 'Chromium debugger did not start');
    const tabs = await (await fetch('http://127.0.0.1:' + port + '/json/list')).json();
    ws = new WebSocket(tabs.find((t) => t.type === 'page').webSocketDebuggerUrl);
    await new Promise((ok, fail) => {
        ws.addEventListener('open', ok, { once: true });
        ws.addEventListener('error', fail, { once: true });
    });
    const pending = new Map();
    let sequence = 0;
    const runtimeErrors = [];
    const browserDownloads = [];
    const completedDownloadIds = new Set();
    ws.addEventListener('message', (e) => {
        const msg = JSON.parse(e.data);
        if (msg.id) {
            const p = pending.get(msg.id);
            pending.delete(msg.id);
            if (msg.error) p?.reject(Error(JSON.stringify(msg.error)));
            else p?.resolve(msg.result);
        }
        if (msg.method === 'Runtime.exceptionThrown')
            runtimeErrors.push(
                msg.params.exceptionDetails.text + ' ' + (msg.params.exceptionDetails.exception?.description ?? ''),
            );
        if (msg.method === 'Browser.downloadWillBegin') browserDownloads.push(msg.params);
        if (msg.method === 'Browser.downloadProgress' && msg.params.state === 'completed')
            completedDownloadIds.add(msg.params.guid);
    });
    function cdp(method, params = {}) {
        return new Promise((resolve, reject) => {
            const id = ++sequence;
            pending.set(id, { resolve, reject });
            ws.send(JSON.stringify({ id, method, params }));
        });
    }
    await cdp('Browser.setDownloadBehavior', {
        behavior: 'allow',
        downloadPath,
        eventsEnabled: true,
    });
    async function evaluate(expression, userGesture = false) {
        const r = await cdp('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true, userGesture });
        if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
        return r.result.value;
    }
    async function wait(expression) {
        for (let i = 0; i < 100; i++) {
            if (await evaluate(expression)) return;
            await sleep(100);
        }
        throw Error(
            'Timed out: ' +
                expression +
                '\n' +
                (await evaluate('document.body.innerText')) +
                '\n' +
                runtimeErrors.join('\n'),
        );
    }
    const row = (key) => 'document.querySelector(' + JSON.stringify('tr[data-entry="' + key + '"]') + ')';
    const clickRow = (key, opts = {}) =>
        wait(
            '(()=>{const row=' +
                row(key) +
                ';if(!row?.cells[1])return false;row.cells[1].dispatchEvent(new MouseEvent("click",' +
                JSON.stringify({ bubbles: true, ...opts }) +
                '));return true;})()',
        );
    const count = () => evaluate('document.querySelectorAll("tr[aria-selected=true]").length');
    const button = async (text, scope = 'document') => {
        if (text === 'فارسی' || text === 'English')
            return chooseLocale({ evaluate, wait }, text === 'فارسی' ? 'fa' : 'en');
        const target =
            'Array.from(' +
            scope +
            '.querySelectorAll("button")).find(b=>b.textContent.trim()===' +
            JSON.stringify(text) +
            ')';
        if (await evaluate('!!(' + target + ')')) return evaluate(target + '.click()');
        await evaluate(`document.querySelector('[aria-label="File tools"], [aria-label="ابزارهای فایل"]').click()`);
        await wait(
            `Array.from(document.querySelectorAll('[role="menuitem"]')).some(item => item.textContent.trim() === ${JSON.stringify(text)})`,
        );
        await evaluate(
            `Array.from(document.querySelectorAll('[role="menuitem"]')).find(item => item.textContent.trim() === ${JSON.stringify(text)}).click()`,
        );
    };
    const press = (key, opts = {}) =>
        evaluate(
            '(document.activeElement||document.body).dispatchEvent(new KeyboardEvent("keydown",' +
                JSON.stringify({ key, bubbles: true, cancelable: true, ...opts }) +
                '))',
        );
    const input = (selector, value) =>
        evaluate(
            '(()=>{const e=document.querySelector(' +
                JSON.stringify(selector) +
                ');Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(e,' +
                JSON.stringify(value) +
                ');e.dispatchEvent(new Event("input",{bubbles:true}));})()',
        );
    await cdp('Runtime.enable');
    await cdp('Page.enable');
    await cdp('Page.navigate', { url: base + '/files' });
    await wait(row('file:9007199254740993') + '!==null');
    await button('Upload');
    await wait(
        'document.querySelector("[data-transfer-slot] aside > button").getAttribute("aria-expanded") === "true"',
    );
    assert.equal(
        await evaluate(
            'document.querySelector("[data-shell-content]").getBoundingClientRect().bottom <= document.querySelector("[data-transfer-slot]").getBoundingClientRect().top',
        ),
        true,
    );
    await evaluate('document.querySelector("[data-transfer-slot] aside > button").click()');
    await button('New folder');
    await wait('!!document.querySelector("dialog[open] input")');
    await button('Cancel', 'document.querySelector("dialog")');
    await wait('!document.querySelector("dialog")');
    catalogFailure = true;
    await button('Refresh');
    await wait('document.querySelector("main [role=alert]")?.innerText.includes("503")');
    assert.equal(
        await evaluate(row('file:9007199254740993') + '!==null'),
        true,
        'refresh error preserves the current file rows',
    );
    await button('Refresh');
    await wait(row('file:9007199254740993') + '!==null');
    const catalogDesktop = join(temp, 'catalog-desktop.png');
    await writeFile(
        catalogDesktop,
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await wait('innerWidth === 390');
    assert.equal(
        await evaluate(
            'document.querySelector("table").parentElement.scrollWidth <= document.querySelector("table").parentElement.clientWidth',
        ),
        true,
    );
    assert.equal(
        await evaluate('getComputedStyle(document.querySelector("thead th:nth-child(3)")).display === "none"'),
        true,
    );
    await writeFile(
        join(temp, 'catalog-mobile.png'),
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
    await cdp('Emulation.clearDeviceMetricsOverride');
    await wait('innerWidth > 1024');
    console.log(
        'PASS: catalog upload entry, new-folder dialog, error recovery, mobile table containment and desktop/mobile screenshots.',
    );
    await evaluate(
        'window.shellTransfer = document.querySelector("[data-transfer-slot] aside"); window.shellContent = document.querySelector("[data-shell-content]"); void 0;',
    );
    await evaluate('document.querySelector(\'aside a[href="/search"]\').click()');
    await wait(
        'location.pathname === "/search" && !!document.body && document.body.innerText.includes("File discovery")',
    );
    assert.equal(await evaluate('window.shellTransfer === document.querySelector("[data-transfer-slot] aside")'), true);
    assert.equal(await evaluate('window.shellContent === document.querySelector("[data-shell-content]")'), true);
    await wait('document.body.innerText.includes("Results on this page: 2")');
    assert.equal(await evaluate('document.querySelector("main input[type=search]") !== null'), true);
    await input('main input[type=search]', 'Notes');
    await wait('document.body.innerText.includes("Results on this page: 2")');
    assert.equal(searchRequests.at(-1).spec.q, 'Notes');
    await evaluate('document.querySelector("main input[type=search]").focus()');
    await press('ArrowDown');
    assert.equal(
        await evaluate(
            'document.activeElement.tagName === "A" && document.activeElement.textContent.includes("Notes.txt")',
        ),
        true,
    );
    await press('ArrowDown');
    assert.equal(await evaluate('document.activeElement.textContent.includes("Archive")'), true);
    await press('Escape');
    assert.equal(await evaluate('document.activeElement.type === "search"'), true);
    await button('Next');
    await wait('document.body.innerText.includes("Second result")');
    assert.equal(searchRequests.at(-1).cursor, 'next-fixture');
    assert.equal(
        await evaluate('document.querySelector("main section[aria-label=Results] a").getAttribute("href")'),
        '/files?directory=9007199254740993',
    );
    await button('Previous');
    await wait('document.body.innerText.includes("Notes.txt")');
    await evaluate(
        'Array.from(document.querySelectorAll("main button")).find(b=>b.textContent.includes("Filters")).click()',
    );
    await wait('!!document.querySelector("[role=dialog] input[type=number]")');
    await evaluate('document.querySelector("[role=dialog] input[type=number]").focus()');
    await input('[role="dialog"] input[type=number]', '100');
    await wait('document.body.innerText.includes("Results on this page: 2")');
    assert.equal(searchRequests.at(-1).spec.min_size, 100);
    await evaluate(
        'Array.from(document.querySelectorAll("[role=dialog] summary")).find(s=>s.textContent.includes("AND/OR")).click()',
    );
    await input('[role="dialog"] input[aria-label=Value]', 'Notes');
    await button('Apply conditions');
    await wait(
        'document.body.innerText.includes("Conditions are active.") && document.body.innerText.includes("Results on this page: 2")',
    );
    assert.equal(searchRequests.at(-1).spec.conditions.rules[0].value, 'Notes');
    await button('Done');
    await wait('!document.querySelector("[role=dialog]")');
    await button('Saved views');
    await wait('document.body.innerText.includes("Initial view")');
    await input('main input[aria-label="Saved view name"]', 'QA smart folder');
    await evaluate('document.querySelector("[data-testid=\\"saved-kind-smart-folder\\"]")?.click()');
    await button('Save current filters');
    await wait('document.body.innerText.includes("QA smart folder")');
    const view = savedViews.find((item) => item.name === 'QA smart folder');
    assert.equal(view.kind, 'smart_folder');
    assert.equal(view.definition.min_size, 100);
    assert.equal(view.definition.conditions.rules[0].value, 'Notes');
    await evaluate(
        'Array.from(document.querySelectorAll("main li")).find(li=>li.textContent.includes("QA smart folder")).querySelectorAll("button")[1].click()',
    );
    await wait('document.body.innerText.includes("Update saved view")');
    await input('main input[aria-label="Saved view name"]', 'QA updated');
    await button('Update saved view');
    await wait('document.body.innerText.includes("QA updated")');
    assert.equal(savedViews.find((item) => item.id === view.id).name, 'QA updated');
    await evaluate('document.querySelector("button[aria-label=\\"Delete saved view: QA updated\\"]").click()');
    await wait('document.body.innerText.includes("Confirm delete")');
    await button('Cancel');
    assert.equal(
        savedViews.some((item) => item.id === view.id),
        true,
    );
    await evaluate('document.querySelector("button[aria-label=\\"Delete saved view: QA updated\\"]").click()');
    await button('Confirm delete');
    await wait('!document.body.innerText.includes("QA updated")');
    assert.equal(
        savedViews.some((item) => item.id === view.id),
        false,
    );
    await button('Initial view');
    await wait(
        'document.querySelector("main input[type=search]").value === "Notes" && document.body.innerText.includes("Results on this page: 2")',
    );
    await button('Reset filters');
    await wait(
        'document.querySelector("main input[type=search]").value === "" && document.body.innerText.includes("Results on this page: 2")',
    );
    await input('main input[type=search]', 'none');
    await wait('document.body.innerText.includes("No matching entries")');
    searchFailure = true;
    await input('main input[type=search]', 'again');
    await wait('document.body.innerText.includes("Search failed or filters are invalid.")');
    await button('Retry');
    await wait('document.body.innerText.includes("Results on this page: 2")');
    await button('Saved views');
    const searchDesktop = join(temp, 'search-desktop.png');
    await writeFile(
        searchDesktop,
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
    await button('فارسی');
    await wait('document.querySelector("main").dir === "rtl"');
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await wait('innerWidth === 390');
    assert.equal(
        await evaluate(
            'document.querySelector("[data-shell-content]").scrollWidth <= document.querySelector("[data-shell-content]").clientWidth',
        ),
        true,
    );
    await writeFile(
        join(temp, 'search-rtl-mobile.png'),
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
    await button('English');
    await cdp('Emulation.clearDeviceMetricsOverride');
    await wait('innerWidth > 1024');
    console.log(
        'PASS: Search debounced query, keyboard focus, cursor pagination, exact bigint link, advanced filters, AND/OR, saved smart-folder create/edit/cancel/delete, load/reset, empty/error/retry and RTL mobile.',
    );
    await evaluate('document.querySelector(\'aside a[href="/tags/explorer"]\').click()');
    await wait(
        'location.pathname === "/tags/explorer" && !!document.body && document.body.innerText.includes("Projects")',
    );
    assert.equal(await evaluate('window.shellTransfer === document.querySelector("[data-transfer-slot] aside")'), true);
    await button('New tag');
    await wait('!!document.querySelector("main input[aria-label=\\"Tag name\\"]")');
    await input('main input[aria-label="Tag name"]', 'Finance');
    await button('Create tag');
    await wait('document.body.innerText.includes("Finance")');
    await evaluate(
        'Array.from(document.querySelectorAll("main article")).find(a=>a.textContent.includes("Finance")).querySelector("button[aria-label]") ? Array.from(Array.from(document.querySelectorAll("main article")).find(a=>a.textContent.includes("Finance")).querySelectorAll("button")).find(b=>b.textContent.trim()==="Alias").click() : null',
    );
    await wait('!!document.querySelector("main input[aria-label=\\"Alias name\\"]")');
    await input('main input[aria-label="Alias name"]', 'fin');
    await button('Add alias');
    await wait('document.body.innerText.includes("fin")');
    await evaluate(
        'Array.from(document.querySelectorAll("main article")).find(a=>a.textContent.includes("Finance")).querySelector("a").click()',
    );
    await wait('location.pathname === "/search" && location.search.includes("tag=Finance")');
    await wait('document.body.innerText.includes("Results on this page: 2")');
    assert.deepEqual(searchRequests.at(-1).spec.tags, ['Finance']);
    await evaluate(
        'Array.from(document.querySelectorAll("main button")).find(b=>b.textContent.includes("Filters")).click()',
    );
    await wait('!!document.querySelector("[role=dialog]")');
    await evaluate(
        'Array.from(document.querySelectorAll("[role=dialog] summary")).find(s=>s.textContent.includes("AND/OR")).click()',
    );
    await evaluate(
        '(()=>{const e=document.querySelector("[role=dialog] select[aria-label=Field]");e.value="tag:tag";e.dispatchEvent(new Event("change",{bubbles:true}));})()',
    );
    await wait('!!document.querySelector("[role=dialog] select[aria-label=\\"Tag match\\"]")');
    await evaluate(
        '(()=>{const e=document.querySelector("[role=dialog] select[aria-label=\\"Tag match\\"]");e.value="exclude";e.dispatchEvent(new Event("change",{bubbles:true}));})()',
    );
    await input('[role="dialog"] input[aria-label="Tag value"]', 'draft');
    await button('Apply conditions');
    await wait(
        'document.body.innerText.includes("Conditions are active.") && document.body.innerText.includes("Results on this page: 2")',
    );
    assert.deepEqual(searchRequests.at(-1).spec.conditions.rules[0], { op: 'tag', value: 'draft', negate: true });
    await button('Done');
    await wait('!document.querySelector("[role=dialog]")');
    console.log('PASS: Tag Explorer creation/aliases, search handoff and ConditionEditor tag NOT rule.');
    await evaluate(`document.querySelector('aside button[aria-label="Profile menu"]').click()`);
    await wait(
        `Array.from(document.querySelectorAll('[role="menuitem"]')).some(item=>item.textContent.trim()==='Sign out')`,
    );
    await evaluate(
        `Array.from(document.querySelectorAll('[role="menuitem"]')).find(item=>item.textContent.trim()==='Account settings').click()`,
    );
    await wait(
        'location.pathname === "/account" && !!document.body && document.body.innerText.includes("Account settings")',
    );
    assert.equal(await evaluate('window.shellTransfer === document.querySelector("[data-transfer-slot] aside")'), true);
    assert.equal(await evaluate('document.querySelector("label[for=profile-name]").control.name'), 'name');
    await button('Security & sessions');
    await wait('!!document.querySelector("#change-current")');
    assert.deepEqual(await evaluate('Array.from(new FormData(document.querySelector("main form")).keys())'), [
        'current_password',
        'password',
        'password_confirmation',
    ]);
    await button('Sensitive operations');
    await wait('!!document.querySelector("#step-up-password")');
    assert.deepEqual(await evaluate('Array.from(new FormData(document.querySelector("main form")).keys())'), [
        'password',
    ]);
    await button('Devices & sessions');
    await wait('document.body.innerText.includes("Current device") && !!document.querySelector("#revoke-password")');
    assert.deepEqual(await evaluate('Array.from(new FormData(document.querySelector("main form")).keys())'), [
        'password',
    ]);
    await button('Encryption & vault');
    await wait(
        'document.body.innerText.includes("Existing desktop") && document.body.innerText.includes("Alice laptop")',
    );
    await input('#device-key-name', 'Chromium Test Key');
    await button('Register this browser');
    await wait(
        'document.body.innerText.includes("Chromium Test Key") && document.body.innerText.includes("In this browser")',
    );
    const quotaBefore = quotaRequests;
    quotaFailure = true;
    await button('Storage & appearance');
    await wait('document.body.innerText.includes("Storage usage is unavailable.")');
    await button('Refresh usage');
    await wait('document.querySelector("main [role=progressbar]")?.getAttribute("aria-valuenow") === "50"');
    assert.equal(
        await evaluate(
            'Array.from(document.querySelectorAll("main bdi")).find(b=>b.title==="536870912 B")?.textContent',
        ),
        '512.0 MiB',
    );
    assert.equal(
        await evaluate('document.querySelector("main [aria-expanded]")?.getAttribute("aria-expanded")'),
        'false',
    );
    await evaluate('document.querySelector("main [aria-expanded]").click()');
    await wait('document.body.innerText.includes("Logical file size")');
    assert.equal(
        await evaluate(
            '!!Array.from(document.querySelectorAll("main bdi")).find(b=>b.title==="18446744073709551614 B")',
        ),
        true,
    );
    quotaInvalid = true;
    await button('Refresh usage');
    await wait('document.body.innerText.includes("Storage usage is unavailable.")');
    assert.equal(await evaluate('!!document.querySelector("main [role=progressbar]")'), false);
    await button('Refresh usage');
    await wait('document.querySelector("main [role=progressbar]")?.getAttribute("aria-valuenow") === "50"');
    assert.equal(quotaRequests - quotaBefore, 4);
    await writeFile(
        join(temp, 'storage-desktop.png'),
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
    await button('فارسی');
    await wait(
        'document.querySelector("main").dir==="rtl" && document.body.innerText.includes("سهمیه فضای ذخیره‌سازی حساب")',
    );
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await wait('innerWidth===390');
    assert.equal(
        await evaluate(
            'document.querySelector("[data-shell-content]").scrollWidth <= document.querySelector("[data-shell-content]").clientWidth',
        ),
        true,
    );
    await writeFile(
        join(temp, 'storage-rtl-mobile.png'),
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
    await button('English');
    await cdp('Emulation.clearDeviceMetricsOverride');
    await wait('innerWidth > 1024');
    await button('Appearance & offline');
    await wait(
        'document.body.innerText.includes("Offline storage on this device") && document.body.innerText.includes("64.0 MiB")',
    );
    assert.equal(
        await evaluate('document.querySelector("main [aria-expanded]")?.getAttribute("aria-expanded")'),
        'false',
    );
    await evaluate('document.querySelector("main [aria-expanded]").click()');
    await wait('document.body.innerText.includes("Origin-wide estimate")');
    await evaluate(
        '(()=>{const e=Array.from(document.querySelectorAll("main select")).find(s=>s.querySelector("option[value=dark]"));e.value="dark";e.dispatchEvent(new Event("change",{bubbles:true}));})()',
    );
    await wait('document.documentElement.classList.contains("dark")');
    assert.equal(
        await evaluate(`document.querySelector('header [data-preferences="theme"]').getAttribute('data-theme')`),
        'dark',
    );
    await evaluate(
        '(()=>{const e=Array.from(document.querySelectorAll("main select")).find(s=>s.querySelector("option[value=system]"));e.value="system";e.dispatchEvent(new Event("change",{bubbles:true}));})()',
    );
    assert.equal(
        await evaluate(`document.querySelector('header [data-preferences="theme"]').getAttribute('data-theme')`),
        'system',
    );
    await writeFile(
        join(temp, 'advanced-settings-desktop.png'),
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
    console.log(
        'PASS: real quota contract display, exact aggregate bytes, malformed/error recovery, RTL mobile, offline capability/limits and shared theme preferences.',
    );
    await button('Telegram & proxies');
    await wait('document.body.innerText.includes("Personal account")');
    assert.equal(await evaluate('document.querySelector("main details").open'), false);
    await evaluate('document.querySelector("main details summary").click()');
    await wait('document.querySelector("main details").open && document.body.innerText.includes("12345")');
    const servicePanel = `document.querySelector('#managed-telegram-title')?.closest('section')`;
    await wait(servicePanel + '?.innerText.includes("Dedicated fixture")');
    await evaluate(
        `(()=>{const input=${servicePanel}?.querySelector("li input");input?.focus();input?.dispatchEvent(new FocusEvent("focusout",{bubbles:true}));})()`,
    );
    for (let attempt = 0; attempt < 50 && !policyPreviews; attempt++) await sleep(100);
    assert.ok(policyPreviews > 0, 'editing the managed account must send a Precognition request');
    await evaluate(servicePanel + '.querySelector("input[type=checkbox]").click()');
    await evaluate(servicePanel + '.querySelector("[data-allow-channel-drives]").click()');
    await evaluate(servicePanel + '.querySelector("[data-allow-inbox]").click()');
    await evaluate(servicePanel + '.querySelector("input[type=checkbox]").focus()');
    assert.equal(managedMode, 'paused');
    await evaluate(servicePanel + '.querySelector("li button").click()');
    await wait(servicePanel + '?.innerText.includes("Settings saved")');
    assert.equal(managedMode, 'pairing');
    assert.equal(managedAllowChannelDrives, true);
    assert.equal(managedAllowInbox, true);
    console.log('PASS: administrator policy preview and pairing opt-in.');
    await button('فارسی');
    await wait('document.querySelector("main").dir === "rtl" && document.body.innerText.includes("تلگرام و پروکسی")');
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await wait('innerWidth === 390');
    assert.equal(
        await evaluate(
            'document.documentElement.scrollWidth <= innerWidth && document.querySelector("[data-shell-content]").scrollWidth <= document.querySelector("[data-shell-content]").clientWidth',
        ),
        true,
    );
    const settingsScreenshot = join(temp, 'account-settings-rtl-mobile.png');
    await writeFile(
        settingsScreenshot,
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
    await button('English');
    await cdp('Emulation.clearDeviceMetricsOverride');
    await wait('innerWidth > 1024');
    console.log(
        'PASS: account profile, isolated security forms, session inventory, on-demand connection details and Persian mobile settings.',
    );
    console.log('Synthetic settings screenshot: ' + settingsScreenshot);
    await evaluate('document.querySelector(\'aside a[href="/files"]\').click()');
    await wait(row('file:9007199254740993') + '!==null');
    assert.equal(await evaluate('window.shellTransfer === document.querySelector("[data-transfer-slot] aside")'), true);
    assert.equal(
        await evaluate(
            'Array.from(document.querySelectorAll("aside nav a")).every(a=>!a.href.includes("/music")&&!a.href.includes("/gallery"))',
        ),
        true,
    );
    await chooseTheme({ evaluate, wait }, 'dark');
    await wait('document.documentElement.classList.contains("dark")');
    await cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'light' }] });
    assert.equal(await evaluate('document.documentElement.classList.contains("dark")'), true);
    await chooseTheme({ evaluate, wait }, 'light');
    await wait('!document.documentElement.classList.contains("dark")');
    await chooseTheme({ evaluate, wait }, 'system');
    assert.equal(await evaluate('localStorage.getItem("roxifile.theme")'), 'system');
    const desktopShell = await cdp('Page.captureScreenshot', { format: 'png' });
    await writeFile(join(temp, 'shell-desktop.png'), Buffer.from(desktopShell.data, 'base64'));
    console.log(
        'PASS: shared shell and transfer DOM persist across Files, Search and Account; active-only workspace, explicit themes and system preference.',
    );
    await cdp('Emulation.setEmulatedMedia', {
        features: [{ name: 'prefers-reduced-motion', value: 'no-preference' }],
    });
    await evaluate(
        '(()=>{const e=document.createElement("div");e.id="motion-probe";e.style.transitionDuration="1s";e.style.animationDuration="1s";e.style.animationIterationCount="infinite";e.style.scrollBehavior="smooth";document.body.append(e);})()',
    );
    assert.deepEqual(
        await evaluate(
            '(()=>{const s=getComputedStyle(document.querySelector("#motion-probe"));return {transition:s.transitionDuration,animation:s.animationDuration,iterations:s.animationIterationCount,scroll:s.scrollBehavior};})()',
        ),
        { transition: '1s', animation: '1s', iterations: 'infinite', scroll: 'smooth' },
    );
    await cdp('Emulation.setEmulatedMedia', {
        features: [{ name: 'prefers-reduced-motion', value: 'reduce' }],
    });
    const reduced = await evaluate(
        '(()=>{const s=getComputedStyle(document.querySelector("#motion-probe"));return {transition:parseFloat(s.transitionDuration),animation:parseFloat(s.animationDuration),iterations:s.animationIterationCount,scroll:s.scrollBehavior};})()',
    );
    assert.ok(reduced.transition <= 0.00002 && reduced.animation <= 0.00002);
    assert.equal(reduced.iterations, '1');
    assert.equal(reduced.scroll, 'auto');
    await cdp('Emulation.setEmulatedMedia', {
        features: [{ name: 'prefers-reduced-motion', value: 'no-preference' }],
    });
    await evaluate('document.querySelector("#motion-probe").remove()');
    assert.equal(
        await evaluate(
            row('file:7') + '.innerText.includes("notes") && ' + row('file:7') + '.innerText.includes("فارسی")',
        ),
        true,
    );
    for (const width of [1280, 390, 320]) {
        await cdp('Emulation.setDeviceMetricsOverride', { width, height: 844, deviceScaleFactor: 1, mobile: false });
        await wait('innerWidth === ' + width);
        const tableTop = await evaluate('document.querySelector("table").getBoundingClientRect().top');
        await clickRow('file:7');
        await wait('document.querySelectorAll("tr[aria-selected=true]").length===1');
        assert.equal(
            await evaluate('document.querySelector("table").getBoundingClientRect().top'),
            tableTop,
            'selection leaves file panel fixed at ' + width,
        );
        assert.equal(
            await evaluate(
                `(()=>{const toolbar=document.querySelector('[role="toolbar"]');return toolbar.scrollWidth<=toolbar.clientWidth;})()`,
            ),
            true,
            'icon toolbar fits ' + width,
        );
        await evaluate(`document.querySelector('button[aria-label="Copy"]').focus()`);
        await wait(
            `Array.from(document.querySelectorAll('[role="tooltip"]')).some(tip=>tip.textContent.trim()==='Copy')`,
        );
        await button('Clear');
        await wait('document.querySelectorAll("tr[aria-selected=true]").length===0');
        assert.equal(
            await evaluate('document.querySelector("table").getBoundingClientRect().top'),
            tableTop,
            'clearing leaves file panel fixed',
        );
    }
    await cdp('Emulation.clearDeviceMetricsOverride');
    const loadingProbe = await cdp('Page.addScriptToEvaluateOnNewDocument', {
        source: `
        window.__loadingReview = { first: 0, last: 0 };
        new MutationObserver(() => {
            const visible = !!document.querySelector('[data-slot="skeleton"]');
            if (visible && !window.__loadingReview.first) window.__loadingReview.first = performance.now();
            if (!visible && window.__loadingReview.first && !window.__loadingReview.last) window.__loadingReview.last = performance.now();
        }).observe(document, { childList: true, subtree: true });
    `,
    });
    catalogLatency = 30;
    await cdp('Page.navigate', { url: base + '/files?directory=8' });
    await wait(
        'location.search === "?directory=8" && document.querySelector("table")?.getAttribute("aria-busy")==="false"',
    );
    assert.equal(await evaluate('window.__loadingReview.first'), 0, 'fast responses skip skeletons');
    catalogLatency = 350;
    await cdp('Page.reload');
    await wait('!!document.querySelector("tbody [data-slot=skeleton]")');
    assert.equal(
        await evaluate('document.querySelectorAll("tbody tr[aria-hidden=true]").length'),
        5,
        'file-shaped skeleton rows',
    );
    await wait(
        'window.__loadingReview.last > 0 && document.querySelector("table")?.getAttribute("aria-busy")==="false"',
    );
    assert.ok(
        await evaluate('window.__loadingReview.last - window.__loadingReview.first >= 275'),
        'slow placeholder has a minimum display time',
    );
    catalogLatency = 0;
    await cdp('Page.removeScriptToEvaluateOnNewDocument', { identifier: loadingProbe.identifier });
    await cdp('Page.navigate', { url: base + '/files' });
    await wait(
        'location.search === "" && ' +
            row('file:7') +
            '!==null && document.querySelector("table").getAttribute("aria-busy")==="false"',
    );
    console.log(
        'PASS: fixed selection toolbar at 320/390/1280px, focus tooltip, delayed/minimum-duration file-shaped skeletons.',
    );
    assert.equal(await count(), 0);
    await clickRow('directory:7');
    await clickRow('file:7', { ctrlKey: true });
    await wait('document.querySelectorAll("tr[aria-selected=true]").length===2');
    assert.equal(await count(), 2);
    await clickRow('file:9007199254740993', { shiftKey: true });
    await wait('document.querySelectorAll("tr[aria-selected=true]").length===2');
    await press('a', { ctrlKey: true });
    await wait('document.querySelectorAll("tr[aria-selected=true]").length===4');
    await press('Escape');
    await wait('document.querySelectorAll("tr[aria-selected=true]").length===0');
    // Mixed selection and destination picker refuse the selected folder itself.
    await clickRow('directory:7');
    await clickRow('file:7', { ctrlKey: true });
    await wait('document.querySelectorAll("tr[aria-selected=true]").length===2');
    await button('Copy');
    await wait(
        '!!document.querySelector("dialog[open]") && document.querySelector("dialog").innerText.includes("Archive")',
    );
    assert.equal(
        await evaluate(
            'Array.from(document.querySelectorAll("dialog button")).find(b=>b.textContent.trim()==="📁 Projects").disabled',
        ),
        true,
    );
    await button('📁 Archive', 'document.querySelector("dialog")');
    await wait('document.querySelector("dialog").innerText.includes("No subfolders")');
    await button('Choose this folder', 'document.querySelector("dialog")');
    await wait(
        '!document.querySelector("dialog") && ' +
            row('directory:7') +
            '!==null && document.querySelector("table")?.getAttribute("aria-busy")==="false"',
    );
    assert.deepEqual(requests.at(-1), {
        path: '/files/bulk',
        body: {
            action: 'copy',
            items: [
                { kind: 'directory', id: '7' },
                { kind: 'file', id: '7' },
            ],
            parent_id: '8',
        },
    });
    await clickRow('file:7');
    await wait('Array.from(document.querySelectorAll("button")).some(b=>b.textContent.trim()==="Copy"&&!b.disabled)');
    await button('Copy');
    await wait(
        '!!document.querySelector("dialog input") && document.querySelector("dialog").innerText.includes("Archive")',
    );
    await input('dialog input', 'Named copy.txt');
    await button('📁 Archive', 'document.querySelector("dialog")');
    await wait(
        'Array.from(document.querySelectorAll("dialog button")).some(b=>b.textContent.trim()==="Choose this folder"&&!b.disabled)',
    );
    await button('Choose this folder', 'document.querySelector("dialog")');
    await wait(
        '!document.querySelector("dialog") && ' +
            row('file:7') +
            '!==null && document.querySelector("table")?.getAttribute("aria-busy")==="false"',
    );
    assert.deepEqual(requests.at(-1), { path: '/files/7/copy', body: { name: 'Named copy.txt', parent_id: '8' } });
    // Context menu and folder picker, preserving typed bigint string IDs.
    await evaluate(
        row('file:9007199254740993') +
            '.dispatchEvent(new MouseEvent("contextmenu",{bubbles:true,cancelable:true,clientX:200,clientY:280}))',
    );
    await wait('!!document.querySelector(' + JSON.stringify('[aria-label="Entry actions"]') + ')');
    await wait(
        'Array.from(document.querySelectorAll(' +
            JSON.stringify('[aria-label="Entry actions"] button') +
            ')).some(b=>b.textContent.trim()==="Move"&&!b.disabled)',
    );
    await button('Move', 'document.querySelector(' + JSON.stringify('[aria-label="Entry actions"]') + ')');
    await wait(
        '!!document.querySelector("dialog[open]") && document.querySelector("dialog").innerText.includes("Archive")',
    );
    await button('📁 Archive', 'document.querySelector("dialog")');
    await wait(
        'Array.from(document.querySelectorAll("dialog button")).some(b=>b.textContent.trim()==="Choose this folder"&&!b.disabled)',
    );
    failNext = true;
    await button('Choose this folder', 'document.querySelector("dialog")');
    await wait('document.querySelector("dialog").innerText.includes("No partial bulk changes")');
    assert.deepEqual(requests.at(-1), {
        path: '/files/bulk',
        body: { action: 'move', items: [{ kind: 'file', id: '9007199254740993' }], parent_id: '8' },
    });
    await button('Choose this folder', 'document.querySelector("dialog")');
    await wait(row('file:9007199254740993') + '===null && !document.querySelector("dialog")');
    // External drop cannot populate the in-memory drag selection.
    await evaluate(
        '(()=>{let d=new DataTransfer();d.setData("text/plain","file:7");' +
            row('directory:7') +
            '.dispatchEvent(new DragEvent("drop",{bubbles:true,cancelable:true,dataTransfer:d}));})()',
    );
    assert.equal(await evaluate('!!document.querySelector("dialog")'), false);
    assert.equal(requests.length, 4);
    // Internal drag/drop must require confirmation and not accept external payload.
    await evaluate(
        '(()=>{let d=new DataTransfer();' +
            row('file:7') +
            '.dispatchEvent(new DragEvent("dragstart",{bubbles:true,dataTransfer:d}));' +
            row('directory:7') +
            '.dispatchEvent(new DragEvent("dragover",{bubbles:true,cancelable:true,dataTransfer:d}));' +
            row('directory:7') +
            '.dispatchEvent(new DragEvent("drop",{bubbles:true,cancelable:true,dataTransfer:d}));})()',
    );
    await wait(
        '!!document.querySelector("dialog[open]") && document.querySelector("dialog").innerText.includes("Projects")',
    );
    assert.equal(requests.length, 4);
    await button('Confirm', 'document.querySelector("dialog")');
    await wait(row('file:7') + '===null && !document.querySelector("dialog")');
    assert.deepEqual(requests.at(-1).body, { action: 'move', items: [{ kind: 'file', id: '7' }], parent_id: '7' });
    // Inertia link navigation, F2, download preparation, parent shortcut.
    await evaluate(row('directory:7') + '.querySelector("a").click()');
    await wait('location.search.includes("directory=7") && ' + row('file:7') + '!==null');
    await clickRow('file:7');
    await press('F2');
    await wait('!!document.querySelector("dialog input")');
    await input('dialog input', 'Renamed.txt');
    await button('Confirm', 'document.querySelector("dialog")');
    await wait(row('file:7') + '?.innerText.includes("Renamed.txt") && !document.querySelector("dialog")');
    await clickRow('file:7');
    await button('Properties');
    await wait('document.querySelector("dialog")?.innerText.includes("Not managed by RoxiFile")');
    await wait('document.querySelector("dialog")?.innerText.includes("#42")');
    await button('Add field', 'document.querySelector("dialog")');
    await input('dialog input[dir="ltr"]', 'project');
    await input('dialog input:not([dir])', 'RoxiFile');
    await button('Save metadata', 'document.querySelector("dialog")');
    await wait('document.querySelector("dialog")?.innerText.includes("Metadata saved.")');
    assert.deepEqual(requests.at(-1), {
        path: '/files/7/metadata',
        body: { revision: '0', entries: [{ key: 'project', value: 'RoxiFile' }] },
    });
    // A competing metadata revision is not overwritten.
    metadataById.set('7', { custom_metadata: { project: 'another tab' }, metadata_revision: '2' });
    await button('Save metadata', 'document.querySelector("dialog")');
    await wait('document.querySelector("dialog")?.innerText.includes("No partial bulk changes")');
    await button('Reload properties', 'document.querySelector("dialog")');
    await wait('document.querySelector("dialog input:not([dir])")?.value === "another tab"');
    await button('Close', 'document.querySelector("dialog")');
    await wait('!document.querySelector("dialog")');
    // Preview has no implicit download mutation; text is escaped, not executed.
    await clickRow('file:12');
    await button('Preview');
    await wait('document.querySelector("dialog")?.innerText.includes("Not cached")');
    const beforePreview = requests.length;
    await button('Prepare preview', 'document.querySelector("dialog")');
    await wait('document.querySelector("dialog pre")?.innerText.includes("<script>")');
    assert.equal(requests.length, beforePreview + 1);
    assert.equal(
        await evaluate('window.previewExecuted===undefined && !document.querySelector("dialog pre script")'),
        true,
    );
    await button('Close', 'document.querySelector("dialog")');
    await clickRow('file:13');
    await button('Preview');
    await wait('document.querySelector("dialog img")?.naturalWidth===1');
    await button('Close', 'document.querySelector("dialog")');
    // Actual OPFS pin/read/unpin in the isolated Chromium profile.
    await clickRow('file:13');
    await button('Offline copies');
    const dialog = 'document.querySelector("dialog")';
    await wait(
        'Array.from(document.querySelectorAll("dialog button")).some(b=>b.textContent.trim()==="Pin offline"&&!b.disabled)',
    );
    await evaluate('window.confirm=()=>true');
    await button('Pin offline', dialog);
    await wait(
        dialog +
            '?.innerText.includes("Pinned and verified.") && ' +
            dialog +
            '?.innerText.includes("Local copy present")',
    );
    const pinName = 'f13-v1-' + png.length + '-' + createHash('sha256').update(png).digest('hex') + '.bin';
    await evaluate(
        'window.fixturePinDir=async()=>await (await (await navigator.storage.getDirectory()).getDirectoryHandle("roxifile-offline-pins-v1")).getDirectoryHandle("owner-42")',
    );
    assert.equal(
        await evaluate(
            '(async()=>{const f=await (await (await fixturePinDir()).getFileHandle(' +
                JSON.stringify(pinName) +
                ')).getFile();return Array.from(new Uint8Array(await f.arrayBuffer())).join(",");})()',
        ),
        Array.from(png).join(','),
    );
    // Capture only blob downloads; do not navigate or write outside profile.
    await evaluate(
        'window.fixtureLocalBytes=null;window.fixtureClick=HTMLAnchorElement.prototype.click;window.fixtureCreate=URL.createObjectURL;URL.createObjectURL=function(b){const u=window.fixtureCreate.call(URL,b);if(b instanceof Blob)window.fixtureExportBlob=b;return u;};HTMLAnchorElement.prototype.click=function(){if(this.href.startsWith("blob:")){void window.fixtureExportBlob.arrayBuffer().then(b=>window.fixtureLocalBytes=Array.from(new Uint8Array(b)).join(","));}else window.fixtureClick.call(this);}',
    );
    await cdp('Network.enable');
    await cdp('Network.emulateNetworkConditions', {
        offline: true,
        latency: 0,
        downloadThroughput: 0,
        uploadThroughput: 0,
    });
    await wait('navigator.onLine===false');
    await button('Download local copy', dialog);
    await wait('window.fixtureLocalBytes!==null');
    assert.equal(await evaluate('window.fixtureLocalBytes'), Array.from(png).join(','));
    await cdp('Network.emulateNetworkConditions', {
        offline: false,
        latency: 0,
        downloadThroughput: -1,
        uploadThroughput: -1,
    });
    await wait(
        'navigator.onLine===true && Array.from(document.querySelectorAll("dialog button")).some(b=>b.textContent.trim()==="Close"&&!b.disabled)',
    );
    // Same-size corruption must be refused even if the filename/size match.
    await evaluate(
        '(async()=>{const h=await (await fixturePinDir()).getFileHandle(' +
            JSON.stringify(pinName) +
            ');const w=await h.createWritable();await w.write(new Uint8Array(' +
            png.length +
            '));await w.close();window.fixtureLocalBytes=null;})()',
    );
    await button('Download local copy', dialog);
    await wait(dialog + '?.querySelector("[role=alert]")?.innerText.includes("Operation failed")');
    assert.equal(await evaluate('window.fixtureLocalBytes'), null);
    // Mismatched server account refuses local export and erase.
    offlineOwner = '43';
    await wait(
        'Array.from(document.querySelectorAll("dialog button")).some(b=>b.textContent.trim()==="Unpin"&&!b.disabled)',
    );
    await button('Unpin', dialog);
    await wait(dialog + '?.querySelector("[role=alert]")?.innerText.includes("Operation failed")');
    assert.equal(
        await evaluate('(async()=>!!await (await fixturePinDir()).getFileHandle(' + JSON.stringify(pinName) + '))()'),
        true,
    );
    offlineOwner = '42';
    await button('Unpin', dialog);
    await wait(
        dialog + '?.innerText.includes("Not pinned") && !' + dialog + '?.innerText.includes("Download local copy")',
    );
    assert.equal(
        await evaluate(
            '(async()=>{for await(const h of (await fixturePinDir()).values())return false;return true;})()',
        ),
        true,
    );
    await evaluate('HTMLAnchorElement.prototype.click=window.fixtureClick;URL.createObjectURL=window.fixtureCreate');
    await button('Close', dialog);
    await wait('!document.querySelector("dialog")');
    await clickRow('file:14');
    await button('Preview');
    await wait('document.querySelector("dialog audio")?.readyState>=1');
    await evaluate(
        'document.querySelector("dialog audio").muted=true;document.querySelector("dialog audio").play()',
        true,
    );
    await wait('document.querySelector("dialog audio")?.currentTime>0.15');
    assert.equal(playbackReports.length, 0, 'disabled flag never reports');
    await button('Close', 'document.querySelector("dialog")');
    musicAware = true;
    await clickRow('file:14');
    await button('Preview');
    await wait('document.querySelector("dialog audio")?.readyState>=1');
    assert.equal(playbackReports.length, 0, 'metadata preload is not playback');
    await evaluate(
        'document.querySelector("dialog audio").muted=true;document.querySelector("dialog audio").play()',
        true,
    );
    await wait('document.querySelector("dialog audio")?.currentTime>0.15');
    for (let i = 0; i < 40 && playbackReports.length === 0; i++) await new Promise((r) => setTimeout(r, 100));
    assert.ok(playbackReports.length > 0, 'native audio play reports actual buffered time');
    assert.deepEqual(Object.keys(playbackReports[0]).sort(), ['buffer_ms', 'wait_ms']);
    for (const value of Object.values(playbackReports[0]))
        assert.ok(Number.isInteger(value) && value >= 0 && value <= 60000);
    await evaluate('document.querySelector("dialog audio").pause()');
    const beforePause = playbackReports.length;
    await new Promise((r) => setTimeout(r, 4200));
    assert.equal(playbackReports.length, beforePause, 'paused audio sends no heartbeat');
    await button('Close', 'document.querySelector("dialog")');
    musicAware = false;
    console.log(
        'Playback feedback: disabled silence, real native audio play, bounded sample and paused heartbeat verified.',
    );
    await clickRow('file:16');
    await button('Preview');
    await wait(
        'document.querySelector("dialog video")?.readyState>=1 && document.querySelector("dialog video")?.videoWidth===64',
    );
    await button('Close', 'document.querySelector("dialog")');
    await clickRow('file:15');
    await button('Preview');
    await wait(
        'document.querySelector("dialog canvas")?.width > 0 && !document.querySelector("dialog canvas").parentElement.hidden',
    );
    assert.equal(
        await evaluate('document.querySelector("dialog canvas").getContext("2d").getImageData(20,20,1,1).data[0]'),
        255,
    );
    await button('Next page', 'document.querySelector("dialog")');
    await wait(
        'document.querySelector("dialog canvas")?.width > 0 && !document.querySelector("dialog canvas").parentElement.hidden && document.querySelector("dialog canvas").getContext("2d").getImageData(20,20,1,1).data[2]===255',
    );
    const beforeZoom = await evaluate('document.querySelector("dialog canvas").width');
    await button('Zoom in', 'document.querySelector("dialog")');
    await wait(
        '!document.querySelector("dialog canvas").parentElement.hidden && document.querySelector("dialog canvas").width > ' +
            beforeZoom,
    );
    assert.equal(await evaluate('!document.querySelector("dialog iframe")'), true);
    await button('Close', 'document.querySelector("dialog")');
    await clickRow('file:17');
    await button('Preview');
    await wait('document.querySelector("dialog pre")?.innerText.includes("Verified DOCX <script> فارسی")');
    assert.equal(
        await evaluate('!document.querySelector("dialog pre script") && !document.querySelector("dialog pre a")'),
        true,
    );
    await button('Close', 'document.querySelector("dialog")');
    await clickRow('file:18');
    await button('Preview');
    await wait('document.querySelector("dialog pre")?.innerText.includes("Verified ODT فارسی")');
    await button('Close', 'document.querySelector("dialog")');
    await clickRow('file:19');
    await button('Preview');
    await wait('document.querySelector("dialog [role=alert]")?.innerText.includes("could not be displayed safely")');
    await button('Close', 'document.querySelector("dialog")');
    await clickRow('file:20');
    await button('Preview');
    await wait('document.querySelector("dialog [role=alert]")?.innerText.includes("cannot be displayed safely")');
    await button('Close', 'document.querySelector("dialog")');
    for (const doc of extraDocs) {
        await clickRow('file:' + doc.id);
        await button('Preview');
        if (doc.expected === null)
            await wait(
                'document.querySelector("dialog [role=alert]")?.innerText.includes("could not be displayed safely")',
            );
        else {
            await wait('document.querySelector("dialog pre")?.innerText === ' + JSON.stringify(doc.expected));
            assert.equal(
                await evaluate('!document.querySelector("dialog pre script,dialog pre a,dialog iframe")'),
                true,
            );
        }
        await button('Close', 'document.querySelector("dialog")');
    }
    await button('Add favorite', row('file:7'));
    await wait(row('file:7') + '.querySelector(\'button[aria-label="Remove favorite"]\')!==null');
    await evaluate('document.querySelector("aside a[href=\\"/files?collection=favorites\\"]").click()');
    await wait(
        'location.search.includes("collection=favorites") && ' +
            row('file:7') +
            '!==null && ' +
            row('file:13') +
            '===null',
    );
    await button('Remove favorite', row('file:7'));
    await wait(row('file:7') + '===null');
    await evaluate('document.querySelector("aside a[href=\\"/files?collection=recent\\"]").click()');
    await wait('location.search.includes("collection=recent") && ' + row('file:13') + '!==null');
    await clickRow('file:7');
    await clickRow('file:13', { ctrlKey: true });
    await button('Bulk metadata');
    await input('dialog input:not([dir]):not([type=checkbox])', 'Shared note');
    await button('Apply metadata', 'document.querySelector("dialog")');
    await wait('!document.querySelector("dialog") && document.body.innerText.includes("Metadata saved.")');
    assert.equal(metadataById.get('7').custom_metadata.description, 'Shared note');
    assert.equal(metadataById.get('7').custom_metadata.project, 'another tab');
    assert.equal(metadataById.get('13').custom_metadata.description, 'Shared note');
    await wait(
        'document.querySelectorAll("tr[aria-selected=true]").length===0 && ' +
            row('file:7') +
            `!==null && !!document.querySelector('button[aria-label="File tools"]:not(:disabled)')`,
    );
    assert.equal(
        await evaluate(
            '!!document.querySelector(\'a[href="/search"]\') && !!document.querySelector(\'aside button[aria-haspopup="menu"]\')',
        ),
        true,
    );
    await evaluate(`document.querySelector('button[aria-label="File tools"]').click()`);
    await wait(`!!document.querySelector('[role="menuitem"]')`);
    await evaluate(
        `Array.from(document.querySelectorAll('[role="menuitem"]')).find(item => item.textContent.trim() === 'Matching content').click()`,
    );
    await wait('location.search.includes("collection=duplicates") && ' + row('file:7') + '!==null');
    await evaluate(`document.querySelector('button[aria-label="File tools"]').click()`);
    await wait(`!!document.querySelector('[role="menuitem"]')`);
    await evaluate(
        `Array.from(document.querySelectorAll('[role="menuitem"]')).find(item => item.textContent.trim() === 'Matching content').click()`,
    );
    await wait('location.search==="" && ' + row('directory:7') + '!==null');
    await clickRow('directory:7');
    await press('Enter');
    await wait('location.search.includes("directory=7") && ' + row('file:7') + '!==null');
    await button('Prepare download', row('file:7'));
    await wait('!!document.querySelector(' + JSON.stringify('a[href="/files/7/download"]') + ')');
    assert.equal(await evaluate('document.querySelector("a[href=\\\"/files/7/download\\\"]").download'), 'Renamed.txt');
    await evaluate('document.querySelector("a[href=\\\"/files/7/download\\\"]").click()');
    for (let i = 0; i < 100 && !browserDownloads.length; i++) await sleep(50);
    assert.equal(browserDownloads.length, 1);
    assert.equal(browserDownloads[0].suggestedFilename, 'Renamed.txt');
    for (let i = 0; i < 100 && !completedDownloadIds.has(browserDownloads[0].guid); i++) await sleep(50);
    assert.ok(completedDownloadIds.has(browserDownloads[0].guid), 'browser download completes');
    assert.equal(browserDownloadRequests, 1);
    assert.deepEqual(await readFile(join(downloadPath, 'Renamed.txt')), browserDownload);
    await clickRow('file:7');
    await button('Versions');
    await wait('document.querySelector("dialog")?.innerText.includes("Original.txt")');
    await wait('document.querySelector("dialog")?.innerText.includes("Current version: 2 / 100")');
    await evaluate('window.confirm=()=>true');
    await button('Restore as new version', 'document.querySelector("dialog")');
    await wait(
        '!document.querySelector("dialog") && ' +
            row('file:7') +
            '!==null && document.querySelector("table")?.getAttribute("aria-busy")==="false"',
    );
    assert.equal(files.find((f) => f.id === '7').current_version, 3);
    await wait(
        row('file:7') +
            ' && Array.from(' +
            row('file:7') +
            '.querySelectorAll("button")).some(b=>b.textContent.trim()==="Prepare download" && !b.disabled)',
    );
    await button('Prepare download', row('file:7'));
    await wait('!!document.querySelector(' + JSON.stringify('a[href="/files/7/download?version=3"]') + ')');
    await clickRow('file:7');
    await press('ArrowUp', { altKey: true });
    await wait('location.search==="" && ' + row('directory:7') + '!==null');
    // Add isolated global-trash fixtures only after active-view assertions.
    folders.push(folder('5001', 'Deleted nested folder', '7', true));
    files.push(file('5002', 'Nested deleted file.txt', '7', true));
    files.push(file('5003', 'Hidden deleted file.txt', '5001', true));
    for (let i = 0; i < 50; i++) files.push(file(String(5100 + i), 'Trash page ' + i + '.txt', '8', true));
    await evaluate('document.querySelector("aside a[href=\\"/files?trash=1&trash_scope=all\\"]").click()');
    await wait('location.search.includes("trash_scope=all") && ' + row('directory:5001') + '!==null');
    assert.equal(await evaluate(row('file:5003') + '===null'), true);
    await button('More files');
    await wait(row('file:11') + '!==null && ' + row('file:5002') + '!==null');
    assert.equal(await evaluate(row('file:5002') + '.innerText.includes("/Projects")'), true);
    await clickRow('directory:5001');
    await button('Restore');
    await wait('!!document.querySelector("dialog[open]")');
    await button('Confirm', 'document.querySelector("dialog")');
    await wait(row('directory:5001') + '===null');
    await button('More files');
    await wait(row('file:5003') + '!==null && ' + row('file:11') + '!==null');
    assert.equal(await evaluate(row('file:5003') + '.innerText.includes("/Projects/Deleted nested folder")'), true);
    await clickRow('directory:9');
    await button('Restore');
    await wait('!!document.querySelector("dialog[open]")');
    await button('Confirm', 'document.querySelector("dialog")');
    await wait(row('directory:9') + '===null && ' + row('file:5100') + '!==null');
    await button('More files');
    await wait(row('file:11') + '!==null');
    await clickRow('file:11');
    await press('Delete', { shiftKey: true });
    await wait('!!document.querySelector("dialog input")');
    assert.equal(
        await evaluate(
            'Array.from(document.querySelectorAll("dialog button")).find(b=>b.textContent.trim()==="Confirm").disabled',
        ),
        true,
    );
    await input('dialog input', 'PERMANENTLY_DELETE');
    await wait(
        '!Array.from(document.querySelectorAll("dialog button")).find(b=>b.textContent.trim()==="Confirm").disabled',
    );
    await button('Confirm', 'document.querySelector("dialog")');
    await wait(
        'document.body.innerText.includes("Provider deletion is not confirmed") && ' + row('file:11') + '===null',
    );
    await button('Deletion requests');
    await wait('document.body.innerText.includes("Pending provider deletion")');
    // Locale/RTL and mobile containment, using the same actual built CSS.
    await button('فارسی');
    await wait('document.querySelector("main")?.dir==="rtl" && document.body.innerText.includes("سطل زباله")');
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await wait('window.innerWidth===390');
    assert.equal(
        await evaluate('document.documentElement.scrollWidth <= window.innerWidth'),
        true,
        'mobile content overflows viewport',
    );
    assert.equal(
        await evaluate(
            'document.querySelector("table").parentElement.scrollWidth <= document.querySelector("table").parentElement.clientWidth',
        ),
        true,
    );
    assert.equal(await evaluate('document.documentElement.dir === "rtl"'), true);
    await evaluate('document.querySelector("header button[aria-haspopup=dialog]").click()');
    await wait('!!document.querySelector("dialog[open]")');
    await evaluate(`document.querySelector('dialog button[aria-label="منوی پروفایل"]').click()`);
    await wait(
        `Array.from(document.querySelectorAll('dialog [role="menuitem"]')).some(item=>item.textContent.trim()==='خروج')`,
    );
    await inspectPersianFont({ cdp, evaluate }, 'dialog [role="menuitem"]');
    await press('Escape');
    await wait(
        `!document.querySelector('dialog [role="menu"][data-open]') && !!document.querySelector('dialog[open]')`,
    );
    assert.equal(
        await evaluate('document.querySelector("dialog[open]").getBoundingClientRect().right === innerWidth'),
        true,
    );
    await evaluate('document.querySelector("dialog[open] button").click()');
    await wait('!document.querySelector("dialog")');
    assert.equal(
        await evaluate('document.activeElement === document.querySelector("header button[aria-haspopup=dialog]")'),
        true,
    );
    assert.equal(
        await evaluate(
            'document.querySelector("[data-shell-content]").getBoundingClientRect().bottom <= document.querySelector("[data-transfer-slot]").getBoundingClientRect().top',
        ),
        true,
    );
    await evaluate('document.querySelector("[data-transfer-slot] aside > button").click()');
    await wait(
        'document.querySelector("[data-transfer-slot] aside > button").getAttribute("aria-expanded") === "true"',
    );
    assert.equal(
        await evaluate(
            'document.querySelector("[data-shell-content]").getBoundingClientRect().bottom <= document.querySelector("[data-transfer-slot]").getBoundingClientRect().top',
        ),
        true,
    );
    await evaluate('document.querySelector("[data-transfer-slot] aside > button").click()');
    console.log('PASS: mobile RTL drawer, focus restoration and non-overlapping collapsed/expanded transfer slot.');
    assert.deepEqual(runtimeErrors, []);
    const image = await cdp('Page.captureScreenshot', { format: 'png' });
    const screenshot = join(temp, 'file-manager-rtl-mobile.png');
    await writeFile(screenshot, Buffer.from(image.data, 'base64'));
    console.log(
        'PASS: production Chromium interaction, selection, mixed and named copy, context menu, folder picker, conflict recovery, drag/drop, navigation, rename, saved browser download bytes and filename, restore, purge confirmation, deletion status, file properties, revision-fenced metadata, inert text, decoded PNG/WAV/MP4, rendered PDF navigation/zoom, inert DOCX/ODT, malformed documents, favorites/recent additions, bulk metadata, matching content, version history/restore, OPFS pin/export/unpin, global trash pagination, nested location and restore, and mobile RTL.',
    );
    console.log('Synthetic fixture screenshot: ' + screenshot);
    await cdp('Page.navigate', { url: base + '/login' });
    await wait('!!document.querySelector("#auth-email") && !!document.querySelector("button[type=submit]")');
    assert.equal(await evaluate('document.querySelector("label[for=auth-email]").control.id'), 'auth-email');
    assert.equal(await evaluate('document.querySelector("#auth-password").type'), 'password');
    assert.equal(
        await evaluate('Array.from(document.links).some(a=>a.getAttribute("href")==="/auth/google/redirect")'),
        true,
    );
    await cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'dark' }] });
    await wait('document.documentElement.classList.contains("dark")');
    await cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'light' }] });
    await wait('!document.documentElement.classList.contains("dark")');
    await input('#auth-email', 'fixture@example.test');
    await evaluate('document.querySelector("#auth-remember").click()');
    assert.equal(await evaluate('new FormData(document.querySelector("form")).get("email")'), 'fixture@example.test');
    assert.equal(await evaluate('new FormData(document.querySelector("form")).get("remember")'), 'true');
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    assert.deepEqual(runtimeErrors, []);
    const authImage = await cdp('Page.captureScreenshot', { format: 'png' });
    const authScreenshot = join(temp, 'auth-starter-kit-mobile.png');
    await writeFile(authScreenshot, Buffer.from(authImage.data, 'base64'));
    console.log(
        'PASS: UI SDK login field/label/button, Google link, system theme switching, form field serialization and mobile containment.',
    );
    console.log('Synthetic auth screenshot: ' + authScreenshot);
    await wait(
        'getComputedStyle(document.querySelector("main")).direction === "rtl" && document.querySelector("h1").textContent === "ورود"',
    );
    for (const [path, expected, fields] of [
        ['/register', 'ایجاد حساب', ['name', 'email', 'password', 'password_confirmation']],
        ['/forgot-password', 'بازیابی حساب', ['email']],
        ['/reset-password/fixture-token', 'بازنشانی رمز عبور', ['email', 'token', 'password', 'password_confirmation']],
        ['/verify-email', 'تأیید ایمیل', []],
        ['/reset-password/expired', 'پیوند بازنشانی منقضی شده', null],
    ]) {
        await cdp('Page.navigate', { url: base + path });
        await wait('document.querySelector("h1")?.textContent === ' + JSON.stringify(expected));
        assert.equal(
            await evaluate(
                'getComputedStyle(document.querySelector("main")).direction === "rtl" && document.documentElement.scrollWidth <= innerWidth',
            ),
            true,
        );
        if (fields === null) {
            assert.equal(await evaluate('!document.querySelector("form")'), true);
        } else {
            assert.deepEqual(await evaluate('Array.from(new FormData(document.querySelector("form")).keys())'), fields);
        }
        if (path === '/reset-password/fixture-token') {
            assert.equal(
                await evaluate(
                    'document.querySelector("#auth-email").readOnly && new FormData(document.querySelector("form")).get("token") === "fixture-token"',
                ),
                true,
            );
        }
    }
    assert.deepEqual(runtimeErrors, []);
    console.log(
        'PASS: all six auth modes, Persian RTL, recovery and verification form contracts, expired-link fallback.',
    );
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await cdp('Page.navigate', { url: base + '/admin' });
    await wait('location.pathname === "/admin" && !!document.querySelector("main table")');
    await wait('document.body.innerText.includes("3 / 16")');
    assert.equal(await evaluate('document.body.innerText.includes("8.0 MiB/s")'), true);
    await button('ویرایش سیاست');
    await wait('!!document.querySelector("form input[type=password]")');
    assert.equal(await evaluate('document.querySelectorAll("form input[type=number]").length'), 8);
    await evaluate(`(() => {
        const values = [32, 8, 2, 2, 64, 64, 64, 128];
        const fields = Array.from(document.querySelectorAll('form input[type="number"]'));
        if (fields.length !== values.length) throw new Error('unexpected QoS numeric field count');
        fields.forEach((field, index) => {
            Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(field, String(values[index]));
            field.dispatchEvent(new Event('input', { bubbles: true }));
        });
        document.querySelector('form input[type="checkbox"]').click();
    })()`);
    await input('form input[type=password]', 'fixture-current-password');
    await button('ذخیره');
    await wait('document.body.innerText.includes("ذخیره شد")');
    assert.equal(meshQosUpdates.length, 1);
    assert.deepEqual(meshQosUpdates[0], {
        revision: 1,
        global_limit: 32,
        account_limit: 8,
        direction_limit: 2,
        peer_limit: 2,
        upload_mib: 64,
        download_mib: 64,
        fleet_mib: 64,
        free_reserve_mib: 128,
        adaptive_enabled: true,
        password_present: true,
    });
    await wait('document.body.innerText.includes("3 / 32")');
    assert.equal(await evaluate('document.body.innerText.includes("fixture-current-password")'), false);
    console.log(
        'PASS: Mesh QoS live snapshot, revisioned password-confirmed policy update, adaptive toggle and refresh.',
    );
    assert.equal(await evaluate('document.querySelector("h1")?.textContent?.trim()'), 'نمای کلی سیستم');
    assert.equal(await evaluate('document.querySelectorAll("main table tbody tr").length'), 1);
    assert.equal(await evaluate('document.body.innerText.includes("0.75")'), true);
    assert.equal(await evaluate('document.body.innerText.includes("3 ms")'), true);
    assert.equal(await evaluate('document.body.innerText.includes("undefined")'), false);
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    assert.deepEqual(runtimeErrors, []);
    await cdp('Page.navigate', { url: base + '/admin?telemetry=missing' });
    await wait('location.search === "?telemetry=missing" && !!document.querySelector("main table")');
    assert.equal(await evaluate('document.body.innerText.includes("undefined")'), false);
    assert.equal(await evaluate('document.body.innerText.includes("NaN")'), false);
    assert.deepEqual(runtimeErrors, []);
    console.log('PASS: admin dashboard metrics, missing telemetry, audit log table and 390px RTL containment.');
    await cdp('Page.navigate', { url: base + '/sharing' });
    await wait('location.pathname === "/sharing" && !!document.body && document.body.innerText.includes("#7")');
    await button('اشتراک جدید');
    await wait('!!document.querySelector("#share-target-id")');
    await input('#share-target-id', '7');
    await button('ایجاد لینک اشتراک');
    await wait('document.body.innerText.includes("share-token-fixture-")');
    await evaluate(
        `Array.from(document.querySelectorAll('main nav button')).find(b => b.textContent.includes('اشتراک با من')).click()`,
    );
    await wait('document.body.innerText.includes("#77")');
    await evaluate(
        `Array.from(document.querySelectorAll('main nav button')).find(b => b.textContent.includes('درخواست‌های فایل')).click()`,
    );
    await wait('document.body.innerText.includes("Client invoices")');
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    assert.deepEqual(runtimeErrors, []);
    console.log('PASS: production sharing page (links, incoming, file requests) and 390px RTL containment.');
    await cdp('Page.navigate', { url: base + '/sharing/workspaces' });
    await wait(
        'location.pathname === "/sharing/workspaces" && !!document.body && document.body.innerText.includes("Team Vault")',
    );
    await button('باز کردن');
    await wait('document.body.innerText.includes("Notes.txt")');
    await evaluate(
        `Array.from(document.querySelectorAll('main nav button')).find(b => b.textContent.includes('دیدگاه‌ها')).click()`,
    );
    await wait('document.body.innerText.includes("Initial review")');
    await evaluate(
        `Array.from(document.querySelectorAll('main nav button')).find(b => b.textContent.includes('فعالیت‌ها')).click()`,
    );
    await wait('document.body.innerText.includes("Workspace created")');
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    assert.deepEqual(runtimeErrors, []);
    console.log('PASS: production workspaces page (files, comments, activity) and 390px RTL containment.');
    await cdp('Page.navigate', { url: base + '/storage-network' });
    const quickPanel = `document.querySelector('[aria-labelledby="quick-drive-title"]')`;
    await wait('!!' + quickPanel + '?.querySelector("button")');
    await evaluate(quickPanel + '.querySelector("button").click()');
    await wait('!!' + quickPanel + '?.querySelector("a")');
    assert.equal(
        await evaluate(quickPanel + '.querySelector("a").href'),
        'https://t.me/roxi_fixture?text=' + quickCode,
    );
    const quickDetails = await evaluate(quickPanel + '.innerText');
    assert.ok(quickDetails.includes('@roxi_fixture'));
    assert.ok(quickDetails.includes('8192'));
    assert.ok(quickDetails.includes('1024'));
    assert.ok(quickDetails.includes('انتقال فایل هنوز فعال نیست'));
    quickState = 'observed';
    await cdp('Page.reload');
    await wait(quickPanel + '?.innerText.includes("71623")');
    assert.equal(await evaluate(quickPanel + '.querySelector("a")'), null);
    await evaluate(quickPanel + '.querySelector("button").click()');
    await wait(quickPanel + '?.innerText.includes("@roxi_fixture")');
    assert.equal(quickState, 'paired');
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    console.log('PASS: Quick Drive pairing with a synthetic private message and explicit confirmation.');
    await cdp('Page.reload');
    const channelPanel = `document.querySelector('[data-managed-channel-drives]')`;
    await wait('!!' + channelPanel + '?.querySelector("input")');
    await evaluate(`(() => {
        const input = ${channelPanel}.querySelector("input");
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
        setter.call(input, "Archive Vault");
        input.dispatchEvent(new Event("input", { bubbles: true }));
    })()`);
    await evaluate(
        `Array.from(${channelPanel}.querySelectorAll("button")).find(b => b.textContent.includes("اتصال کانال خصوصی")).click()`,
    );
    await wait(channelPanel + '?.innerText.includes(' + JSON.stringify(channelCode) + ')');
    assert.ok((await evaluate(channelPanel + '.innerText')).includes('@roxi_fixture'));
    channelChallengeState = 'observed';
    await cdp('Page.reload');
    await wait(channelPanel + '?.innerText.includes("-1007778889991")');
    await evaluate(
        `Array.from(${channelPanel}.querySelectorAll("button")).find(b => b.textContent.includes("تأیید کانال خصوصی")).click()`,
    );
    await wait(channelPanel + '?.innerText.includes("Archive Vault")');
    assert.equal(channelDrives.length, 1);
    channelDrives[0].state = 'permission_lost';
    channelDrives[0].permission_loss_reason = 'service_missing_post_rights';
    await cdp('Page.reload');
    await wait(channelPanel + '?.innerText.includes("نقص دسترسی")');
    await evaluate(
        `Array.from(${channelPanel}.querySelectorAll("button")).find(b => b.textContent.includes("درخواست بررسی مجدد دسترسی")).click()`,
    );
    await wait(channelPanel + '?.innerText.includes("در انتظار بررسی مجدد")');
    assert.equal(channelDrives[0].recovery_requested, true);
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    console.log(
        'PASS: Private Channel Drive challenge, confirmation, permission-loss recovery UI, and RTL containment.',
    );
    inboxDrives = [
        {
            id: '97',
            label: 'Quick Drive',
            destination_kind: 'direct_user',
            destination_title: null,
            state: 'active',
            inbox_allowed: true,
            inbox_enabled: false,
            inbox_directory_id: null,
            inbox_cursor_message_id: 44,
            inbox_last_drained_at_unix: '1765110100',
            inbox_last_error: null,
            pending_count: 0,
            imported_count: 1,
            missing_count: 1,
        },
    ];
    inboxReceipts = [
        {
            id: '501',
            drive_id: '97',
            peer_kind: 'direct_user',
            message_id: 41,
            filename: 'notes-inbox.pdf',
            mime_type: 'application/pdf',
            size_bytes: '4096',
            media_kind: 'document',
            is_protected_payload: false,
            state: 'imported',
            file_id: '881',
            failure_reason: null,
            message_date_unix: '1765110050',
        },
        {
            id: '502',
            drive_id: '97',
            peer_kind: 'direct_user',
            message_id: 42,
            filename: 'retry-me.zip',
            mime_type: 'application/zip',
            size_bytes: '8192',
            media_kind: 'document',
            is_protected_payload: false,
            state: 'quota_exceeded',
            file_id: null,
            failure_reason: 'quota_exceeded',
            message_date_unix: '1765110060',
        },
        {
            id: '503',
            drive_id: '97',
            peer_kind: 'direct_user',
            message_id: 43,
            filename: 'vault.roxif',
            mime_type: 'application/x-roxifile-encrypted',
            size_bytes: '2048',
            media_kind: 'document',
            is_protected_payload: true,
            state: 'skipped_protected',
            file_id: null,
            failure_reason: 'protected_payload_excluded',
            message_date_unix: '1765110070',
        },
        {
            id: '504',
            drive_id: '97',
            peer_kind: 'direct_user',
            message_id: 44,
            filename: 'deleted.mp3',
            mime_type: 'audio/mpeg',
            size_bytes: '1024',
            media_kind: 'audio',
            is_protected_payload: false,
            state: 'source_missing',
            file_id: null,
            failure_reason: 'source_message_missing',
            message_date_unix: '1765110080',
        },
    ];
    await cdp('Page.reload');
    const inboxPanel = `document.querySelector('[data-managed-telegram-inbox]')`;
    await wait(inboxPanel + '?.innerText.includes("notes-inbox.pdf")');
    const inboxText = await evaluate(inboxPanel + '.innerText');
    assert.ok(inboxText.includes('رمزنشده'), 'Inbox must disclose plaintext visibility in Persian');
    assert.ok(inboxText.includes('رمزنگاری‌شده (ردشده)'), 'Protected payload must show excluded status');
    assert.ok(inboxText.includes('پیام اصلی در تلگرام دیگر در دسترس نیست'), 'Missing source must be disclosed');
    await evaluate(
        `Array.from(${inboxPanel}.querySelectorAll("button")).find(b => b.textContent.includes("فعال‌سازی صندوق")).click()`,
    );
    await wait(inboxPanel + '?.innerText.includes("صندوق فعال")');
    assert.equal(inboxDrives[0].inbox_enabled, true);
    await evaluate(
        `Array.from(${inboxPanel}.querySelectorAll("button")).find(b => b.textContent.includes("تلاش مجدد")).click()`,
    );
    await wait(inboxPanel + '?.querySelector("[data-inbox-receipt=\\"502\\"]")?.innerText.includes("در انتظار")');
    assert.equal(inboxReceipts.find((r) => r.id === '502').state, 'pending');
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    console.log(
        'PASS: Opt-in Telegram Inbox toggle, plaintext disclosure, receipt statuses, retry, and 390px RTL containment.',
    );
    await cdp('Page.navigate', { url: base + '/music' });
    await wait(
        'location.pathname === "/music" && !!document.body && document.body.innerText.includes("Midnight Prelude")',
    );
    assert.equal(await evaluate('!!document.querySelector("header [data-slot=\\"segmented-control\\"]")'), true);
    musicAware = true;
    const musicReportsBefore = playbackReports.length;
    await evaluate(
        `document.querySelector('[data-player-slot] audio').muted=true;document.querySelector('button[aria-label*="Midnight Prelude"]:not([aria-pressed])').click()`,
        true,
    );
    await wait('document.querySelector("[data-player-slot] audio")?.currentTime>0.15');
    for (let i = 0; i < 60 && playbackReports.length === musicReportsBefore; i++) await sleep(100);
    assert.ok(playbackReports.length > musicReportsBefore, 'production Music player emits native buffer feedback');
    await evaluate('document.querySelector("[data-player-slot] audio").pause()');
    const musicPaused = playbackReports.length;
    await sleep(4200);
    assert.equal(playbackReports.length, musicPaused, 'paused Music player stops reporting');
    musicAware = false;
    console.log('PASS: production Music player native audio buffer reporting and pause cleanup.');
    await evaluate(`document.querySelector('button[aria-label*="Midnight Prelude"][aria-pressed]').click()`);
    await wait(`!!document.querySelector('button[aria-label*="Midnight Prelude"][aria-pressed="true"]')`);
    await evaluate(
        `Array.from(document.querySelectorAll('main nav button')).find(b => b.textContent.includes('لیست‌های پخش')).click()`,
    );
    await wait('document.body.innerText.includes("Focus Mix")');
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    assert.deepEqual(runtimeErrors, []);
    console.log('PASS: production Music workspace (library, favorites, playlists) and 390px RTL containment.');
    await evaluate(
        `Array.from(document.querySelectorAll('main nav button')).find(b => b.textContent.includes('کتابخانه')).click()`,
    );
    await wait(
        `!!Array.from(document.querySelectorAll('main button')).find(b => b.textContent.includes('همگام‌سازی تلگرام'))`,
    );
    await evaluate(
        `Array.from(document.querySelectorAll('main button')).find(b => b.textContent.includes('همگام‌سازی تلگرام')).click()`,
    );
    await wait(
        '!!document.querySelector("dialog[open][aria-modal=true]") && document.querySelector("dialog[open]").innerText.includes("Synth Radio") && document.querySelector("dialog[open]").innerText.includes("Ambient Collectors") && document.querySelector("dialog[open]").innerText.includes("Saved Messages")',
    );
    assert.ok(
        telegramDialogRequests.some((q) => q.includes('limit=80')),
        'First page fits into a single 100-dialog RPC including lookahead',
    );
    const firstOpenRequests = telegramDialogRequests.length;
    assert.equal(firstOpenRequests, 1, 'Initial open fetches only one dialog page');
    assert.ok(
        await evaluate(`(() => {
        const control = document.querySelector('header [data-slot="segmented-control"]');
        const bounds = control.getBoundingClientRect();
        const header = control.closest('header').getBoundingClientRect();
        return bounds.top >= header.top && bounds.bottom <= header.bottom;
    })()`),
        'Workspace controls stay within the mobile header',
    );
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] footer button')).find(b => b.textContent.trim() === 'بستن').click()`,
    );
    await wait('!document.querySelector("dialog[open]")');
    telegramBusy = true;
    await evaluate(
        `Array.from(document.querySelectorAll('main button')).find(b => b.textContent.includes('همگام‌سازی تلگرام')).click()`,
    );
    await wait('!!document.querySelector("dialog[open]")');
    await sleep(400);
    assert.ok(
        await evaluate('document.querySelector("dialog[open]").innerText.includes("Synth Radio")'),
        'Reopening the picker while Telegram is busy must still show recent channels',
    );
    assert.equal(telegramDialogRequests.length, firstOpenRequests, 'Reopen must not contend for the session');
    telegramBusy = false;
    assert.equal(musicDocumentsRequests, 0, 'Browsing does not load indexed documents');
    await evaluate(`(() => {
        const input = document.querySelector('dialog[open] input[type="search"]');
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setter.call(input, 'unmatched title');
        input.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    await sleep(800);
    assert.equal(telegramDialogRequests.length, firstOpenRequests, 'An incomplete title must not scan Telegram');
    await evaluate(`(() => {
        const input = document.querySelector('dialog[open] input[type="search"]');
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setter.call(input, '@special_choices');
        input.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    await wait(
        'document.querySelector("dialog[open]").innerText.includes("Special Choices Audio") && !document.querySelector("dialog[open]").innerText.includes("Synth Radio")',
    );
    assert.ok(
        telegramDialogRequests.some(
            (q) => q.includes('special_choices') && q.includes('limit=1') && q.includes('exact=true'),
        ),
        'Typing @special_choices triggers automatic server-side dialog lookup',
    );
    await evaluate(`(() => {
        const input = document.querySelector('dialog[open] input[type="search"]');
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setter.call(input, '');
        input.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    await wait('document.querySelector("dialog[open]").innerText.includes("Synth Radio")');
    await wait(
        '(() => { const b = Array.from(document.querySelectorAll("dialog[open] button")).find(el => el.textContent.includes("بارگذاری بیشتر")); return !!b && !b.disabled; })()',
    );
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] button')).find(el => el.textContent.includes('بارگذاری بیشتر')).click()`,
    );
    await wait(
        'document.querySelector("dialog[open]").innerText.includes("Special Choices Audio") && !Array.from(document.querySelectorAll("dialog[open] button")).some(el => el.textContent.includes("بارگذاری بیشتر"))',
    );
    assert.equal(
        await evaluate(
            '(() => { const d = document.querySelector("dialog[open]"); return !!d && d.scrollWidth <= d.clientWidth; })()',
        ),
        true,
        'Music Telegram sync modal stays horizontally contained in 390px RTL',
    );
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] [role="group"] button')).find(b => b.textContent.includes('کانال‌ها')).click()`,
    );
    await wait(
        'document.querySelector("dialog[open]").innerText.includes("Synth Radio") && !document.querySelector("dialog[open]").innerText.includes("Ambient Collectors")',
    );
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] [role="group"] button')).find(b => b.textContent.includes('همه')).click()`,
    );
    await wait('document.querySelector("dialog[open]").innerText.includes("Ambient Collectors")');
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] label')).find(l => l.innerText.includes('Synth Radio')).querySelector('input[type="checkbox"]').click()`,
    );
    await wait('document.querySelector("dialog[open]").innerText.includes("1 مورد انتخاب‌شده")');
    const dialogReqCountBeforeLocalFilter = telegramDialogRequests.length;
    await evaluate(`(() => {
        const input = document.querySelector('dialog[open] input[type="search"]');
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setter.call(input, 'Ambient');
        input.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    await wait(
        'document.querySelector("dialog[open]").innerText.includes("Ambient Collectors") && !document.querySelector("dialog[open]").innerText.includes("Synth Radio")',
    );
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] label')).find(l => l.innerText.includes('Ambient Collectors')).querySelector('input[type="checkbox"]').click()`,
    );
    await wait(
        '(() => { const b = Array.from(document.querySelectorAll("dialog[open] footer button")).find(el => el.textContent.includes("افزودن و همگام‌سازی (2)")); return !!b && !b.disabled; })()',
    );
    await sleep(800);
    assert.equal(
        telegramDialogRequests.length,
        dialogReqCountBeforeLocalFilter,
        'Typing a filter matching locally loaded dialogs must not trigger an extra Telegram search',
    );
    await evaluate(`(() => {
        const input = document.querySelector('dialog[open] input[type="search"]');
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setter.call(input, '');
        input.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    await wait(
        'document.querySelector("dialog[open]").innerText.includes("2 مورد انتخاب‌شده") && document.querySelector("dialog[open]").innerText.includes("افزودن و همگام‌سازی (2)")',
    );
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] footer button')).find(b => b.textContent.includes('افزودن و همگام‌سازی (2)')).click()`,
    );
    await wait('document.querySelector("dialog[open]").innerText.includes("2 منبع همگام‌سازی شد")');
    assert.equal(syncedMediaChatIds.length, 2, 'batch sync triggers sync-live for all selected channels');
    assert.equal(mediaChats.length, 2, 'batch sync creates/upserts media chats for all selected channels');
    assert.ok(telegramDialogRequests.some((q) => q.includes('offset=3') && q.includes('limit=200')));
    const afterSync = telegramDialogRequests.length;
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] footer button')).find(b => b.textContent.trim() === 'بستن').click()`,
    );
    await wait('!document.querySelector("dialog[open]")');
    musicAccount = '54321';
    await evaluate(
        `Array.from(document.querySelectorAll('main button')).find(b => b.textContent.includes('همگام‌سازی تلگرام')).click()`,
    );
    await wait('document.querySelector("dialog[open]")?.innerText.includes("همگام‌سازی همه")');
    assert.equal(telegramDialogRequests.length, afterSync, 'Saved sources open without Telegram discovery');
    assert.equal(musicDocumentsRequests, 0, 'Documents stay collapsed until requested');
    await evaluate(`document.querySelector('dialog[open] summary').click()`);
    await wait('document.querySelector("dialog[open] details[open]")?.innerText.includes("Radio Test.wav")');
    assert.equal(musicDocumentsRequests, 1);
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] nav button')).find(b => b.textContent.includes('کانال‌ها')).click()`,
    );
    await wait('document.querySelector("dialog[open]").innerText.includes("Synth Radio")');
    assert.equal(telegramDialogRequests.length, afterSync + 1, 'Rebound Telegram account cannot reuse old dialogs');
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] footer button')).find(b => b.textContent.trim() === 'بستن').click()`,
    );
    await wait('!document.querySelector("dialog[open]")');
    await evaluate(
        `document.querySelector('[data-player-slot] audio').muted=true;document.querySelector('[data-music-track="1002"] button').click()`,
        true,
    );
    await wait('!!document.querySelector("[data-playback-retry]")');
    musicStreamUnavailable = false;
    await evaluate('document.querySelector("[data-playback-retry]").click()', true);
    await wait('document.querySelector("[data-player-slot] audio").currentTime > 0.2');
    const starts = musicStreamReads;
    await evaluate(`document.querySelector('[data-music-track="1002"] button').click()`, true);
    await wait('document.querySelector("[data-player-slot] audio").paused');
    assert.ok(
        await evaluate('document.querySelector("[data-player-slot] audio").currentTime > 0.15'),
        'Pausing from the row preserves playback position',
    );
    await evaluate(`document.querySelector('[data-music-track="1002"] button').click()`, true);
    await wait('!document.querySelector("[data-player-slot] audio").paused');
    assert.equal(musicStreamReads, starts, 'Resume must not reopen the Telegram stream');
    await evaluate(`window.musicAudio = document.querySelector('[data-player-slot] audio');
        Array.from(document.querySelectorAll('main nav button')).find(b => b.textContent.includes('لیست‌های پخش')).click()`);
    await wait('document.body.innerText.includes("Focus Mix")');
    assert.ok(
        await evaluate(
            `window.musicAudio === document.querySelector('[data-player-slot] audio') && !window.musicAudio.paused`,
        ),
        'Inertia navigation keeps the same audio playing',
    );
    assert.ok(
        await evaluate(
            `document.querySelector('[data-shell-content]').getBoundingClientRect().bottom <= document.querySelector('[data-player-slot]').getBoundingClientRect().top`,
        ),
        'The player does not overlay the library',
    );
    await evaluate('document.querySelector("[data-player-slot] audio").pause()');
    assert.deepEqual(runtimeErrors, []);
    console.log(
        'PASS: production Music Telegram sync modal (auto-load, filter, search, multi-select batch sync) and 390px RTL containment.',
    );
    await cdp('Page.navigate', { url: base + '/gallery' });
    await wait('location.pathname === "/gallery" && !!document.body && document.body.innerText.includes("Pixel.png")');
    assert.equal(await evaluate('document.querySelectorAll("[data-gallery-item]").length'), 2);
    await evaluate(
        `(() => { const b = document.querySelector('[data-gallery-item="13"] button'); b.focus(); b.click(); })()`,
    );
    await wait('!!document.querySelector("[role=dialog]")');
    assert.equal(await evaluate('!!document.querySelector("[role=dialog] img")'), true);
    await evaluate(`document.querySelector('[role="dialog"] button[aria-label="بستن نمایشگر"]').click()`);
    await wait('!document.querySelector("[role=dialog]")');
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    assert.deepEqual(runtimeErrors, []);
    console.log('PASS: production Gallery workspace (grid, viewer, close) and 390px RTL containment.');
    const savedFiles = files.slice();
    files.length = 0;
    for (let i = 0; i < 150; i++) {
        const fid = String(90000 + i);
        const fname = 'Large-' + String(i).padStart(3, '0') + '.bin';
        files.push(file(fid, fname, null, false));
    }
    await cdp('Page.navigate', { url: base + '/files' });
    await wait('location.pathname === "/files" && !!document.querySelector("[data-testid=page-size-select]")');
    await evaluate(`(() => {
        const sel = document.querySelector('[data-testid="page-size-select"]');
        const setter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set;
        setter.call(sel, '200');
        sel.dispatchEvent(new Event('change', { bubbles: true }));
    })()`);
    await wait('document.querySelector("[data-virtualized=true]") !== null');
    const virtualizedDomRows = await evaluate('document.querySelectorAll("tr[data-entry]").length');
    assert.ok(
        virtualizedDomRows >= 5 && virtualizedDomRows < 80,
        'virtualized table bounds DOM rows: ' + virtualizedDomRows,
    );
    await evaluate(`(() => {
        const sel = document.querySelector('[data-testid="page-size-select"]');
        const setter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set;
        setter.call(sel, '25');
        sel.dispatchEvent(new Event('change', { bubbles: true }));
    })()`);
    await wait('document.querySelectorAll("tr[data-entry^=\\"file:\\"]").length === 25');
    await input('[data-testid="goto-page-input"]', '3');
    await evaluate('document.querySelector("[data-testid=goto-page-submit]").click()');
    await wait(
        'document.querySelectorAll("tr[data-entry]").length === 25 && !!document.body && document.body.innerText.includes("Large-099.bin")',
    );
    await evaluate('localStorage.removeItem("roxifile.files.per_page")');
    files.length = 0;
    files.push(...savedFiles);
    console.log(
        'PASS: TanStack Table/Virtual bounded DOM rows, configurable page size (25/200), and go-to-page navigation.',
    );
    const beforeClipboardFiles = files.map((f) => ({ ...f }));
    files.push(file('99001', 'Clipboard-Source.txt', null, false));
    await cdp('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
    await wait('innerWidth === 1280');
    await cdp('Page.navigate', { url: base + '/files' });
    await wait('location.pathname === "/files" && !!document.querySelector("[data-testid=sidebar-resizer]")');
    const resizeDir = await evaluate('document.querySelector("[data-app-shell]").getAttribute("dir")');
    const widenKey = resizeDir === 'rtl' ? 'ArrowLeft' : 'ArrowRight';
    assert.equal(
        await evaluate('document.querySelector("[data-testid=sidebar-resizer]").getAttribute("aria-valuenow")'),
        '240',
    );
    await evaluate(`(() => {
        const el = document.querySelector('[data-testid="sidebar-resizer"]');
        el.focus();
        for (let i = 0; i < 2; i++) {
            el.dispatchEvent(new KeyboardEvent('keydown', { key: ${JSON.stringify(widenKey)}, bubbles: true, cancelable: true }));
        }
    })()`);
    await wait('document.querySelector("[data-testid=sidebar-resizer]").getAttribute("aria-valuenow") === "272"');
    assert.equal(await evaluate('localStorage.getItem("roxifile.shell.sidebar_width")'), '272');
    await cdp('Page.navigate', { url: base + '/files' });
    await wait(
        'location.pathname === "/files" && document.querySelector("[data-testid=sidebar-resizer]")?.getAttribute("aria-valuenow") === "272"',
    );
    await evaluate(`(() => {
        const el = document.querySelector('[data-testid="sidebar-resizer"]');
        el.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    })()`);
    await wait('document.querySelector("[data-testid=sidebar-resizer]").getAttribute("aria-valuenow") === "240"');
    await evaluate('localStorage.removeItem("roxifile.shell.sidebar_width")');
    await wait(
        '!!document.querySelector(\'tr[data-entry="file:99001"]\') && !!document.querySelector(\'tr[data-entry="directory:8"]\')',
    );
    await evaluate(`document.querySelector('tr[data-entry="file:99001"]').click()`);
    await wait('document.querySelector(\'tr[data-entry="file:99001"]\')?.getAttribute("aria-selected") === "true"');
    await evaluate(
        `document.querySelector('tr[data-entry="file:99001"]').dispatchEvent(new KeyboardEvent('keydown', { key: 'c', ctrlKey: true, bubbles: true, cancelable: true }))`,
    );
    await wait('!!document.querySelector("[data-testid=catalog-clipboard-bar]")');
    await evaluate(
        `document.querySelector('tr[data-entry="directory:8"]').dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))`,
    );
    await wait(
        'location.search.includes("directory=8") && !!document.querySelector("[data-testid=catalog-clipboard-paste]") && !document.querySelector("[data-testid=catalog-clipboard-paste]").disabled',
    );
    await evaluate('document.querySelector("[data-testid=catalog-clipboard-paste]").click()');
    await wait(
        'Array.from(document.querySelectorAll(\'tr[data-entry^="file:"]\')).some(r => r.textContent.includes("Clipboard-Source.txt"))',
    );
    assert.equal(await evaluate('!!document.querySelector("[data-testid=catalog-clipboard-bar]")'), true);
    await evaluate(
        `Array.from(document.querySelectorAll('tr[data-entry^="file:"]')).find(r => r.textContent.includes('Clipboard-Source.txt')).click()`,
    );
    await wait(
        'Array.from(document.querySelectorAll(\'tr[data-entry^="file:"]\')).find(r => r.textContent.includes("Clipboard-Source.txt"))?.getAttribute("aria-selected") === "true"',
    );
    await evaluate(
        `Array.from(document.querySelectorAll('tr[data-entry^="file:"]')).find(r => r.textContent.includes('Clipboard-Source.txt')).dispatchEvent(new KeyboardEvent('keydown', { key: 'x', ctrlKey: true, bubbles: true, cancelable: true }))`,
    );
    await wait('!!document.querySelector("[data-testid=catalog-clipboard-bar]")');
    await evaluate(`document.querySelector('[aria-label] a[href="/files"]').click()`);
    await wait(
        'location.pathname === "/files" && !location.search.includes("directory=8") && !!document.querySelector("[data-testid=catalog-clipboard-paste]") && !document.querySelector("[data-testid=catalog-clipboard-paste]").disabled',
    );
    await evaluate('document.querySelector("[data-testid=catalog-clipboard-paste]").click()');
    await wait('!document.querySelector("[data-testid=catalog-clipboard-bar]")');
    await evaluate('sessionStorage.removeItem("roxifile.catalog.clipboard")');
    files.length = 0;
    files.push(...beforeClipboardFiles);
    await cdp('Page.navigate', { url: base + '/account' });
    await wait('location.pathname === "/account" && !!document.querySelector("main nav button")');
    await chooseLocale({ evaluate, wait }, 'fa');
    await evaluate(
        `Array.from(document.querySelectorAll('main nav button')).find(b => b.textContent.includes('امنیت و نشست‌ها')).click()`,
    );
    await wait('!!document.querySelector("#change-current")');
    await input('#change-current', 'wrong-current-pass');
    await input('#change-new', 'new-password-1234');
    await input('#change-confirm', 'new-password-1234');
    await button('تغییر رمز عبور');
    await wait('!!document.querySelector("#change-current-error")');
    assert.equal(
        await evaluate('document.querySelector("#change-current-error")?.textContent?.trim()'),
        'رمز عبور فعلی نادرست است.',
    );
    console.log(
        'PASS: desktop resizable sidebar persistence, catalog clipboard Copy/Cut/Paste, and Persian localized validation.',
    );
    await cdp('Page.navigate', { url: base + '/files' });
    await wait('location.pathname === "/files" && !!document.querySelector("[data-testid=route-announcer]")');
    assert.equal(
        await evaluate(
            '(() => { const el = document.querySelector("[data-testid=route-announcer]"); return el.getAttribute("role") === "status" && el.getAttribute("aria-live") === "polite" && el.textContent.trim().length > 0; })()',
        ),
        true,
    );
    await button('پوشه جدید');
    await wait('!!document.querySelector("dialog[open][aria-modal=true][aria-labelledby]")');
    assert.equal(
        await evaluate(
            '(() => { const d = document.querySelector("dialog[open]"); const h = document.getElementById(d.getAttribute("aria-labelledby")); return !!h && h.textContent.trim().length > 0; })()',
        ),
        true,
    );
    await evaluate('document.querySelector("dialog[open]").dispatchEvent(new Event("cancel", { cancelable: true }))');
    await wait('!document.querySelector("dialog[open]")');
    await wait('!!document.querySelector("tr[data-entry] button[aria-label^=\\"عملیات \\"]")');
    await evaluate('document.querySelector("tr[data-entry] button[aria-label^=\\"عملیات \\"]").click()');
    await wait('!!document.querySelector("[role=menu] [role=menuitem]")');
    const firstMenuText = await evaluate('document.activeElement?.textContent?.trim()');
    await evaluate(
        'document.querySelector("[role=menu]").dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true, cancelable: true }))',
    );
    const lastMenuText = await evaluate('document.activeElement?.textContent?.trim()');
    assert.notEqual(lastMenuText, firstMenuText);
    await evaluate(
        'document.querySelector("[role=menu]").dispatchEvent(new KeyboardEvent("keydown", { key: "Home", bubbles: true, cancelable: true }))',
    );
    assert.equal(await evaluate('document.activeElement?.textContent?.trim()'), firstMenuText);
    await evaluate(
        'document.querySelector("[role=menu]").dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }))',
    );
    await wait('!document.querySelector("[role=menu]")');
    await cdp('Page.navigate', { url: base + '/gallery' });
    await wait('location.pathname === "/gallery" && !!document.querySelector(\'[data-gallery-item="13"] button\')');
    await evaluate(
        `(() => { const b = document.querySelector('[data-gallery-item="13"] button'); b.focus(); b.click(); })()`,
    );
    await wait(
        '!!document.querySelector(\'[role="dialog"][aria-modal="true"][aria-labelledby="gallery-viewer-heading"]\')',
    );
    assert.equal(await evaluate('document.querySelector("[role=dialog]").contains(document.activeElement)'), true);
    await evaluate(
        'window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }))',
    );
    await wait('!document.querySelector("[role=dialog]")');
    assert.equal(
        await evaluate('document.activeElement === document.querySelector(\'[data-gallery-item="13"] button\')'),
        true,
    );
    console.log(
        'PASS: route announcer, modal aria-modal/aria-labelledby, menu arrow/Home/End/Escape navigation, and gallery focus restore.',
    );
    await runProductionUXAudit({ cdp, evaluate, wait, base, temp, sleep });
    await runMenuUXAudit({ cdp, evaluate, wait, base, temp, sleep });
    await evaluate(`document.querySelector('aside button[aria-haspopup="menu"]').click()`);
    await wait(
        `Array.from(document.querySelectorAll('[role="menuitem"]')).some(item=>item.textContent.trim()==='خروج')`,
    );
    await evaluate(
        `Array.from(document.querySelectorAll('[role="menuitem"]')).find(item=>item.textContent.trim()==='خروج').click()`,
    );
    await wait('location.pathname === "/login" && !!document.querySelector("#auth-email")');
    assert.equal(logoutRequests, 1, 'profile menu submits the sign-out POST');
    assert.deepEqual(runtimeErrors, []);
} finally {
    ws?.close();
    child.kill();
    server.close();
    if (child.exitCode === null && child.signalCode === null) await new Promise((r) => child.once('exit', r));
    await rm(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
