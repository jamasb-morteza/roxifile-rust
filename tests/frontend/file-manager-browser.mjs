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
import { createHash, generateKeyPairSync } from 'node:crypto';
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
    ['/verify-account', 'verify'],
]);
const page = (u) => ({
    component:
        u.pathname === '/'
            ? 'Welcome'
            : u.pathname === '/help'
              ? 'Help/Index'
              : u.pathname === '/offline'
                ? 'Offline/Index'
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
    props: {
        playbackOwner: u.pathname === '/' || authModes.has(u.pathname) ? undefined : '7',
        auth: u.pathname === '/' || authModes.has(u.pathname) ? undefined : { user: { id: '7', name: 'Fixture' } },
        ...(u.pathname === '/'
            ? { laravelVersion: 'fixture' }
            : u.pathname === '/missing-page'
              ? { error: { status: 404, message: 'Fixture missing resource' } }
              : authModes.has(u.pathname)
                ? {
                      mode: authModes.get(u.pathname),
                      google: ['/login', '/register'].includes(u.pathname),
                      email: ['/verify-account', '/reset-password/fixture-token'].includes(u.pathname)
                          ? 'fixture@example.test'
                          : undefined,
                      token: u.pathname === '/reset-password/fixture-token' ? 'fixture-token' : undefined,
                      ...(u.pathname === '/verify-account' && u.searchParams.get('tg_verify') === '1'
                          ? {
                                email_verification_enabled: false,
                                telegram_verification: {
                                    bot_username: 'roxi_verify_bot',
                                    deep_link: 'https://t.me/roxi_verify_bot?start=verify_fixture_nonce_1234',
                                    code_sent: true,
                                    expires_at_unix: '1796380900',
                                },
                            }
                          : {}),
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
                                state: musicStreamState === 'pending' ? 'pending' : 'authorized',
                                account_id: '12345',
                                home_dc: musicStreamState === 'pending' ? null : 2,
                                in_use: musicStreamState !== 'pending',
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
                    }),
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
let vaultsFixture = [
    {
        scope: 'connection',
        connection_id: '5',
        label: 'personal #12345',
        envelope: null,
        updated_at_unix: null,
    },
    {
        scope: 'managed_drive',
        connection_id: '5',
        drive_id: '5',
        destination_kind: 'direct_user',
        drive_state: 'active',
        label: 'Quick Drive Vault',
        envelope: null,
        updated_at_unix: null,
    },
];
let managedVaultPuts = 0;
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
const aliceRecipientKeys = generateKeyPairSync('rsa', {
    modulusLength: 3072,
    publicExponent: 0x10001,
});
const aliceRecipientSpkiDer = aliceRecipientKeys.publicKey.export({ type: 'spki', format: 'der' });
const aliceRecipientSpkiB64 = aliceRecipientSpkiDer.toString('base64');
const aliceRecipientFingerprint = createHash('sha256').update(aliceRecipientSpkiDer).digest('hex');

let trustedRecipients = [
    {
        id: '201',
        recipient_user_id: '9',
        recipient_device_id: '301',
        verified_fingerprint: aliceRecipientFingerprint,
        public_key_spki: aliceRecipientSpkiB64,
        label: 'Alice laptop',
        device_status: 'active',
    },
];
let encryptedGrantsOutgoing = [];
let encryptedGrantsIncoming = [
    {
        id: '600',
        owner_id: '9',
        file_id: '77',
        recipient_user_id: '7',
        recipient_device_id: '101',
        recipient_fingerprint: 'a'.repeat(64),
        header_b64: Buffer.alloc(64, 9).toString('base64'),
        wrapped_key_envelope: {
            version: 1,
            algorithm: 'RSA-OAEP-256',
            wrappedKey: Buffer.alloc(384, 4).toString('base64'),
        },
        replay_nonce: '1'.repeat(64),
        expires_at_unix: null,
        revoked_at_unix: null,
        access_count: 0,
    },
];
let nextEncryptedGrantId = 601;
let encryptedGrantConsumeCount = 0;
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
        rating: null,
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
let mediaPlaylistNextId = 1102;
let mediaPlaylistFolders = [];
let mediaPlaylistFolderNextId = 1301;
let mediaPlaylistSnapshotNextId = 1401;
const contribTrackFixture = {
    id: '1099',
    owner_user_id: '42',
    source_kind: 'chat',
    file_id: null,
    telegram_document_id: null,
    media_chat_id: null,
    external_message_id: null,
    copied_from_track_id: null,
    track_identity: 'chat:42:1099',
    title: 'Collab Jam',
    artist: 'Guest Artist',
    album: 'Shared Tapes',
    genre: 'Electronic',
    duration_seconds: 150,
    size_bytes: 1500000,
    mime_type: 'audio/mpeg',
    cover_file_id: null,
    favorite: false,
    rating: null,
    play_count: 0,
    total_listened_seconds: 0,
    completed_count: 0,
    skip_count: 0,
    last_played_at_unix: null,
    tags: [],
};
const mediaDiscoverFixture = {
    id: '1190',
    owner_id: '99',
    folder_id: null,
    name: 'Community Radio',
    description: 'Public ambient sets',
    kind: 'manual',
    cover_file_id: null,
    visibility: 'public',
    collaborative: false,
    allow_guest_playback: true,
    allow_contributor_copy: false,
    encrypted: false,
    follower_count: 12,
    like_count: 5,
    track_count: 1,
    tags: ['Ambient'],
};
const playlistTracksById = new Map([['1101', ['1001', '1099']]]);
const playlistMembersById = new Map([
    ['1101', [{ user_id: '7', name: 'Fixture', email: 'fixture@example.test', role: 'owner' }]],
]);
const playlistSnapshotsById = new Map();
const playlistFollowedIds = new Set();
const playlistLikedIds = new Set();
const copiedPlaylistTracks = [];
const deletedPlaylistIds = [];
const createdPlaylists = [];
const playlistEdits = [];
const registeredTracks = [];
const mediaPlayEvents = [];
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
let musicStreamState = 'ready';
let warningReconnectMode = false;
let loginCodesRequested = 0;
let legacyTelegramAccount = false;
let duplicateTelegramAccount = false;
let newDrivePhone = null;
let changeRequests = 0;
let changedAccount = false;
let changeCancellations = 0;
let qrRotations = 0;
const cancelledPhoneChallenges = [];
let legacyPhoneRequest;
let replacementPhoneRequest;
let musicStreamReads = 0;
let musicStreamChecks = 0;
const syncRequests = [];
let syncBusyOnce = true;
let syncMode = 'normal';
const syncedMediaChatIds = [];
let galleryAlbums = [];
let nextGalleryAlbumId = 1;
let galleryItems = [
    {
        id: '13',
        name: 'Pixel.png',
        mime_type: 'image/png',
        size_bytes: String(png.length),
        favorite: false,
        created_at_unix: '1765110000',
        taken_at_unix: null,
        current_version: 1,
        sha256: createHash('sha256').update(png).digest('hex'),
        preview_url: '/files/13/preview',
        download_url: '/files/13/download',
        exif: null,
        album_ids: [],
    },
    {
        id: '16',
        name: 'Clip.mp4',
        mime_type: 'video/mp4',
        size_bytes: String(videoFixture.stdout.length),
        favorite: true,
        created_at_unix: '1765110100',
        taken_at_unix: null,
        current_version: 1,
        sha256: createHash('sha256').update(videoFixture.stdout).digest('hex'),
        preview_url: '/files/16/preview',
        download_url: '/files/16/download',
        exif: null,
        album_ids: [],
    },
];
let managedMode = 'paused';
let telegramLabel = 'Personal account #42';
let assignedProxy = null;
let assignedProxies = [];
let proxyFailureLimit = 3;
let connectionProxyPatch;
let proxyPatch;
let proxyAssignmentCount = 0;
let telegramRouteStatus = {
    mode: 'proxy',
    active_proxies: [
        { id: '71', name: 'Frankfurt' },
        { id: '73', name: 'Helsinki' },
    ],
};
let extendedProbe = false;
let accountAdmin = true;
const proxyFixture = {
    id: '71',
    name: 'Frankfurt',
    scheme: 'socks5',
    host: 'proxy.example.test',
    port: 1080,
    enabled: true,
    scheduled: false,
    has_auth: true,
    revision: 1,
    latest: 'ok',
    mtproto: 'ok',
    availability_pct: 99,
    assigned_session_count: 0,
};
let managedAllowChannelDrives = false;
let managedAllowGroupDrives = false;
let managedOpsAlerts = [
    {
        id: '801',
        managed_account_id: '47',
        alert_key: 'capacity_warn:47',
        severity: 'warning',
        category: 'capacity',
        message: 'Managed account #47 approaching limit (82% storage, 4/5 users).',
        state: 'open',
        created_at_unix: '1765110000',
        acknowledged_at_unix: null,
        resolved_at_unix: null,
    },
];
let managedOpsRuns = [
    {
        id: '12',
        accounts_checked: 1,
        drives_checked: 3,
        stale_workspace_grants_revoked: 0,
        expired_challenges_swept: 1,
        permission_lost_drives: 0,
        quota_drift_accounts: 0,
        alerts_raised: 1,
        created_at_unix: '1765110000',
    },
];
let managedAllowInbox = false;
let inboxDrives = [];
let inboxReceipts = [];
let policyPreviews = 0;
let crossStatus = 'in_progress';
let crossReads = 0;
const crossRequests = [];
let quickState = null;
const quickCode = 'abc12345'.repeat(4);
let channelChallengeState = null;
let channelDrives = [];
let groupChallengeState = null;
let groupDrives = [];
let sharedGroupDrives = [];
let groupGrants = [];
const groupCode = 'ROXI-GRP-' + '0123abcd'.repeat(4);
let telegramDrivesFixture = [];
let newDriveConnection;
let botConnected = false;
let workConnected = true;
let showServiceSession = false;
const channelCode = 'ROXI-CH-' + 'def98765'.repeat(4);
const server = createServer(async (req, res) => {
    const u = new URL(req.url, 'http://127.0.0.1');
    try {
        if (u.pathname === '/storage-network/pairings' && req.method === 'POST') {
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const parsed = JSON.parse(raw);
            return send(res, 201, {
                token: {
                    id: '91',
                    label: parsed.label,
                    platform: parsed.platform,
                    expires_at_unix: '1900000000',
                },
                pairing_code: 'rxp_fixture_pairing_code_123456',
            });
        }
        if (u.pathname === '/storage-network/overview' && req.method === 'GET') {
            return send(res, 200, {
                providers: [],
                devices: [],
                active_pairings: [],
                transfers: [],
                clipboard_items: [],
                s3_connections: [],
            });
        }
        if (u.pathname === '/storage-network/capabilities') {
            send(res, 200, {
                capabilities: [],
                telegram_connections: [{ id: '31', label: 'Personal' }],
                s3_connections: [],
                mesh_devices: [
                    {
                        id: '25',
                        name: 'Linux agent',
                        revoked: false,
                        platform: 'linux',
                        roots: [
                            { id: '12', label: 'Read', allow_read: true, allow_write: false },
                            { id: '13', label: 'Write', allow_read: false, allow_write: true },
                        ],
                    },
                ],
            });
            return;
        }
        if (u.pathname === '/storage-network/cross-transfers' && req.method === 'POST') {
            let raw = '';
            for await (const chunk of req) raw += chunk;
            crossRequests.push(JSON.parse(raw));
            if (crossRequests.length === 1) send(res, 503, { message: 'Telegram upload paused.' });
            else send(res, 202, { id: '73', status: 'in_progress' });
            return;
        }
        if (u.pathname === '/storage-network/cross-transfers' && req.method === 'GET') {
            crossReads++;
            send(res, 200, {
                replicas: [],
                data: [
                    {
                        id: '73',
                        operation: 'copy',
                        source_kind: 'mesh',
                        destination_kind: 'telegram',
                        source_ref: 'mesh:25:12',
                        destination_ref: 'telegram:31',
                        bytes_total: '4096',
                        bytes_transferred: '4096',
                        status: crossStatus,
                        verified: crossStatus === 'completed',
                        destination_object_key: 'mesh-fixture.bin',
                    },
                ],
            });
            return;
        }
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
                    '/help',
                    '/offline',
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
                              plans: [
                                  {
                                      id: '1',
                                      slug: 'standard',
                                      name: 'Standard',
                                      description: 'Default plan',
                                      is_default: true,
                                      max_telegram_connections: 10,
                                      max_drives_per_connection: 20,
                                      max_channel_drives: 10,
                                      max_bot_connections: 5,
                                      max_concurrent_uploads: 10,
                                      users_count: 3,
                                  },
                                  {
                                      id: '2',
                                      slug: 'free',
                                      name: 'Free',
                                      description: 'Starter tier',
                                      is_default: false,
                                      max_telegram_connections: 1,
                                      max_drives_per_connection: 3,
                                      max_channel_drives: 1,
                                      max_bot_connections: 0,
                                      max_concurrent_uploads: 2,
                                      users_count: 1,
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
                                plans: [
                                    {
                                        id: '1',
                                        slug: 'standard',
                                        name: 'Standard',
                                        description: 'Default plan',
                                        is_default: true,
                                        max_telegram_connections: 10,
                                        max_drives_per_connection: 20,
                                        max_channel_drives: 10,
                                        max_bot_connections: 5,
                                        max_concurrent_uploads: 10,
                                        users_count: 3,
                                    },
                                    {
                                        id: '2',
                                        slug: 'free',
                                        name: 'Free',
                                        description: 'Starter tier',
                                        is_default: false,
                                        max_telegram_connections: 1,
                                        max_drives_per_connection: 3,
                                        max_channel_drives: 1,
                                        max_bot_connections: 0,
                                        max_concurrent_uploads: 2,
                                        users_count: 1,
                                    },
                                ],
                                users: [
                                    {
                                        id: '18',
                                        name: 'کاربر نمونه',
                                        email: 'review@example.test',
                                        verified: false,
                                        administrator: false,
                                        current: false,
                                        suspended: false,
                                        plan_id: '1',
                                        plan_slug: 'standard',
                                        plan_name: 'Standard',
                                        effective_limits: {
                                            plan_id: '1',
                                            plan_slug: 'standard',
                                            plan_name: 'Standard',
                                            max_telegram_connections: 10,
                                            max_drives_per_connection: 20,
                                            max_channel_drives: 10,
                                            max_bot_connections: 5,
                                            max_concurrent_uploads: 10,
                                            has_overrides: false,
                                        },
                                        overrides: {
                                            max_telegram_connections: null,
                                            max_drives_per_connection: null,
                                            max_channel_drives: null,
                                            max_bot_connections: null,
                                            max_concurrent_uploads: null,
                                        },
                                    },
                                ],
                                next: null,
                            },
                        }
                      : page(u);
            if (u.pathname === '/storage-network') {
                responsePage.component = 'StorageNetwork/Index';
                responsePage.props.network = {
                    providers: telegramDrivesFixture.length
                        ? telegramDrivesFixture.map((drive) => ({
                              provider_kind: 'telegram',
                              id: 'telegram:drive:' + drive.id,
                              name: drive.label,
                              online: true,
                          }))
                        : [
                              {
                                  provider_kind: 'telegram',
                                  id: 'telegram:default',
                                  name: 'Telegram Cloud',
                                  online: false,
                              },
                          ],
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
                    "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; connect-src 'self'; script-src 'self';",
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
        if (req.method === 'GET' && u.pathname === '/protection/vaults') {
            send(res, 200, { data: vaultsFixture });
            return;
        }
        if (req.method === 'POST' && /^\/protection\/(vaults|managed-vaults)\/\d+$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const parts = u.pathname.split('/');
            const targetScope = parts[2] === 'managed-vaults' ? 'managed_drive' : 'connection';
            const id = parts[3];
            const found = vaultsFixture.find((v) => v.scope === targetScope && v.connection_id === id);
            if (!found) {
                send(res, 404, {});
                return;
            }
            if (found.envelope) {
                send(res, 409, {});
                return;
            }
            let raw = '';
            for await (const chunk of req) raw += chunk;
            found.envelope = JSON.parse(raw);
            found.updated_at_unix = '1765111200';
            send(res, 201, { created: true });
            return;
        }
        if (req.method === 'PUT' && /^\/protection\/(vaults|managed-vaults)\/\d+$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const parts = u.pathname.split('/');
            const targetScope = parts[2] === 'managed-vaults' ? 'managed_drive' : 'connection';
            const id = parts[3];
            const found = vaultsFixture.find((v) => v.scope === targetScope && v.connection_id === id);
            if (!found || !found.envelope) {
                send(res, 404, {});
                return;
            }
            let raw = '';
            for await (const chunk of req) raw += chunk;
            found.envelope = JSON.parse(raw);
            found.updated_at_unix = '1765111300';
            if (targetScope === 'managed_drive') managedVaultPuts += 1;
            send(res, 200, { updated: true });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/sharing/encrypted-grants') {
            send(res, 200, { outgoing: encryptedGrantsOutgoing, incoming: encryptedGrantsIncoming });
            return;
        }
        if (req.method === 'POST' && u.pathname === '/sharing/encrypted-grants') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = JSON.parse(raw);
            assert.equal(body.wrapped_key_envelope?.algorithm, 'RSA-OAEP-256');
            assert.equal(body.wrapped_key_envelope?.wrappedKey?.length, 512);
            const created = {
                id: String(nextEncryptedGrantId++),
                owner_id: '7',
                file_id: String(body.file_id),
                recipient_user_id: String(body.recipient_user_id),
                recipient_device_id: String(body.recipient_device_id),
                recipient_fingerprint: String(body.recipient_fingerprint),
                header_b64: String(body.header_b64),
                wrapped_key_envelope: body.wrapped_key_envelope,
                replay_nonce: '2'.repeat(64),
                expires_at_unix: body.expires_in_seconds
                    ? String(Math.floor(Date.now() / 1000) + Number(body.expires_in_seconds))
                    : null,
                revoked_at_unix: null,
                access_count: 0,
            };
            encryptedGrantsOutgoing = [created, ...encryptedGrantsOutgoing];
            send(res, 201, created);
            return;
        }
        if (req.method === 'POST' && /^\/sharing\/encrypted-grants\/\d+\/consume$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            const found = encryptedGrantsIncoming.find((g) => g.id === id);
            if (!found) {
                send(res, 404, {});
                return;
            }
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = JSON.parse(raw);
            assert.equal(body.replay_nonce, found.replay_nonce);
            encryptedGrantConsumeCount += 1;
            const nextNonce = String((encryptedGrantConsumeCount + 2) % 10).repeat(64);
            found.replay_nonce = nextNonce;
            found.access_count += 1;
            send(res, 200, { grant: found, next_replay_nonce: nextNonce });
            return;
        }
        if (req.method === 'DELETE' && /^\/sharing\/encrypted-grants\/\d+$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            const found = encryptedGrantsOutgoing.find((g) => g.id === id);
            if (!found) {
                send(res, 404, {});
                return;
            }
            found.revoked_at_unix = String(Math.floor(Date.now() / 1000));
            send(res, 200, found);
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
            const srcFilter = u.searchParams.get('source_kind') ?? '';
            const minRating = Number(u.searchParams.get('min_rating') || '0');
            const artist = (u.searchParams.get('artist') ?? '').trim().toLowerCase();
            const album = (u.searchParams.get('album') ?? '').trim().toLowerCase();
            const genre = (u.searchParams.get('genre') ?? '').trim().toLowerCase();
            const tag = (u.searchParams.get('tag') ?? '').trim().toLowerCase();
            const rows = mediaTracks.filter(
                (t) =>
                    (!favOnly || t.favorite) &&
                    (!srcFilter || t.source_kind === srcFilter) &&
                    (!minRating || (t.rating ?? 0) >= minRating) &&
                    (!artist || t.artist.toLowerCase() === artist) &&
                    (!album || t.album.toLowerCase() === album) &&
                    (!genre || t.genre.toLowerCase() === genre) &&
                    (!tag || (t.tags ?? []).some((name) => name.toLowerCase() === tag)),
            );
            send(res, 200, { data: rows, total: rows.length, page: 1, per_page: 50, has_more: false });
            return;
        }
        if (req.method === 'PATCH' && /^\/media\/tracks\/\d+\/preferences$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            mediaTracks = mediaTracks.map((t) =>
                t.id === id
                    ? {
                          ...t,
                          favorite: typeof body.favorite === 'boolean' ? body.favorite : t.favorite,
                          rating: body.clear_rating ? null : typeof body.rating === 'number' ? body.rating : t.rating,
                      }
                    : t,
            );
            send(
                res,
                200,
                mediaTracks.find((t) => t.id === id),
            );
            return;
        }
        if ((req.method === 'POST' || req.method === 'DELETE') && /^\/media\/tracks\/\d+\/tags$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            const ids = Array.isArray(body.tag_ids) ? body.tag_ids.map(String) : [];
            const names = ids.map((tid) => tags.find((tg) => tg.id === tid)?.name).filter(Boolean);
            mediaTracks = mediaTracks.map((t) => {
                if (t.id !== id) return t;
                const next = new Set(t.tags ?? []);
                for (const name of names) {
                    if (req.method === 'POST') next.add(name);
                    else next.delete(name);
                }
                return { ...t, tags: [...next] };
            });
            send(
                res,
                200,
                mediaTracks.find((t) => t.id === id),
            );
            return;
        }
        if (
            req.method === 'POST' &&
            (/^\/media\/tracks\/\d+\/plays$/.test(u.pathname) ||
                /^\/media\/playlists\/\d+\/tracks\/\d+\/plays$/.test(u.pathname))
        ) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            mediaPlayEvents.push({ path: u.pathname, ...body });
            send(res, 200, mediaTracks[0]);
            return;
        }
        if (req.method === 'GET' && u.pathname === '/media/playlist-folders') {
            send(res, 200, { data: mediaPlaylistFolders });
            return;
        }
        if (req.method === 'POST' && u.pathname === '/media/playlist-folders') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            const created = { id: String(mediaPlaylistFolderNextId++), parent_id: null, name: String(body.name ?? '') };
            mediaPlaylistFolders = [...mediaPlaylistFolders, created];
            send(res, 201, created);
            return;
        }
        if (req.method === 'DELETE' && /^\/media\/playlist-folders\/\d+$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const fid = u.pathname.split('/')[3];
            mediaPlaylistFolders = mediaPlaylistFolders.filter((f) => f.id !== fid);
            mediaPlaylists = mediaPlaylists.map((pl) => (pl.folder_id === fid ? { ...pl, folder_id: null } : pl));
            send(res, 200, { deleted: true });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/media/playlists/discover') {
            const q = (u.searchParams.get('q') ?? '').trim().toLowerCase();
            const list = [
                mediaDiscoverFixture,
                ...mediaPlaylists.filter((pl) => pl.visibility === 'public' && !pl.encrypted),
            ];
            const seen = new Set();
            const data = list.filter((pl) => {
                if (seen.has(pl.id)) return false;
                seen.add(pl.id);
                return !q || `${pl.name} ${pl.description}`.toLowerCase().includes(q);
            });
            send(res, 200, { data });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/media/playlists') {
            const kind = u.searchParams.get('kind');
            const folderId = u.searchParams.get('folder_id');
            const q = (u.searchParams.get('q') ?? '').trim().toLowerCase();
            const tag = (u.searchParams.get('tag') ?? '').trim().toLowerCase();
            const data = mediaPlaylists.filter((pl) => {
                if (kind && pl.kind !== kind) return false;
                if (folderId && pl.folder_id !== folderId) return false;
                if (q && !`${pl.name} ${pl.description}`.toLowerCase().includes(q)) return false;
                if (tag && !pl.tags.some((tg) => tg.toLowerCase() === tag)) return false;
                return true;
            });
            send(res, 200, { data });
            return;
        }
        if (req.method === 'POST' && u.pathname === '/media/playlists') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            const created = {
                id: String(mediaPlaylistNextId++),
                owner_id: '7',
                folder_id: body.folder_id != null ? String(body.folder_id) : null,
                name: String(body.name ?? ''),
                description: String(body.description ?? ''),
                kind: String(body.kind ?? 'manual'),
                cover_file_id: body.cover_file_id != null ? String(body.cover_file_id) : null,
                visibility: String(body.visibility ?? 'private'),
                collaborative: Boolean(body.collaborative),
                allow_guest_playback: Boolean(body.allow_guest_playback),
                allow_contributor_copy: Boolean(body.allow_contributor_copy),
                encrypted: Boolean(body.encrypted),
                follower_count: 0,
                like_count: 0,
                track_count: 0,
                tags: [],
            };
            mediaPlaylists = [created, ...mediaPlaylists];
            playlistTracksById.set(created.id, []);
            playlistMembersById.set(created.id, [
                { user_id: '7', name: 'Fixture', email: 'fixture@example.test', role: 'owner' },
            ]);
            createdPlaylists.push(created);
            send(res, 201, created);
            return;
        }
        if (req.method === 'POST' && u.pathname === '/media/tracks/from-file') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            const created = {
                ...mediaTracks[0],
                id: String(1010 + registeredTracks.length),
                file_id: String(body.file_id ?? ''),
                telegram_document_id: null,
                source_kind: 'storage',
                title: String(body.title ?? ''),
                artist: String(body.artist ?? ''),
                album: String(body.album ?? ''),
                genre: String(body.genre ?? ''),
                favorite: false,
                rating: null,
                tags: [],
            };
            registeredTracks.push(body);
            mediaTracks = [created, ...mediaTracks];
            send(res, 201, created);
            return;
        }
        if (req.method === 'POST' && /^\/media\/playlists\/\d+\/tracks$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            playlistEdits.push(body);
            const allTracks = new Map([...mediaTracks, contribTrackFixture].map((t) => [t.id, t]));
            let ids = playlistTracksById.get(id) ?? mediaTracks.map((t) => t.id);
            const op = String(body.op ?? '');
            const incoming = (body.track_ids ?? []).map(String);
            if (op === 'add') {
                for (const tid of incoming) {
                    if (!ids.includes(tid)) ids = [...ids, tid];
                }
            } else if (op === 'remove') {
                ids = ids.filter((tid) => !incoming.includes(tid));
            } else if (op === 'reorder') {
                ids = incoming.filter((tid) => allTracks.has(tid));
            }
            playlistTracksById.set(id, ids);
            mediaPlaylists = mediaPlaylists.map((pl) => (pl.id === id ? { ...pl, track_count: ids.length } : pl));
            send(res, 200, { tracks: ids.map((tid) => allTracks.get(tid)).filter(Boolean) });
            return;
        }
        if (req.method === 'POST' && /^\/media\/playlists\/\d+\/tracks\/\d+\/copy$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            copiedPlaylistTracks.push(u.pathname);
            send(res, 201, { ...contribTrackFixture, id: '1098', source_kind: 'copied' });
            return;
        }
        if (req.method === 'POST' && /^\/media\/playlists\/\d+\/follow$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            let active = false;
            if (playlistFollowedIds.has(id)) playlistFollowedIds.delete(id);
            else {
                playlistFollowedIds.add(id);
                active = true;
            }
            const count = active ? 1 : 0;
            mediaPlaylists = mediaPlaylists.map((pl) => (pl.id === id ? { ...pl, follower_count: count } : pl));
            send(res, 200, { active, count });
            return;
        }
        if (req.method === 'POST' && /^\/media\/playlists\/\d+\/like$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            let active = false;
            if (playlistLikedIds.has(id)) playlistLikedIds.delete(id);
            else {
                playlistLikedIds.add(id);
                active = true;
            }
            const count = active ? 1 : 0;
            mediaPlaylists = mediaPlaylists.map((pl) => (pl.id === id ? { ...pl, like_count: count } : pl));
            send(res, 200, { active, count });
            return;
        }
        if (req.method === 'POST' && /^\/media\/playlists\/\d+\/snapshots$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            const snap = {
                id: String(mediaPlaylistSnapshotNextId++),
                label: String(body.label ?? 'Snapshot'),
                track_ids: [...(playlistTracksById.get(id) ?? ['1001'])],
                created_at_unix: '1765110000',
            };
            playlistSnapshotsById.set(id, [snap, ...(playlistSnapshotsById.get(id) ?? [])]);
            send(res, 201, snap);
            return;
        }
        if (req.method === 'POST' && /^\/media\/playlists\/\d+\/snapshots\/\d+\/restore$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const [, , , id, , snapId] = u.pathname.split('/');
            const snap = (playlistSnapshotsById.get(id) ?? []).find((s) => s.id === snapId);
            if (!snap) {
                send(res, 404, { message: 'Snapshot unavailable.' });
                return;
            }
            const allTracks = new Map([...mediaTracks, contribTrackFixture].map((t) => [t.id, t]));
            playlistTracksById.set(id, [...snap.track_ids]);
            const restored = snap.track_ids.map((tid) => allTracks.get(tid)).filter(Boolean);
            mediaPlaylists = mediaPlaylists.map((pl) => (pl.id === id ? { ...pl, track_count: restored.length } : pl));
            send(res, 200, { tracks: restored, restored_count: restored.length });
            return;
        }
        if (req.method === 'POST' && /^\/media\/playlists\/\d+\/members$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            const email = String(body.email ?? '')
                .trim()
                .toLowerCase();
            const role = String(body.role ?? 'viewer');
            const members = playlistMembersById.get(id) ?? [];
            const existing = members.find((m) => m.email === email);
            const member = existing
                ? { ...existing, role }
                : { user_id: String(40 + members.length), name: email.split('@')[0] || 'Member', email, role };
            const next = existing ? members.map((m) => (m.email === email ? member : m)) : [...members, member];
            playlistMembersById.set(id, next);
            send(res, 200, member);
            return;
        }
        if (req.method === 'DELETE' && /^\/media\/playlists\/\d+\/members\/\d+$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const [, , , id, , mid] = u.pathname.split('/');
            playlistMembersById.set(
                id,
                (playlistMembersById.get(id) ?? []).filter((m) => m.user_id !== mid),
            );
            send(res, 200, { removed: true });
            return;
        }
        if ((req.method === 'POST' || req.method === 'DELETE') && /^\/media\/playlists\/\d+\/tags$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            const tagNames = (body.tag_ids ?? [])
                .map((tid) => tags.find((tg) => tg.id === String(tid))?.name)
                .filter(Boolean);
            mediaPlaylists = mediaPlaylists.map((pl) => {
                if (pl.id !== id) return pl;
                const set = new Set(pl.tags);
                for (const name of tagNames) {
                    if (req.method === 'POST') set.add(name);
                    else set.delete(name);
                }
                return { ...pl, tags: Array.from(set) };
            });
            send(res, 200, mediaPlaylists.find((pl) => pl.id === id) ?? mediaPlaylists[0]);
            return;
        }
        if (req.method === 'PATCH' && /^\/media\/playlists\/\d+$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            let updated = null;
            mediaPlaylists = mediaPlaylists.map((pl) => {
                if (pl.id !== id) return pl;
                updated = {
                    ...pl,
                    ...(body.name !== undefined ? { name: String(body.name) } : {}),
                    ...(body.description !== undefined
                        ? { description: body.description ? String(body.description) : '' }
                        : {}),
                    ...(body.folder_id !== undefined
                        ? { folder_id: body.folder_id == null ? null : String(body.folder_id) }
                        : {}),
                    ...(body.cover_file_id !== undefined
                        ? { cover_file_id: body.cover_file_id == null ? null : String(body.cover_file_id) }
                        : {}),
                    ...(body.visibility !== undefined ? { visibility: String(body.visibility) } : {}),
                    ...(body.collaborative !== undefined ? { collaborative: Boolean(body.collaborative) } : {}),
                    ...(body.allow_guest_playback !== undefined
                        ? { allow_guest_playback: Boolean(body.allow_guest_playback) }
                        : {}),
                    ...(body.allow_contributor_copy !== undefined
                        ? { allow_contributor_copy: Boolean(body.allow_contributor_copy) }
                        : {}),
                    ...(body.encrypted !== undefined ? { encrypted: Boolean(body.encrypted) } : {}),
                };
                return updated;
            });
            send(res, updated ? 200 : 404, updated ?? { message: 'Playlist unavailable.' });
            return;
        }
        if (req.method === 'DELETE' && /^\/media\/playlists\/\d+$/.test(u.pathname)) {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const id = u.pathname.split('/')[3];
            deletedPlaylistIds.push(id);
            mediaPlaylists = mediaPlaylists.filter((pl) => pl.id !== id);
            send(res, 200, { deleted: true });
            return;
        }
        if (req.method === 'GET' && /^\/media\/playlists\/\d+$/.test(u.pathname)) {
            const id = u.pathname.split('/')[3];
            const playlist =
                mediaPlaylists.find((pl) => pl.id === id) ??
                (id === mediaDiscoverFixture.id ? mediaDiscoverFixture : mediaPlaylists[0]);
            const allTracks = new Map([...mediaTracks, contribTrackFixture].map((t) => [t.id, t]));
            const orderedIds = playlistTracksById.get(playlist.id) ?? ['1001'];
            const tracks = orderedIds.map((tid) => allTracks.get(tid)).filter(Boolean);
            const track_meta = tracks.map((tr) => ({
                track_id: tr.id,
                added_by_user_id: tr.id === '1099' ? '42' : '7',
                copy_authorized: tr.id === '1099',
            }));
            send(res, 200, {
                playlist,
                role: playlist.owner_id === '7' ? 'owner' : null,
                followed_by_actor: playlistFollowedIds.has(playlist.id),
                liked_by_actor: playlistLikedIds.has(playlist.id),
                smart_rules: playlist.kind === 'smart' ? { favorite: true } : null,
                tracks,
                track_meta,
                collaborators: playlistMembersById.get(playlist.id) ?? [],
                snapshots: playlistSnapshotsById.get(playlist.id) ?? [],
            });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/media/stats') {
            send(res, 200, {
                total_plays: 4,
                total_listened_seconds: 410,
                unique_tracks_played: 2,
                shared_plays: 1,
                shared_listened_seconds: 95,
                completed_plays: 2,
                skipped_plays: 1,
                completion_rate_pct: 50,
                top_tracks: mediaTracks,
                recent_events: [
                    {
                        id: '9001',
                        track_id: mediaTracks[0]?.id ?? '1001',
                        track_title: mediaTracks[0]?.title ?? 'Midnight Prelude',
                        playlist_id: '1101',
                        listener_user_id: '7',
                        shared_playback: true,
                        listened_seconds: 95,
                        completed: true,
                        skipped: false,
                        played_at_unix: '1765110000',
                    },
                ],
            });
            return;
        }
        if (req.method === 'GET' && u.pathname === '/media/gallery') {
            const k = u.searchParams.get('kind');
            const fav = u.searchParams.get('favorite') === 'true';
            const albumId = u.searchParams.get('album_id');
            const q = (u.searchParams.get('q') ?? '').trim().toLowerCase();
            let rows = galleryItems;
            if (k === 'image') rows = rows.filter((x) => x.mime_type.startsWith('image/'));
            if (k === 'video') rows = rows.filter((x) => x.mime_type.startsWith('video/'));
            if (fav) rows = rows.filter((x) => x.favorite);
            if (albumId) rows = rows.filter((x) => (x.album_ids ?? []).includes(albumId));
            if (q) rows = rows.filter((x) => x.name.toLowerCase().includes(q));
            send(res, 200, { data: rows, total: rows.length, page: 1, per_page: 48, has_more: false });
            return;
        }
        if (u.pathname === '/media/gallery/albums' && req.method === 'GET') {
            const data = galleryAlbums.map((a) => {
                const members = galleryItems.filter((item) => (item.album_ids ?? []).includes(a.id));
                const cover = a.cover_file_id ?? members[0]?.id ?? null;
                return {
                    ...a,
                    cover_file_id: cover,
                    cover_preview_url: cover ? `/files/${cover}/preview` : null,
                    item_count: members.length,
                };
            });
            send(res, 200, { data });
            return;
        }
        if (u.pathname === '/media/gallery/albums' && req.method === 'POST') {
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const parsed = raw ? JSON.parse(raw) : {};
            const id = String(nextGalleryAlbumId++);
            const now = String(Math.floor(Date.now() / 1000));
            const album = {
                id,
                name: String(parsed.name ?? '').trim(),
                description: String(parsed.description ?? '').trim(),
                cover_file_id: parsed.cover_file_id ? String(parsed.cover_file_id) : null,
                cover_preview_url: null,
                item_count: 0,
                created_at_unix: now,
                updated_at_unix: now,
            };
            galleryAlbums.push(album);
            send(res, 201, album);
            return;
        }
        const galleryAlbumPatch = u.pathname.match(/^\/media\/gallery\/albums\/(\d+)$/);
        if (galleryAlbumPatch && req.method === 'PATCH') {
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const parsed = raw ? JSON.parse(raw) : {};
            const album = galleryAlbums.find((a) => a.id === galleryAlbumPatch[1]);
            if (!album) return send(res, 404, { message: 'Gallery album unavailable.' });
            if (typeof parsed.name === 'string') album.name = parsed.name.trim();
            if (typeof parsed.description === 'string') album.description = parsed.description.trim();
            if ('cover_file_id' in parsed)
                album.cover_file_id = parsed.cover_file_id ? String(parsed.cover_file_id) : null;
            const members = galleryItems.filter((item) => (item.album_ids ?? []).includes(album.id));
            const cover = album.cover_file_id ?? members[0]?.id ?? null;
            send(res, 200, {
                ...album,
                cover_file_id: cover,
                cover_preview_url: cover ? `/files/${cover}/preview` : null,
                item_count: members.length,
            });
            return;
        }
        if (galleryAlbumPatch && req.method === 'DELETE') {
            const id = galleryAlbumPatch[1];
            galleryAlbums = galleryAlbums.filter((a) => a.id !== id);
            galleryItems = galleryItems.map((item) => ({
                ...item,
                album_ids: (item.album_ids ?? []).filter((aid) => aid !== id),
            }));
            res.writeHead(204);
            res.end();
            return;
        }
        const galleryAlbumItemsAdd = u.pathname.match(/^\/media\/gallery\/albums\/(\d+)\/items$/);
        if (galleryAlbumItemsAdd && req.method === 'POST') {
            const id = galleryAlbumItemsAdd[1];
            const album = galleryAlbums.find((a) => a.id === id);
            if (!album) return send(res, 404, { message: 'Gallery album unavailable.' });
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const parsed = raw ? JSON.parse(raw) : {};
            const ids = Array.isArray(parsed.file_ids) ? parsed.file_ids.map(String) : [];
            let added = 0;
            for (const fid of ids) {
                const item = galleryItems.find((x) => x.id === fid);
                if (item && !(item.album_ids ?? []).includes(id)) {
                    item.album_ids = [...(item.album_ids ?? []), id];
                    added++;
                }
            }
            const members = galleryItems.filter((item) => (item.album_ids ?? []).includes(id));
            const cover = album.cover_file_id ?? members[0]?.id ?? null;
            send(res, 200, {
                album: {
                    ...album,
                    cover_file_id: cover,
                    cover_preview_url: cover ? `/files/${cover}/preview` : null,
                    item_count: members.length,
                },
                added,
            });
            return;
        }
        const galleryAlbumItemDel = u.pathname.match(/^\/media\/gallery\/albums\/(\d+)\/items\/(\d+)$/);
        if (galleryAlbumItemDel && req.method === 'DELETE') {
            const [, albumId, fileId] = galleryAlbumItemDel;
            const item = galleryItems.find((x) => x.id === fileId);
            if (item) item.album_ids = (item.album_ids ?? []).filter((aid) => aid !== albumId);
            const album = galleryAlbums.find((a) => a.id === albumId);
            if (album && album.cover_file_id === fileId) album.cover_file_id = null;
            res.writeHead(204);
            res.end();
            return;
        }
        const galleryExifMatch = u.pathname.match(/^\/media\/gallery\/items\/(\d+)\/exif\/extract$/);
        if (galleryExifMatch && req.method === 'POST') {
            const item = galleryItems.find((x) => x.id === galleryExifMatch[1]);
            if (!item) return send(res, 404, { message: 'Not found.' });
            const exif = {
                width: 4000,
                height: 3000,
                orientation: 1,
                taken_at_unix: '1765110000',
                camera_make: 'Canon',
                camera_model: 'EOS R6',
                lens_model: 'RF 24-70mm',
                iso: 400,
                f_number: 2.8,
                exposure_time: '1/250s',
                focal_length_mm: 50,
                gps_latitude: 35.688889,
                gps_longitude: 51.388889,
            };
            item.exif = exif;
            item.taken_at_unix = exif.taken_at_unix;
            send(res, 200, { file_id: item.id, exif, extracted: true });
            return;
        }
        if (u.pathname === '/admin/managed-telegram-accounts/ops' && req.method === 'GET') {
            return send(res, 200, {
                accounts: [
                    {
                        id: '47',
                        label: 'RoxiFile Quick Drive',
                        state: managedMode,
                        healthy: true,
                        username_verified: true,
                        used_bytes: '41943040',
                        pending_bytes: '1048576',
                        per_user_quota_bytes: '8589934592',
                        service_quota_bytes: null,
                        fleet_ceiling_bytes: '52428800',
                        storage_utilization_percent: 82,
                        active_beneficiaries: 4,
                        max_users: 5,
                        permission_lost_drives: 0,
                        drive_quota_overages: 0,
                        outbox_pending: 0,
                        outbox_failed: 0,
                    },
                ],
                alerts: managedOpsAlerts,
                recent_runs: managedOpsRuns,
                outbox_pending: 0,
                outbox_failed: 0,
                backup_checklist: [],
            });
        }
        if (u.pathname === '/admin/managed-telegram-accounts/reconcile' && req.method === 'POST') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const run = {
                id: String(managedOpsRuns.length + 12),
                accounts_checked: 1,
                drives_checked: 3,
                stale_workspace_grants_revoked: 1,
                expired_challenges_swept: 2,
                permission_lost_drives: 0,
                quota_drift_accounts: 0,
                alerts_raised: 0,
                created_at_unix: '1765110500',
            };
            managedOpsRuns.unshift(run);
            return send(res, 200, run);
        }
        if (u.pathname === '/admin/managed-telegram-accounts/alerts/801/acknowledge' && req.method === 'POST') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            managedOpsAlerts[0].state = 'acknowledged';
            managedOpsAlerts[0].acknowledged_at_unix = '1765110600';
            return send(res, 200, managedOpsAlerts[0]);
        }
        if (u.pathname === '/account/telegram-managed-export' && req.method === 'GET') {
            const payload = {
                format: 'roxifile-managed-export-v1',
                exported_at_unix: '1765110700',
                availability_notice: 'Telegram availability is not guaranteed.',
                summary: {
                    drive_count: 1,
                    file_count: 2,
                    total_bytes: '20480',
                    protected_file_count: 1,
                    vault_count: 1,
                },
                drives: [],
                files: [],
            };
            const headers =
                u.searchParams.get('download') === '1'
                    ? { 'Content-Disposition': 'attachment; filename="roxifile-managed-export.json"' }
                    : {};
            return send(res, 200, payload, headers);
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
                    allow_group_drives: managedAllowGroupDrives,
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
            managedAllowGroupDrives = Boolean(parsed.allow_group_drives);
            managedAllowInbox = Boolean(parsed.allow_inbox);
            return send(res, 200, {
                state: managedMode,
                allow_channel_drives: managedAllowChannelDrives,
                allow_group_drives: managedAllowGroupDrives,
                allow_inbox: managedAllowInbox,
            });
        }
        if (u.pathname === '/account/telegram-group-drives' && req.method === 'GET') {
            return send(res, 200, {
                paired: quickState === 'paired',
                group_drives_allowed: managedAllowGroupDrives,
                service_username: 'roxi_fixture',
                active_challenge: groupChallengeState
                    ? {
                          id: '44',
                          label: 'Family Backup',
                          deletion_policy: 'retain_telegram',
                          workspace_id: null,
                          state: groupChallengeState,
                          group_chat_id: groupChallengeState === 'issued' ? null : '-1008889990001',
                          group_title: groupChallengeState === 'issued' ? null : 'Family Supergroup',
                          owner_verified: groupChallengeState === 'observed',
                          service_rights_verified: groupChallengeState === 'observed',
                          group_private_verified: groupChallengeState === 'observed',
                      }
                    : null,
                owned_drives: groupDrives.map((d) => ({
                    ...d,
                    grants: groupGrants.filter((g) => g.drive_id === d.id),
                })),
                shared_drives: sharedGroupDrives,
            });
        }
        if (u.pathname === '/account/telegram-group-drives/challenges' && req.method === 'POST') {
            if (req.headers.precognition === 'true') {
                res.writeHead(204, { Precognition: 'true', 'Precognition-Success': 'true' });
                return res.end();
            }
            groupChallengeState = 'issued';
            return send(res, 201, {
                id: '44',
                label: 'Family Backup',
                deletion_policy: 'retain_telegram',
                workspace_id: null,
                service_username: 'roxi_fixture',
                code: groupCode,
                quota_mib: 1024,
                max_file_mib: 64,
            });
        }
        if (u.pathname === '/account/telegram-group-drives/challenges/44/confirm' && req.method === 'POST') {
            groupChallengeState = null;
            const drive = {
                id: '99',
                label: 'Family Backup',
                destination_chat_id: '-1008889990001',
                destination_title: 'Family Supergroup',
                state: 'active',
                deletion_policy: 'retain_telegram',
                workspace_id: null,
                workspace_name: null,
                access_role: 'owner',
                permission_loss_reason: null,
                recovery_requested: false,
                rights_verified_at_unix: '1765110200',
                quota_mib: 1024,
                max_file_mib: 64,
                used_bytes: '0',
                transfers_enabled: true,
                can_write: true,
                grants: [],
            };
            groupDrives = [drive];
            return send(res, 200, drive);
        }
        if (u.pathname === '/account/telegram-group-drives/99/policy' && req.method === 'PATCH') {
            let raw = '';
            for await (const data of req) raw += data;
            const parsed = JSON.parse(raw);
            groupDrives = groupDrives.map((d) =>
                d.id === '99' ? { ...d, deletion_policy: parsed.deletion_policy } : d,
            );
            return send(res, 200, { ...groupDrives[0], grants: groupGrants });
        }
        if (u.pathname === '/account/telegram-group-drives/99/grants' && req.method === 'POST') {
            let raw = '';
            for await (const data of req) raw += data;
            const parsed = JSON.parse(raw);
            const grant = {
                id: '701',
                drive_id: '99',
                grantee_email: parsed.email,
                grantee_name: 'Family Member',
                scope: parsed.scope,
                workspace_id: parsed.workspace_id ?? null,
                workspace_name: null,
                role: parsed.role,
                state: 'active',
                is_self: false,
                created_at_unix: '1765110250',
            };
            groupGrants = [grant, ...groupGrants];
            return send(res, 201, grant);
        }
        if (u.pathname === '/account/telegram-group-drives/99/grants/701' && req.method === 'DELETE') {
            groupGrants = groupGrants.filter((g) => g.id !== '701');
            res.writeHead(204);
            return res.end();
        }
        if (u.pathname === '/account/telegram-group-drives/99' && req.method === 'DELETE') {
            groupDrives = [];
            groupGrants = [];
            res.writeHead(204);
            return res.end();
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
                d.id === '97'
                    ? {
                          ...d,
                          inbox_enabled: Boolean(parsed.inbox_enabled),
                          ...(typeof parsed.inbox_import_documents === 'boolean'
                              ? { inbox_import_documents: parsed.inbox_import_documents }
                              : {}),
                          ...(typeof parsed.inbox_import_audio === 'boolean'
                              ? { inbox_import_audio: parsed.inbox_import_audio }
                              : {}),
                          ...(typeof parsed.inbox_import_video === 'boolean'
                              ? { inbox_import_video: parsed.inbox_import_video }
                              : {}),
                          ...(typeof parsed.inbox_import_photos === 'boolean'
                              ? { inbox_import_photos: parsed.inbox_import_photos }
                              : {}),
                          ...(typeof parsed.inbox_project_music === 'boolean'
                              ? { inbox_project_music: parsed.inbox_project_music }
                              : {}),
                          ...(typeof parsed.inbox_project_gallery === 'boolean'
                              ? { inbox_project_gallery: parsed.inbox_project_gallery }
                              : {}),
                          ...(parsed.inbox_duplicate_policy === 'skip' || parsed.inbox_duplicate_policy === 'keep_both'
                              ? { inbox_duplicate_policy: parsed.inbox_duplicate_policy }
                              : {}),
                      }
                    : d,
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

        if (req.method === 'GET' && u.pathname === '/account/proxies') {
            return send(res, 200, {
                data: [
                    proxyFixture,
                    {
                        ...proxyFixture,
                        id: '72',
                        name: 'Office',
                        host: 'office.example.test',
                        scheme: 'http',
                        port: 8080,
                        has_auth: false,
                        mtproto: null,
                        latest: null,
                        availability_pct: null,
                    },
                ],
            });
        }
        if (
            (req.method === 'GET' && u.pathname === '/account/proxies/71/diagnostics') ||
            (req.method === 'POST' && u.pathname === '/account/proxies/71/probe')
        ) {
            const diagnostics = {
                proxy: proxyFixture,
                availability: { reachable: 8, unreachable: 1 },
                runs: [],
                samples: [{ layer: 'mtproto', outcome: 'ok', duration_ms: 120 }],
            };
            if (req.method === 'GET') return send(res, 200, diagnostics);
            let raw = '';
            for await (const data of req) raw += data;
            extendedProbe = JSON.parse(raw).extended;
            return send(res, 200, { cooldown_or_busy: false, diagnostics });
        }
        if (
            req.method === 'PATCH' &&
            [
                '/account/proxies/71',
                '/account/telegram-connections/42',
                '/account/telegram-connections/42/proxy',
                '/account/proxies/71/config',
            ].includes(u.pathname)
        ) {
            let raw = '';
            for await (const data of req) raw += data;
            const parsed = JSON.parse(raw);
            if (u.pathname === '/account/telegram-connections/42') {
                telegramLabel = parsed.label;
                if (Array.isArray(parsed.proxy_ids)) {
                    connectionProxyPatch = parsed;
                    assignedProxies = parsed.proxy_ids;
                    assignedProxy = assignedProxies[0] ?? null;
                    proxyFailureLimit = parsed.proxy_failure_limit;
                }
                return send(res, 200, {
                    id: '42',
                    label: telegramLabel,
                    proxy_id: assignedProxies[0] ?? null,
                    proxy_ids: assignedProxies,
                    proxy_failure_limit: proxyFailureLimit,
                });
            }
            if (u.pathname.endsWith('/proxy')) {
                proxyAssignmentCount++;
                assignedProxy = parsed.proxy_id === null ? null : String(parsed.proxy_id);
                return send(res, 200, { proxy_id: assignedProxy });
            }
            if (u.pathname.endsWith('/config')) {
                Object.assign(proxyFixture, parsed);
                return send(res, 200, proxyFixture);
            }
            proxyPatch = parsed;
            proxyFixture.name = parsed.name;
            return send(res, 200, proxyFixture);
        }
        if (req.method === 'GET' && /^\/account\/telegram-connections\/\d+\/details$/.test(u.pathname)) {
            const id = u.pathname.split('/')[3];
            return send(res, 200, {
                connection: {
                    id,
                    kind: 'personal',
                    label: telegramLabel,
                    state: 'invalidated',
                    account_id: '12345',
                    account_display_name: 'Morteza',
                    account_username: 'roxifile_qa',
                    masked_phone: '+98 ••• ••• 8977',
                    has_verified_phone: true,
                    home_dc: 4,
                    first_connected_at: '2026-12-20T08:00:00Z',
                    last_authorized_at: '2026-12-21T10:00:00Z',
                    disconnected_at: '2026-12-21T15:00:00Z',
                    disconnect_reason_code: 'session_invalidated',
                    disconnect_reason_detail: 'Telegram revoked or rejected this session key.',
                    in_use: false,
                    is_default: false,
                    destination_kind: 'saved_messages',
                    destination_chat_id: null,
                    destination_title: null,
                    quota_bytes: null,
                    used_bytes: '0',
                    max_upload_bytes: null,
                    shared_enabled: false,
                    proxy_id: null,
                    proxy_ids: [],
                    proxy_failure_limit: 3,
                    authentication_required: false,
                    dc_migration_required: false,
                },
                created_at: '2026-12-20T08:00:00Z',
                proxies: [],
                route: { id, in_use: false, mode: 'idle', active_proxies: [] },
                dependencies: {
                    drives_count: 0,
                    channel_drives_count: 0,
                    uploaded_files_count: 0,
                    active_uploads_count: 0,
                    indexed_documents_count: 3,
                    media_chats_count: 1,
                    active_grants_count: 0,
                    pending_invites_count: 0,
                    vault_envelopes_count: 0,
                    recovery_receipts_count: 0,
                    pool_memberships_count: 0,
                    backup_policies_count: 0,
                    is_default_provider_preference: false,
                    is_managed_service: false,
                    is_system_messaging: false,
                },
                safe_delete: {
                    allowed: false,
                    reasons: ['has_indexed_documents', 'has_media_chats'],
                },
                can_change_account: false,
                consolidation_targets: [
                    { id: '99', label: 'Active Sibling', state: 'authorized', home_dc: 4, drive_count: 1 },
                ],
                events: [
                    {
                        id: '1',
                        event_kind: 'session_invalidated',
                        severity: 'error',
                        reason_code: 'session_invalidated',
                        summary: 'Telegram revoked or rejected this session key.',
                        metadata: {},
                        created_at: '2026-12-21T15:00:00Z',
                    },
                ],
            });
        }
        if (req.method === 'GET' && /^\/account\/telegram-connections\/\d+\/consolidation-preview$/.test(u.pathname)) {
            const id = u.pathname.split('/')[3];
            const target = u.searchParams.get('target_session_id') ?? '99';
            return send(res, 200, {
                eligible: true,
                blockers: [],
                source: { id, label: telegramLabel, state: 'invalidated', home_dc: 4 },
                target: { id: target, label: 'Active Sibling', state: 'authorized', home_dc: 4 },
                shared_account_id: '12345',
                will_transfer: {
                    drives: 0,
                    merged_drives: 0,
                    upload_bindings: 0,
                    indexed_documents: 3,
                    deduplicated_documents: 0,
                    media_chats: 1,
                    storage_preferences: 0,
                    backup_policies: 0,
                    pool_memberships: 0,
                    vault_envelopes: 0,
                },
                remaining_recovery_receipts: 0,
            });
        }
        if (req.method === 'POST' && /^\/account\/telegram-connections\/\d+\/transfer-dependencies$/.test(u.pathname)) {
            const id = u.pathname.split('/')[3];
            return send(res, 200, {
                source_session_id: id,
                target_session_id: '99',
                shared_account_id: '12345',
                transferred: {
                    drives: 0,
                    merged_drives: 0,
                    upload_bindings: 0,
                    indexed_documents: 3,
                    deduplicated_documents: 0,
                    media_chats: 1,
                    storage_preferences: 0,
                    backup_policies: 0,
                    pool_memberships: 0,
                    vault_envelopes: 0,
                },
                remaining_recovery_receipts: 0,
                source_safe_delete: { allowed: true, reasons: [] },
            });
        }
        if (req.method === 'POST' && u.pathname === '/admin/plans') {
            return send(res, 201, { id: '3', slug: 'team', name: 'Team' });
        }
        if (req.method === 'PATCH' && /^\/admin\/users\/\d+\/limits$/.test(u.pathname)) {
            return send(res, 200, {
                effective_limits: { plan_slug: 'free', max_bot_connections: 0, has_overrides: false },
                overrides: {},
            });
        }
        if (req.method === 'POST' && u.pathname === '/account/telegram-connections/42/reconnect') {
            musicStreamState = 'pending';
            warningReconnectMode = true;
            return send(res, 200, { id: '42', state: 'pending', authentication_required: false });
        }
        if (req.method === 'POST' && u.pathname === '/account/telegram-connections/42/auth/change-account') {
            let raw = '';
            for await (const chunk of req) raw += chunk;
            if (JSON.parse(raw).phone) {
                replacementPhoneRequest = JSON.parse(raw);
                return send(res, 200, { status: 'code_required', challenge_id: 'replacement_phone' });
            }
            assert.deepEqual(JSON.parse(raw), { current_account_id: '12345' });
            changeRequests++;
            if (changeRequests === 1) {
                return send(
                    res,
                    409,
                    { message: 'This connection has account-specific data or settings.' },
                    { 'X-Roxi-Telegram-Login': 'separate-connection' },
                );
            }
            return send(res, 200, {
                status: 'qr_required',
                challenge_id: 'change_fixture',
                qr_login_url: 'tg://login?token=synthetic',
                qr_expires_at: Math.floor(Date.now() / 1000) + (changeRequests === 2 ? 3 : 30),
            });
        }
        if (req.method === 'POST' && u.pathname === '/account/telegram-connections/42/auth/cancel') {
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const cancelled = JSON.parse(raw).challenge_id;
            if (cancelled === 'change_fixture') changeCancellations++;
            else cancelledPhoneChallenges.push(cancelled);
            return send(res, 200, {});
        }
        if (req.method === 'POST' && u.pathname === '/account/telegram-connections/42/auth/qr/poll') {
            let raw = '';
            for await (const chunk of req) raw += chunk;
            assert.deepEqual(JSON.parse(raw), { challenge_id: 'change_fixture' });
            if (changeRequests === 2) {
                qrRotations++;
                return send(res, 200, {
                    status: 'qr_required',
                    challenge_id: 'change_fixture',
                    qr_login_url: 'tg://login?token=rotated',
                    qr_expires_at: Math.floor(Date.now() / 1000) + 30,
                });
            }
            changedAccount = true;
            musicStreamState = 'ready';
            return send(res, 200, { status: 'authorized', challenge_id: null, account_id: '12349' });
        }
        if (req.method === 'POST' && u.pathname === '/account/telegram-connections/42/auth/phone') {
            if (legacyTelegramAccount) {
                let raw = '';
                for await (const chunk of req) raw += chunk;
                legacyPhoneRequest = JSON.parse(raw);
                return send(res, 200, { status: 'code_required', challenge_id: 'legacy_phone' });
            }
            loginCodesRequested++;
            return send(res, 200, { status: 'code_required', challenge_id: 'rxtg_auth_fixture' });
        }
        if (req.method === 'POST' && u.pathname === '/account/telegram-connections/42/auth/code') {
            if (!warningReconnectMode) {
                return send(
                    res,
                    410,
                    { message: 'Telegram sign-in was interrupted.' },
                    { 'X-Roxi-Telegram-Login': 'interrupted', 'Retry-After': '2' },
                );
            }
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const parsed = JSON.parse(raw);
            if (parsed.code === '00000') {
                return send(res, 200, { status: 'invalid_code', challenge_id: 'rxtg_auth_fixture' });
            }
            if (parsed.code === '99999') {
                return send(res, 409, {
                    message:
                        'This connection belongs to a different Telegram account. Add a new connection to link another account.',
                });
            }
            if (parsed.code === '54321') {
                musicStreamState = 'ready';
                return send(res, 200, { status: 'authorized', challenge_id: null, account_id: '12345' });
            }
            return send(res, 422, { message: 'Unexpected test code.' });
        }
        if (req.method === 'GET' && u.pathname === '/account/telegram-connections/routes') {
            return send(res, 200, {
                data: [
                    {
                        id: '42',
                        in_use: true,
                        mode: telegramRouteStatus.mode,
                        active_proxies: telegramRouteStatus.active_proxies,
                    },
                    { id: '43', in_use: true, mode: 'direct', active_proxies: [] },
                ],
            });
        }
        if (req.method === 'POST' && u.pathname === '/account/telegram-connections') {
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const parsed = JSON.parse(raw);
            newDriveConnection = {
                id: '45',
                kind: parsed.kind || 'personal',
                label: parsed.label || 'My Telegram',
                state: 'pending',
                account_id: null,
                home_dc: null,
                in_use: false,
                is_default: Boolean(parsed.is_default),
                destination_kind: parsed.destination_kind || 'saved_messages',
                destination_chat_id: parsed.destination_chat_id ?? null,
                destination_title: parsed.destination_title ?? null,
                quota_bytes: null,
                used_bytes: '0',
                max_upload_bytes: null,
                shared_enabled: false,
                proxy_id: parsed.proxy_ids?.[0] ?? null,
                proxy_ids: parsed.proxy_ids ?? [],
                proxy_failure_limit: 3,
                authentication_required: false,
                dc_migration_required: false,
            };
            telegramDrivesFixture.push({
                id: '900',
                session_id: '45',
                account_kind: parsed.kind,
                account_label: parsed.label,
                account_state: 'pending',
                label: parsed.label,
                destination_kind: parsed.destination_kind,
                destination_chat_id: parsed.destination_chat_id ?? null,
                destination_title: null,
                quota_bytes: null,
                used_bytes: '0',
                max_upload_bytes: null,
                is_default: parsed.is_default,
            });
            return send(res, 201, newDriveConnection);
        }
        if (req.method === 'POST' && u.pathname === '/account/telegram-connections/45/auth/phone') {
            let raw = '';
            for await (const chunk of req) raw += chunk;
            newDrivePhone = JSON.parse(raw);
            newDriveConnection.state = 'authorized';
            return send(res, 200, { status: 'authorized', account_id: '12347' });
        }
        if (req.method === 'POST' && u.pathname === '/account/telegram-connections/43/auth/bot') {
            botConnected = true;
            return send(res, 200, { status: 'authorized', account_id: '12348' });
        }
        if (req.method === 'GET' && u.pathname === '/account/telegram-connections') {
            send(res, 200, {
                live_auth_enabled: true,
                direct_login_allowed: false,
                is_admin: accountAdmin,
                connections: [
                    {
                        id: '42',
                        kind: 'personal',
                        label: telegramLabel,
                        state: musicStreamState === 'pending' ? 'pending' : 'authorized',
                        account_id: changedAccount ? '12349' : '12345',
                        has_verified_phone: !legacyTelegramAccount,
                        home_dc: musicStreamState === 'pending' ? null : 2,
                        in_use: musicStreamState !== 'pending',
                        is_default: true,
                        destination_kind: 'saved_messages',
                        destination_chat_id: null,
                        destination_title: null,
                        quota_bytes: null,
                        used_bytes: '0',
                        max_upload_bytes: null,
                        shared_enabled: false,
                        proxy_id: assignedProxy,
                        proxy_ids: assignedProxies,
                        proxy_failure_limit: proxyFailureLimit,
                        authentication_required: musicStreamState === 'authentication',
                        dc_migration_required: false,
                    },
                    {
                        id: '43',
                        kind: 'bot',
                        label: 'Archive bot',
                        state: botConnected ? 'authorized' : 'pending',
                        account_id: null,
                        in_use: false,
                        is_default: false,
                        home_dc: null,
                        destination_kind: 'channel',
                        destination_title: 'Backups',
                        used_bytes: '0',
                        shared_enabled: false,
                        proxy_id: null,
                    },
                    {
                        id: '44',
                        kind: 'personal',
                        label: 'Work',
                        state: workConnected ? 'authorized' : 'invalid_session',
                        account_id: duplicateTelegramAccount ? '12345' : '12346',
                        in_use: false,
                        is_default: false,
                        home_dc: 2,
                        destination_kind: 'group',
                        destination_title: 'Team',
                        used_bytes: '0',
                        shared_enabled: false,
                        proxy_id: null,
                    },
                    ...(showServiceSession
                        ? [
                              {
                                  id: '46',
                                  state: 'authorized',
                                  kind: 'personal',
                                  managed: true,
                                  label: 'Managed service account',
                              },
                          ]
                        : []),
                    ...(newDriveConnection ? [newDriveConnection] : []),
                ],
                drives: telegramDrivesFixture,
                shared_with_me: [],
                invites: [],
                grants: [],
            });
            return;
        }
        if (req.method === 'POST' && /^\/account\/telegram-connections\/(\d+)\/drives$/.test(u.pathname)) {
            const match = u.pathname.match(/^\/account\/telegram-connections\/(\d+)\/drives$/);
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const parsed = JSON.parse(raw);
            if (['private_chat', 'bot_chat'].includes(parsed.destination_kind)) {
                assert.equal(parsed.recipient_confirmed, true);
                assert.equal(
                    parsed.recipient_token,
                    parsed.destination_kind === 'bot_chat' ? 'test-bot' : 'test-person',
                );
                assert.equal(parsed.is_default, false);
            }
            const created = {
                id: String(701 + telegramDrivesFixture.length),
                session_id: match[1],
                account_kind: match[1] === '43' ? 'bot' : 'personal',
                account_label: match[1] === '44' ? 'Work' : match[1] === '43' ? 'Archive bot' : telegramLabel,
                account_state: 'authorized',
                label: parsed.label || 'Saved Messages',
                destination_kind: parsed.destination_kind || 'saved_messages',
                destination_chat_id: parsed.destination_chat_id ?? null,
                destination_title: parsed.destination_title ?? null,
                quota_bytes: null,
                used_bytes: '0',
                max_upload_bytes: null,
                is_default: Boolean(parsed.is_default),
                created_at: '2026-12-21T12:00:00Z',
            };
            if (created.is_default) {
                telegramDrivesFixture = telegramDrivesFixture.map((d) => ({ ...d, is_default: false }));
            }
            telegramDrivesFixture.push(created);
            send(res, 201, created);
            return;
        }
        if (req.method === 'GET' && /^\/account\/telegram-connections\/\d+\/dialogs$/.test(u.pathname)) {
            const drivePicker = u.searchParams.get('drive_recipients') === 'true';
            if (!drivePicker) telegramDialogRequests.push(u.search);
            if (drivePicker) {
                const data = [
                    ...telegramDialogsFixture,
                    {
                        peer_kind: 'user',
                        is_bot: false,
                        external_chat_id: '810123',
                        title: 'Test Person',
                        username: 'test_person',
                    },
                    {
                        peer_kind: 'user',
                        is_bot: true,
                        external_chat_id: '810124',
                        title: 'Test Bot',
                        username: 'example_bot',
                    },
                    { peer_kind: 'user', external_chat_id: '810125', title: 'Unsupported', username: null },
                ];
                send(res, 200, {
                    data,
                    total: data.length,
                    offset: 0,
                    has_more: false,
                    recipient_tokens: { 810123: 'test-person', 810124: 'test-bot' },
                });
                return;
            }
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
        if (req.method === 'POST' && u.pathname === '/verify-account/telegram/verify') {
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const body = raw ? JSON.parse(raw) : {};
            assert.equal(body.code, '۱۲۳۴۵۶');
            res.writeHead(303, { Location: '/files' });
            res.end();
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
            let raw = '';
            for await (const chunk of req) raw += chunk;
            const payload = JSON.parse(raw);
            assert.equal(payload.progress, true);
            syncRequests.push(payload);
            const playlistId = payload.playlist_id ? String(payload.playlist_id) : null;
            res.writeHead(200, { 'Content-Type': 'application/x-ndjson' });
            res.write('{"stage":"preparing"}\n{"stage":"connecting"}\n');
            if (syncMode === 'proxy') {
                res.end(
                    '{"stage":"error","status":502,"message":"Could not connect to Telegram through the assigned proxy route."}\n',
                );
                return;
            }
            if (syncMode === 'stall') {
                const paused = mediaChats.find((chat) => chat.id === id);
                paused.history_in_progress = true;
                paused.synced_track_count = 100;
                res.write(
                    '{"stage":"page_saved","pages":1,"scanned":100,"inserted":50,"total_tracks":100}\n{"stage":"fetching"}\n',
                );
                return;
            }
            res.write('{"stage":"fetching"}\n');
            await sleep(450);
            res.write('{"stage":"indexing","scanned":3}\n{"stage":"saving","tracks":2}\n');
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
                    rating: null,
                    tags: [],
                });
            }
            const target = mediaChats.find((c) => c.id === id);
            const switched = Boolean(target && payload.session_id && target.session_id !== String(payload.session_id));
            const relinked = switched ? target.synced_track_count : 0;
            mediaChats = mediaChats.map((c) =>
                c.id === id
                    ? {
                          ...c,
                          session_id: payload.session_id ? String(payload.session_id) : c.session_id,
                          last_synced_message_id: 50,
                          synced_track_count: c.synced_track_count + 2,
                          last_synced_at_unix: '1765110000',
                      }
                    : c,
            );
            const chat = mediaChats.find((c) => c.id === id);
            const playlistAdded = playlistId ? 2 : 0;
            if (playlistId) {
                mediaPlaylists = mediaPlaylists.map((pl) =>
                    pl.id === playlistId ? { ...pl, track_count: pl.track_count + playlistAdded } : pl,
                );
            }
            res.end(
                JSON.stringify({
                    stage: 'complete',
                    result: {
                        chat,
                        inserted: 2,
                        relinked,
                        duplicates_skipped: 0,
                        skipped_before_cursor: 0,
                        playlist_added: playlistAdded,
                    },
                }) + '\n',
            );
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
            if (req.method === 'HEAD') {
                assert.equal(req.headers['x-roxi-playback-check'], '1');
                musicStreamChecks++;
            } else musicStreamReads++;
            if (musicStreamState === 'pending') {
                res.setHeader('X-Roxi-Telegram-Sign-In', '42');
                res.setHeader('X-Roxi-Telegram-Connection', '42');
                return send(res, 409, { message: 'Authorize this Telegram connection before playing tracks.' });
            }
            if (['busy', 'migration', 'authentication'].includes(musicStreamState))
                return send(
                    res,
                    409,
                    { message: 'Telegram is unavailable.' },
                    { 'X-Roxi-Telegram-State': musicStreamState, 'X-Roxi-Telegram-Connection': '42' },
                );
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
            if (u.pathname === '/files/13/download-status') {
                prepared.add('13');
                send(res, 200, {
                    state: 'ready',
                    confirmed_bytes: String(previews.get('13').bytes.length),
                    total_bytes: String(previews.get('13').bytes.length),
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
    const pickSelect = async (selector, value) => {
        await wait(`!!document.querySelector(${JSON.stringify(selector)})`);
        await evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
        const optSel = `[role="option"][data-select-option-value=${JSON.stringify(String(value))}]`;
        await wait(`!!document.querySelector(${JSON.stringify(optSel)})`);
        await evaluate(`document.querySelector(${JSON.stringify(optSel)}).click()`);
        await wait(
            `document.querySelector(${JSON.stringify(selector)})?.getAttribute("data-select-value") === ${JSON.stringify(String(value))} && document.querySelector(${JSON.stringify(selector)})?.getAttribute("aria-expanded") === "false"`,
        );
    };
    await cdp('Runtime.enable');
    await cdp('Page.enable');
    await cdp('Page.addScriptToEvaluateOnNewDocument', {
        source: `try { if (localStorage.getItem('roxifile.locale') === null) localStorage.setItem('roxifile.locale', 'en'); } catch {}`,
    });
    await cdp('Page.navigate', { url: base + '/files' });
    await wait(row('file:9007199254740993') + '!==null');
    await wait(
        'Boolean(Array.from(document.querySelectorAll("button")).find(b => b.textContent.trim() === "Upload" && !b.disabled))',
    );
    await button('Upload');
    await wait('!!document.querySelector("[data-upload-dialog]")');
    assert.equal(
        await evaluate('document.querySelector("[data-transfer-slot]").getBoundingClientRect().height'),
        0,
        'Idle transfer engine must not consume bottom layout height',
    );
    assert.equal(
        await evaluate('document.querySelector("[data-transfer-toast]")'),
        null,
        'Idle state must not render a floating transfer toast',
    );
    assert.equal(
        await evaluate('getComputedStyle(document.querySelector("[data-upload-dialog]")).position === "fixed"'),
        true,
        'Upload dialog renders as a centered modal dialog',
    );
    assert.equal(
        await evaluate('document.querySelectorAll("[data-upload-dialog] select").length'),
        0,
        'Upload dialog renders ChoiceCards without native select elements',
    );
    await evaluate(
        `Array.from(document.querySelectorAll('[data-upload-dialog] button')).find(b => b.textContent.trim() === 'Close').click()`,
    );
    await wait('!document.querySelector("[data-upload-dialog]")');
    assert.equal(
        await evaluate(
            'document.querySelector("[data-shell-content]").getBoundingClientRect().bottom <= document.querySelector("[data-transfer-slot]").getBoundingClientRect().top + 1',
        ),
        true,
    );
    await button('New folder');
    await wait('!!document.querySelector("dialog[open] input")');
    await button('Cancel', 'document.querySelector("dialog")');
    await wait('!document.querySelector("dialog")');
    catalogFailure = true;
    await button('Refresh');
    await wait('document.querySelector("[data-slot=\\"toast-region\\"]")?.innerText.includes("503")');
    assert.equal(
        await evaluate('document.querySelector("main [role=alert]")'),
        null,
        'Files refresh error must render as a toast, not an inline alert banner inside main',
    );
    assert.equal(
        await evaluate('!!document.querySelector("[data-slot=\\"toast-region\\"] [data-toast-countdown]")'),
        true,
        'Error toast must display a countdown progress bar',
    );
    assert.equal(
        await evaluate('!!document.querySelector("[data-slot=\\"toast-region\\"] [data-toast-close]")'),
        true,
        'Error toast must display a close button',
    );
    // Verify hovering the toast region pauses the countdown animation.
    await evaluate(
        '(() => { const r = document.querySelector("[data-slot=\\"toast-region\\"]"); r.dispatchEvent(new PointerEvent("pointerenter", { bubbles: true })); })()',
    );
    await wait('document.querySelector("[data-slot=\\"toast-region\\"]")?.hasAttribute("data-expanded")');
    await evaluate(
        '(() => { const r = document.querySelector("[data-slot=\\"toast-region\\"]"); r.dispatchEvent(new PointerEvent("pointerleave", { bubbles: true })); })()',
    );
    await evaluate('document.querySelector("[data-slot=\\"toast-region\\"] [data-toast-close]").click()');
    await wait('!document.querySelector("[data-slot=\\"toast-region\\"]")?.innerText.includes("503")');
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
    await pickSelect('[role="dialog"] button[aria-label="Field"]', 'tag:tag');
    await wait('!!document.querySelector(\'[role="dialog"] button[aria-label="Tag match"]\')');
    await pickSelect('[role="dialog"] button[aria-label="Tag match"]', 'exclude');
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
        await evaluate(
            'Array.from(document.querySelectorAll("main button[aria-expanded]")).find(b => b.textContent.includes("Advanced usage details"))?.getAttribute("aria-expanded")',
        ),
        'false',
    );
    await evaluate(
        'Array.from(document.querySelectorAll("main button[aria-expanded]")).find(b => b.textContent.includes("Advanced usage details")).click()',
    );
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
        await evaluate(
            'Array.from(document.querySelectorAll("main button[aria-expanded]")).find(b => b.textContent.includes("Browser storage estimate"))?.getAttribute("aria-expanded")',
        ),
        'false',
    );
    await evaluate(
        'Array.from(document.querySelectorAll("main button[aria-expanded]")).find(b => b.textContent.includes("Browser storage estimate")).click()',
    );
    await wait('document.body.innerText.includes("Origin-wide estimate")');
    await pickSelect('main [data-storage-theme-select]', 'dark');
    await wait('document.documentElement.classList.contains("dark")');
    assert.equal(
        await evaluate(`document.querySelector('header [data-preferences="theme"]').getAttribute('data-theme')`),
        'dark',
    );
    await pickSelect('main [data-storage-theme-select]', 'system');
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
    await button('Telegram connections');

    const accountElement = (selector) => 'document.querySelector(' + JSON.stringify(selector) + ')';
    const accountClick = async (selector) => {
        await wait(accountElement(selector) + ' && !' + accountElement(selector) + '.disabled');
        await evaluate(accountElement(selector) + '.click()');
    };
    const closeAccountDialog = async (selector) => {
        await wait('!!' + accountElement(selector));
        await press('Escape');
        await wait('!' + accountElement(selector));
    };
    const tgDialog = (view) => '[data-telegram-dialog="' + view + '"]';
    const sharesRow = (selector) =>
        evaluate(
            `(()=>{const items=document.querySelectorAll('${selector}');return items.length>=2 && items[0].offsetTop===items[1].offsetTop && items[0].offsetWidth < 400;})()`,
        );
    await wait('document.querySelectorAll("[data-telegram-card]").length===3');
    assert.equal(await sharesRow('[data-telegram-card]'), true);
    assert.equal(
        await evaluate(
            '!!document.querySelector("[data-telegram-card] input, [data-telegram-card] form, [data-proxy-card], [data-managed-telegram]")',
        ),
        false,
    );
    await writeFile(
        join(temp, 'telegram-cards-desktop.png'),
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
    await accountClick('[data-telegram-menu="42"]');
    await accountClick('[data-telegram-details="42"]');
    await wait(accountElement(tgDialog('details')) + '?.innerText.includes("12345")');
    await wait(accountElement(tgDialog('details')) + '?.innerText.includes("8977")');
    await wait('!!document.querySelector("[data-connection-reason]")');
    await wait('!!document.querySelector("[data-consolidation-preview-btn]")');
    await accountClick('[data-consolidation-preview-btn="99"]');
    await wait('!!document.querySelector("[data-consolidation-confirm]")');
    await evaluate('document.querySelector("[data-consolidation-confirm]").click()');
    await accountClick('[data-consolidation-execute]');
    await wait('!document.querySelector("[data-consolidation-execute]")');
    await closeAccountDialog(tgDialog('details'));
    await accountClick('[data-telegram-edit="42"]');
    await wait('!!document.querySelector("#tg-edit-label-42")');
    await input('#tg-edit-label-42', 'Draft');
    await closeAccountDialog(tgDialog('edit'));
    await accountClick('[data-telegram-edit="42"]');
    await wait('document.querySelector("#tg-edit-label-42")?.value==="Personal account #42"');
    await input('#tg-edit-label-42', 'Personal account');
    await button('Save changes', accountElement(tgDialog('edit')));
    await wait(
        '!' +
            accountElement(tgDialog('edit')) +
            ' && document.querySelector("#telegram-connection-42")?.innerText.includes("Personal account")',
    );
    assert.equal(telegramLabel, 'Personal account');
    await accountClick('[data-telegram-edit="42"]');
    await wait('!!' + accountElement('[data-telegram-proxy-list="42"]'));
    await wait(
        'document.querySelector("[data-telegram-proxy-list]")?.innerText.includes("Direct sign-in is disabled")',
    );
    assert.equal(await evaluate('document.querySelector("[data-telegram-proxy-failure-limit]").value'), '3');
    const proxyRouteOrder = () =>
        evaluate(
            'Array.from(document.querySelectorAll("[data-telegram-proxy-route]")).map((el)=>el.getAttribute("data-telegram-proxy-route"))',
        );
    const addConnectionProxy = async (id) => {
        await wait('!!document.querySelector("[data-telegram-proxy-add]")');
        await evaluate('document.querySelector("[data-telegram-proxy-add]").click()');
        const optSel = `[role="option"][data-select-option-value=${JSON.stringify(id)}]`;
        await wait(`!!document.querySelector(${JSON.stringify(optSel)})`);
        await evaluate(`document.querySelector(${JSON.stringify(optSel)}).click()`);
        await wait(`!!document.querySelector('[data-telegram-proxy-route="${id}"]')`);
    };
    await addConnectionProxy('72');
    await addConnectionProxy('71');
    assert.deepEqual(await proxyRouteOrder(), ['72', '71'], 'selected proxies keep user-defined order');
    await accountClick('[data-telegram-proxy-up="71"]');
    assert.deepEqual(await proxyRouteOrder(), ['71', '72'], 'proxy order can be changed');
    await input('[data-telegram-proxy-failure-limit]', '5');
    await closeAccountDialog(tgDialog('edit'));
    assert.equal(connectionProxyPatch, undefined, 'cancelling route edits does not submit');
    await accountClick('[data-telegram-edit="42"]');
    await wait('!!' + accountElement('[data-telegram-proxy-list="42"]'));
    await addConnectionProxy('71');
    await addConnectionProxy('72');
    await accountClick('[data-telegram-proxy-down="71"]');
    await input('[data-telegram-proxy-failure-limit]', '5');
    await button('Save changes', accountElement(tgDialog('edit')));
    await wait('!document.querySelector("[data-telegram-dialog=edit]")');
    assert.deepEqual(connectionProxyPatch, {
        label: 'Personal account',
        destination_kind: 'saved_messages',
        destination_chat_id: null,
        destination_title: null,
        quota_bytes: null,
        max_upload_bytes: null,
        is_default: true,
        proxy_ids: ['72', '71'],
        proxy_failure_limit: 5,
        shared_enabled: false,
    });
    await wait('!!' + accountElement('[data-telegram-proxy-count="2"]'));
    await wait('document.querySelector("[data-telegram-active-proxy]")?.innerText.includes("Frankfurt")');
    assert.equal(
        await evaluate('document.querySelector("[data-telegram-active-proxy]")?.innerText.includes("Helsinki")'),
        true,
    );
    assert.equal(
        await evaluate('document.querySelector("[data-telegram-active-proxy]")?.dataset.telegramActiveProxy'),
        'proxy',
    );
    assert.equal(
        await evaluate(
            `document.querySelector('[data-telegram-card="43"] [data-telegram-active-proxy]')?.innerText.includes("Direct mode")`,
        ),
        true,
    );
    assert.equal(
        await evaluate('document.querySelector("[data-telegram-active-proxy]")?.innerText.includes("Office")'),
        false,
    );
    telegramRouteStatus = { mode: 'idle', active_proxies: [] };
    await wait('document.querySelector("[data-telegram-active-proxy]")?.innerText.includes("Idle")');
    await accountClick('[data-telegram-menu="42"]');
    await accountClick('[data-telegram-disconnect="42"]');
    await wait('!!document.querySelector("#tg-disc-pw-42")');
    await closeAccountDialog(tgDialog('disconnect'));
    await accountClick('[data-telegram-drives="42"]');
    await wait('!!' + accountElement(tgDialog('drives')));
    await button('Add Drive', accountElement(tgDialog('drives')));
    await closeAccountDialog(tgDialog('add-drive'));
    await button('Sharing');
    await closeAccountDialog(tgDialog('sharing'));
    await button('Add account');
    await wait('!!document.querySelector("[data-telegram-proxy-add]")');
    await addConnectionProxy('72');
    await input('[data-telegram-proxy-failure-limit]', '8');
    await closeAccountDialog(tgDialog('create'));
    await button('Add account');
    await wait('!!document.querySelector("[data-telegram-proxy-add]")');
    assert.deepEqual(await proxyRouteOrder(), [], 'a new account starts with no previous route selection');
    assert.equal(await evaluate('document.querySelector("[data-telegram-proxy-failure-limit]").value'), '3');
    await closeAccountDialog(tgDialog('create'));
    await accountClick('[data-account-section="proxies"]');
    await wait('document.querySelectorAll("[data-proxy-card]").length===2');
    assert.equal(await sharesRow('[data-proxy-card]'), true);
    assert.equal(
        await evaluate('!!document.querySelector("[data-proxy-card] input, [data-proxy-card] select")'),
        false,
    );
    await button('Add proxy');
    await closeAccountDialog('[data-proxy-editor="create"]');
    await accountClick('[data-proxy-edit="71"]');
    await wait('document.querySelector("#proxy-name")?.value==="Frankfurt"');
    assert.equal(await evaluate('!!document.querySelector("#proxy-pass")'), false);
    await input('#proxy-name', 'Berlin');
    await button('Save proxy', accountElement('[data-proxy-editor]'));
    await wait(accountElement('[data-proxy-card="71"]') + '?.innerText.includes("Berlin")');
    assert.deepEqual(proxyPatch, { name: 'Berlin' }, 'renaming must preserve the stored route and credentials');
    await accountClick('[data-proxy-menu="71"]');
    await accountClick('[data-proxy-diagnostics="71"]');
    await wait(accountElement('[data-proxy-diagnostics-dialog]') + '?.innerText.includes("120ms")');
    await button('Extended test', accountElement('[data-proxy-diagnostics-dialog]'));
    await wait('document.querySelector("[data-slot=\\"toast-region\\"]")?.innerText.includes("Probe completed")');
    assert.equal(extendedProbe, true);
    await closeAccountDialog('[data-proxy-diagnostics-dialog]');
    await accountClick('[data-proxy-menu="71"]');
    await accountClick('[data-proxy-schedule="71"]');
    await wait(accountElement('[data-proxy-card="71"]') + `?.querySelector('[title="Scheduled tests"]')!==null`);
    assert.equal(proxyFixture.scheduled, true);
    await accountClick('[data-proxy-menu="71"]');
    await accountClick('[data-proxy-delete="71"]');
    await closeAccountDialog('[data-proxy-delete-dialog]');
    await accountClick('[data-account-section="proxies"]');
    await wait('document.querySelectorAll("[data-proxy-card]").length===2');
    assert.equal(await evaluate('document.querySelectorAll("[data-telegram-card]").length'), 0);
    assert.deepEqual(assignedProxies, ['72', '71']);
    assert.equal(proxyAssignmentCount, 0, 'connection changes must not send a second routing request');
    assert.equal(proxyFailureLimit, 5);
    console.log(
        'PASS: compact Telegram and independent proxy sections, ordered multi-proxy selection, retry limit, save/cancel, scoped edits and diagnostics.',
    );
    await accountClick('[data-account-section="connections"]');
    await accountClick('[data-account-tab="managed"]');
    const servicePanel = `document.querySelector('[data-managed-telegram]')`;
    await wait(servicePanel + '?.innerText.includes("Dedicated fixture")');
    assert.equal(await evaluate(servicePanel + '.querySelectorAll("input,select").length'), 0);
    await button('Register account', servicePanel);
    await closeAccountDialog('[data-managed-register-modal]');
    await accountClick('[data-managed-edit="47"]');
    const managedEditor = accountElement('[data-managed-edit-modal="47"]');
    await wait('!!' + managedEditor + '?.querySelector("input")');
    await evaluate(
        `(()=>{const input=${managedEditor}?.querySelector("input");input.focus();input.dispatchEvent(new FocusEvent("focusout",{bubbles:true}));})()`,
    );
    for (let attempt = 0; attempt < 50 && !policyPreviews; attempt++) await sleep(100);
    assert.ok(policyPreviews > 0, 'editing the managed account must send a Precognition request');
    await evaluate(managedEditor + '.querySelector("input[type=checkbox]").click()');
    await evaluate(managedEditor + '.querySelector("[data-allow-channel-drives]").click()');
    await evaluate(managedEditor + '.querySelector("[data-allow-group-drives]").click()');
    await evaluate(managedEditor + '.querySelector("[data-allow-inbox]").click()');
    assert.equal(managedMode, 'paused');
    await button('Save', managedEditor);
    await wait(
        '!' +
            managedEditor +
            ' && document.querySelector("[data-slot=\\"toast-region\\"]")?.innerText.includes("Settings saved")',
    );
    assert.equal(managedMode, 'pairing');
    assert.equal(managedAllowChannelDrives, true);
    assert.equal(managedAllowGroupDrives, true);
    assert.equal(managedAllowInbox, true);
    await wait('!!document.querySelector("[data-managed-ops-panel]")');
    assert.ok(await evaluate('!!document.querySelector("[data-managed-alert=\\"801\\"]")'));
    await evaluate('document.querySelector("[data-managed-alert-ack=\\"801\\"]").click()');
    await wait('document.querySelector("[data-managed-alert=\\"801\\"]")?.innerText.includes("Acknowledged")');
    assert.equal(managedOpsAlerts[0].state, 'acknowledged');
    await evaluate('document.querySelector("[data-managed-reconcile]").click()');
    await wait('document.querySelector("[data-managed-ops-panel]")?.innerText.includes("#13")');
    console.log('PASS: administrator policy preview, pairing opt-in, capacity ops, alert ack, and reconciliation.');
    telegramRouteStatus = { mode: 'proxy', active_proxies: [{ id: '71', name: proxyFixture.name }] };
    await accountClick('[data-account-tab="accounts"]');
    await button('فارسی');
    await wait('document.querySelector("main").dir === "rtl" && document.body.innerText.includes("اتصالات تلگرام")');
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await wait('innerWidth === 390');
    assert.equal(
        await evaluate(
            'document.documentElement.scrollWidth <= innerWidth && document.querySelector("[data-shell-content]").scrollWidth <= document.querySelector("[data-shell-content]").clientWidth',
        ),
        true,
    );
    await wait(
        'document.querySelector("[data-telegram-active-proxy]")?.innerText.includes("Berlin") && document.querySelector("[data-telegram-active-proxy]").innerText.includes("پروکسی فعال")',
    );
    const settingsScreenshot = join(temp, 'account-settings-rtl-mobile.png');
    await writeFile(
        settingsScreenshot,
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );

    await wait('!!document.querySelector("[data-telegram-card]")');
    assert.equal(await sharesRow('[data-telegram-card]'), false);
    assert.equal(
        await evaluate(
            'document.querySelector("main nav button[aria-label=\\"بخش تنظیمات حساب\\"]").getAttribute("data-select-value")',
        ),
        'connections',
    );
    await cdp('Emulation.setDeviceMetricsOverride', { width: 320, height: 568, deviceScaleFactor: 1, mobile: false });
    await wait('innerWidth === 320');
    await wait(
        'document.querySelector("[data-telegram-card]").getBoundingClientRect().bottom <= document.querySelector("[data-transfer-slot]").getBoundingClientRect().top',
    );

    const fitsModal = (selector) =>
        evaluate(
            `(()=>{const el=${accountElement(selector)};return el.scrollWidth<=el.clientWidth+1 && el.getBoundingClientRect().width<=innerWidth;})()`,
        );
    await accountClick('[data-telegram-edit="42"]');
    await wait('!!' + accountElement(tgDialog('edit')));
    assert.equal(await fitsModal(tgDialog('edit')), true);
    await evaluate(`(async () => {
        const list = document.querySelector('[data-telegram-proxy-list]');
        const dialog = list.closest('[data-telegram-dialog]');
        await new Promise(resolve => requestAnimationFrame(resolve));
        await Promise.allSettled(dialog.getAnimations().map(animation => animation.finished));
        list.scrollIntoView({block:'center', behavior:'instant'});
    })()`);
    await writeFile(
        join(temp, 'telegram-proxy-order-fa.png'),
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
    await closeAccountDialog(tgDialog('edit'));
    await accountClick('[data-account-section="proxies"]');
    await accountClick('[data-proxy-edit="71"]');
    await accountClick('[data-proxy-editor] input[type="checkbox"]');
    await wait('!!document.querySelector("#proxy-pass")');
    assert.equal(await fitsModal('[data-proxy-editor]'), true);
    await closeAccountDialog('[data-proxy-editor]');
    await accountClick('[data-account-section="connections"]');
    await accountClick('[data-account-tab="accounts"]');
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await wait('innerWidth === 390');
    await button('English');
    await cdp('Emulation.clearDeviceMetricsOverride');
    await wait('innerWidth > 1024');
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await wait('innerWidth === 390');
    await pickSelect('main nav button[aria-label="Account section"]', 'proxies');
    await wait('document.querySelectorAll("[data-proxy-card]").length===2');
    assert.equal(await evaluate('document.querySelectorAll("[data-telegram-card]").length'), 0);
    assert.equal(
        await evaluate('document.documentElement.scrollWidth <= innerWidth'),
        true,
        'separate mobile proxy section remains contained',
    );
    await writeFile(
        join(temp, 'proxy-settings-english-mobile.png'),
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
    await pickSelect('main nav button[aria-label="Account section"]', 'connections');
    await wait('!!document.querySelector("[data-telegram-card]")');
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
            'Array.from(document.querySelectorAll("dialog button")).find(b=>b.textContent.trim()==="Projects").disabled',
        ),
        true,
    );
    await button('Archive', 'document.querySelector("dialog")');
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
    await button('Archive', 'document.querySelector("dialog")');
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
    await button('Archive', 'document.querySelector("dialog")');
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
    await wait('document.querySelector("dialog")?.innerText.includes("Standard (server-searchable)")');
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
    // Package 1 Offline UX: 503 auto-prepare -> pin -> row badge -> /offline manager -> offline banner + direct verified preview -> Check health -> remove.
    prepared.delete('13');
    await clickRow('file:13');
    await button('Offline copies');
    await wait(
        'Array.from(document.querySelectorAll("dialog button")).some(b=>b.textContent.trim()==="Pin offline"&&!b.disabled)',
    );
    await button('Pin offline', dialog);
    await wait(dialog + '?.innerText.includes("Pinned and verified.")');
    assert.equal(prepared.has('13'), true, 'Single-click Pin offline must auto-prepare uncached 503 file');
    await button('Close', dialog);
    await wait('!document.querySelector("dialog")');
    await wait(row('file:13') + '?.querySelector("[data-offline-pinned=true]") !== null');
    await evaluate('document.querySelector("aside a[href=\\"/offline\\"]").click()');
    await wait('location.pathname === "/offline" && !!document.querySelector("[data-offline-item=\\"13:1\\"]")');
    await cdp('Network.emulateNetworkConditions', {
        offline: true,
        latency: 0,
        downloadThroughput: 0,
        uploadThroughput: 0,
    });
    await wait('navigator.onLine === false && !!document.querySelector("[data-offline-banner]")');
    await button('Preview', 'document.querySelector("[data-offline-item=\\"13:1\\"]")');
    await wait('document.querySelector("[data-offline-preview-dialog] img")?.naturalWidth === 1');
    await button('Close', 'document.querySelector("[data-offline-preview-dialog]")');
    await wait('!document.querySelector("[data-offline-preview-dialog]")');
    await cdp('Network.emulateNetworkConditions', {
        offline: false,
        latency: 0,
        downloadThroughput: -1,
        uploadThroughput: -1,
    });
    await wait('navigator.onLine === true && !document.querySelector("[data-offline-banner]")');
    await button('Check health');
    await wait('document.body.innerText.includes("saved file(s) are healthy")');
    // Clean up saved copy so subsequent assertions start clean.
    await button('Remove', 'document.querySelector("[data-offline-item=\\"13:1\\"]")');
    await wait('!document.querySelector("[data-offline-item=\\"13:1\\"]")');
    await evaluate('document.querySelector("aside a[href=\\"/files\\"]").click()');
    await wait(row('directory:7') + '!==null');
    await evaluate(row('directory:7') + '.querySelector("a").click()');
    await wait('location.search.includes("directory=7") && ' + row('file:14') + '!==null');
    console.log(
        'PASS: Package 1 offline manager, 503 auto-prepare, row badge, offline banner, health check and direct verified offline preview.',
    );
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
    assert.equal(await evaluate('document.querySelector("[data-transfer-slot]").getBoundingClientRect().height'), 0);
    console.log('PASS: mobile RTL drawer, focus restoration and zero-height persistent transfer slot.');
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
        ['/verify-account', 'تأیید حساب', []],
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
    await cdp('Page.navigate', { url: base + '/verify-account?tg_verify=1' });
    await wait('document.querySelector("h1")?.textContent === "تأیید حساب"');
    assert.equal(
        await evaluate(
            'getComputedStyle(document.querySelector("main")).direction === "rtl" && document.documentElement.scrollWidth <= innerWidth',
        ),
        true,
        'Telegram bot verification page stays horizontally contained in RTL',
    );
    assert.equal(
        await evaluate(
            'document.querySelector("[data-verify-method=\\"telegram\\"]")?.getAttribute("aria-pressed") === "true" && !document.querySelector("[data-verify-method=\\"telegram\\"]").disabled && !!document.querySelector("[data-verify-method=\\"email\\"]")?.disabled && document.querySelector("[data-verify-method=\\"email\\"]").innerText.includes("غیرفعال")',
        ),
        true,
        'Verification method switcher selects Telegram and shows Email as disabled',
    );
    assert.equal(
        await evaluate(
            'document.querySelector("[data-telegram-verify-link]")?.getAttribute("href") === "https://t.me/roxi_verify_bot?start=verify_fixture_nonce_1234" && !!document.querySelector("[data-telegram-verify-refresh]")',
        ),
        true,
        'Telegram bot verification link and refresh control render properly',
    );
    await input('[data-telegram-verify-form] input[name="code"]', '۱۲۳۴۵۶');
    await evaluate('document.querySelector("[data-telegram-verify-form] button[type=submit]").click()');
    await wait('location.pathname === "/files"');
    console.log(
        'PASS: Telegram bot verification page, method switcher, deep link, refresh button, Persian digits submit, RTL mobile.',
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
    assert.equal(await evaluate('!!document.querySelector("[data-admin-plans-section]")'), true);
    assert.equal(await evaluate('document.querySelectorAll("[data-admin-plan-row]").length'), 2);
    assert.equal(
        await evaluate(
            'document.querySelectorAll(\'section[aria-label*="ممیزی"] table tbody tr, section[aria-label*="audit"] table tbody tr\').length',
        ),
        1,
    );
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
    await wait('!!document.querySelector("[data-add-device-slot]")');
    assert.equal(
        await evaluate('!!document.querySelector(\'[aria-labelledby="quick-drive-title"]\')'),
        false,
        'Devices tab must stay clean without Quick Drive Telegram card',
    );
    await evaluate('document.querySelector("[data-add-device-slot]").click()');
    await wait('!!document.querySelector(\'[data-pair-device-dialog] button[type="submit"]\')');
    await evaluate('document.querySelector(\'[data-pair-device-dialog] button[type="submit"]\').click()');
    await wait("!!document.querySelector('[data-pair-device-dialog] [data-pairing-deep-link]')");
    const pairModalText = await evaluate('document.querySelector("[data-pair-device-dialog]").innerText');
    assert.ok(pairModalText.includes('roxifile://pair?'), 'Pairing modal shows one-time deep link');
    assert.ok(pairModalText.includes('curl -fsSL'), 'Pairing modal shows curl install command');
    assert.ok(pairModalText.includes('/clients/linux/install.sh | sh'), 'Pairing modal shows Linux install script');
    assert.ok(pairModalText.includes("--link 'roxifile://pair?"), 'Pairing modal quotes deep link in shell command');
    assert.ok(pairModalText.includes('roxifile-mesh-agent app'), 'Pairing modal shows simple setup app command');
    assert.ok(pairModalText.includes('roxifile-mesh-agent connect'), 'Pairing modal shows one-line connect command');
    await evaluate('document.querySelector(\'[data-pairing-os="windows"]\').click()');
    await wait('document.querySelector("[data-pair-device-dialog]").innerText.includes("install.ps1")');
    assert.ok(
        (await evaluate('document.querySelector("[data-pair-device-dialog]").innerText')).includes('irm '),
        'Windows tab shows PowerShell irm installer',
    );
    await evaluate('document.querySelector(\'[data-pairing-os="android"]\').click()');
    await wait("!!document.querySelector('[data-pair-device-dialog] [data-android-apk-download]')");
    assert.ok(
        (await evaluate('document.querySelector(\'[data-android-apk-download]\').getAttribute("href")')).includes(
            '/clients/android/download',
        ),
        'Android tab links to APK download endpoint',
    );
    assert.equal(
        await evaluate('document.documentElement.scrollWidth <= window.innerWidth'),
        true,
        'Add device pairing modal stays contained in 390px RTL',
    );
    await evaluate(
        `Array.from(document.querySelectorAll('[data-pair-device-dialog] button')).find(b => b.textContent.trim() === 'بستن').click()`,
    );
    await wait('!document.querySelector("[data-pair-device-dialog]")');
    console.log('PASS: Storage Network Card Grid, Add Device slot, OS install scripts, and pairing link flow.');
    const openTelegramTab = async () => {
        await wait('!!document.querySelector(\'[data-storage-tab="telegram"]\')');
        await evaluate('document.querySelector(\'[data-storage-tab="telegram"]\').click()');
    };
    showServiceSession = true;
    await openTelegramTab();
    const driveModal = '[data-add-telegram-drive-dialog]';
    const driveGroup = (id) => '[data-telegram-connection-card="' + id + '"]';
    const driveIn = (id, drive) => driveGroup(id) + ' [data-telegram-drive-card="' + drive + '"]';
    const openDrivePicker = async () => {
        await accountClick('[data-add-telegram-drive-slot]');
        await wait('!!' + accountElement('[data-choose-connection="44"]'));
        assert.equal(
            await evaluate('!!document.querySelector("[data-tg-drive-mode], [data-selected-connection]")'),
            false,
        );
    };
    const driveCapture = async (name) => {
        await evaluate('document.fonts.ready.then(() => true)');
        await evaluate(
            'Promise.all(document.getAnimations().filter(a => a.effect?.getTiming().iterations === 1).map(a => a.finished.catch(() => {}))).then(() => true)',
        );
        await writeFile(
            join(temp, name + '.png'),
            Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
        );
    };
    await wait('document.querySelectorAll("[data-telegram-connection-card]").length === 3');
    assert.equal(
        await evaluate(accountElement('[data-storage-tab="telegram"]') + '.textContent.trim().endsWith("0")'),
        true,
    );
    legacyTelegramAccount = true;
    musicStreamState = 'pending';
    await evaluate('window.dispatchEvent(new Event("roxifile:telegram-connections-changed"))');
    await accountClick('[data-telegram-drive-connect="42"]');
    await wait('!!' + accountElement('[data-inline-change-account]'));
    assert.equal(await evaluate('!!' + accountElement('#inline-phone-42')), false);
    assert.equal(await evaluate(accountElement(driveModal) + '.innerText.includes("12345")'), true);
    await accountClick('[data-inline-method-phone]');
    await wait('!!' + accountElement('#inline-phone-42'));
    await input('#inline-phone-42', '+12025550197');
    const sendInlineCode = '[data-telegram-inline-auth-form="42"] button[type="submit"]';
    assert.equal(await evaluate(accountElement(sendInlineCode) + '.disabled'), true);
    await accountClick('[data-confirm-telegram-phone]');
    await wait('!' + accountElement(sendInlineCode) + '.disabled');
    await input('#inline-phone-42', '2025550198');
    assert.equal(await evaluate(accountElement(sendInlineCode) + '.disabled'), true);
    await accountClick('[data-confirm-telegram-phone]');
    await accountClick(sendInlineCode);
    await wait('!!' + accountElement('#inline-code-42'));
    assert.deepEqual(legacyPhoneRequest, { phone: '+12025550198', confirmed_account_id: '12345' });
    await input('#inline-code-42', '۱۲۳٤٥');
    await wait(accountElement('#inline-code-42') + '.value === "12345"');
    await closeAccountDialog(driveModal);
    await accountClick('[data-telegram-drive-connect="42"]');
    await accountClick('[data-inline-change-account]');
    assert.equal(changeRequests, 0);
    await accountClick('[data-inline-start-qr]');
    await wait('!' + accountElement('[data-inline-start-qr]'));
    assert.equal(await evaluate('!!' + accountElement(driveModal + ' canvas')), false);
    assert.equal(await evaluate('!!' + accountElement(driveModal + ' [role="alert"]')), false);
    await accountClick('[data-inline-separate-connection]');
    await wait('!!' + accountElement('#sn-tg-new-label'));
    await closeAccountDialog(driveModal);
    await accountClick('[data-telegram-drive-connect="42"]');
    await accountClick('[data-inline-change-account]');
    await accountClick('[data-inline-start-qr]');
    await wait('!!' + accountElement(driveModal + ' canvas[role="img"]'));
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    const qrLink = accountElement('[data-telegram-login-qr] a');
    const qrCanvas = accountElement('[data-telegram-login-qr] canvas');
    const originalQr = await evaluate(qrCanvas + '.toDataURL()');
    await evaluate(
        `Object.defineProperty(navigator, 'clipboard', {configurable: true, value: {writeText: async (value) => {window.fixtureCopied = value;}}}); true`,
    );
    await accountClick('[data-copy-telegram-login]');
    await wait('window.fixtureCopied === "tg://login?token=synthetic"');
    await wait(qrLink + '?.getAttribute("href") === "tg://login?token=rotated"');
    assert.equal(qrRotations, 1);
    assert.equal(await evaluate('window.fixtureCopied'), 'tg://login?token=synthetic');
    assert.notEqual(await evaluate(qrCanvas + '.toDataURL()'), originalQr);
    await accountClick('[data-copy-telegram-login]');
    await wait('window.fixtureCopied === "tg://login?token=rotated"');
    await evaluate(`navigator.clipboard.writeText = async () => {throw new Error('fixture permission denied')}; true`);
    await accountClick('[data-copy-telegram-login]');
    await wait(
        'document.querySelector("[data-telegram-login-qr] input[readonly]")?.value === "tg://login?token=rotated"',
    );
    await evaluate('delete navigator.clipboard; delete window.fixtureCopied');
    await accountClick('[data-qr-use-phone]');
    await wait('!!' + accountElement('#inline-phone-42'));
    assert.equal(changeCancellations, 1);
    assert.equal(replacementPhoneRequest, undefined);
    assert.equal(await evaluate('!!' + qrLink), false);
    await input('#inline-phone-42', '+12025550199');
    await accountClick('[data-confirm-telegram-phone]');
    await accountClick(sendInlineCode);
    await wait('!!' + accountElement('#inline-code-42'));
    assert.deepEqual(replacementPhoneRequest, { phone: '+12025550199', current_account_id: '12345' });
    await closeAccountDialog(driveModal);
    console.log(
        'PASS: Telegram QR expiry rotates the canvas and copy target. Code sign-in cancels QR and requires explicit phone confirmation.',
    );
    await wait('!!' + accountElement('[data-telegram-drive-connect="42"]'));
    assert.equal(changedAccount, false);
    await accountClick('[data-telegram-drive-connect="42"]');
    await accountClick('[data-inline-change-account]');
    await accountClick('[data-inline-start-qr]');
    await accountClick('[data-inline-poll-qr]');
    await wait('!!' + accountElement('[data-selected-connection="42"]'));
    assert.equal(changedAccount, true);
    assert.deepEqual(cancelledPhoneChallenges, ['legacy_phone', 'replacement_phone']);
    assert.equal(changeCancellations, 1);
    assert.equal(changeRequests, 3);
    assert.equal(loginCodesRequested, 0, 'a QR refresh must not send a phone code');
    await closeAccountDialog(driveModal);
    changedAccount = false;
    duplicateTelegramAccount = true;
    musicStreamState = 'pending';
    await evaluate('window.dispatchEvent(new Event("roxifile:telegram-connections-changed"))');
    await accountClick('[data-telegram-drive-connect="42"]');
    await wait('!!' + accountElement('[data-inline-use-active="44"]'));
    assert.equal(await evaluate(accountElement(driveModal) + '.innerText.includes("Work")'), true);
    assert.equal(await evaluate('!!document.querySelector("#inline-phone-42, [data-inline-start-qr]")'), false);
    await accountClick('[data-inline-use-active="44"]');
    await wait('!!' + accountElement('[data-selected-connection="44"]'));
    assert.equal(loginCodesRequested, 0);
    assert.equal(changeRequests, 3);
    await closeAccountDialog(driveModal);
    duplicateTelegramAccount = false;
    musicStreamState = 'ready';
    legacyTelegramAccount = false;
    await evaluate('window.dispatchEvent(new Event("roxifile:telegram-connections-changed"))');
    console.log(
        'PASS: existing Telegram account switches inline after approval, cancels safely, offers a separate connection and never sends unsolicited phone codes.',
    );
    await openDrivePicker();
    assert.equal(await evaluate('document.querySelectorAll("[data-choose-connection]").length'), 3);
    assert.equal(await evaluate('!!' + accountElement('[data-choose-connection="46"]')), false);
    await driveCapture('telegram-connection-picker-rtl');
    await accountClick('[data-choose-connection="42"]');
    await input('#sn-tg-auto-title', 'Personal draft');
    await accountClick('[data-change-connection]');
    await accountClick('[data-choose-connection="44"]');
    assert.equal(await evaluate(accountElement('#sn-tg-auto-title') + '.value'), '');
    await accountClick('[data-tg-drive-mode="saved"]');
    await accountClick('[data-tg-add-destination]');
    await wait('!!' + accountElement(driveIn('44', '701')));
    assert.equal(
        telegramDrivesFixture[0].session_id,
        '44',
        'explicit destination must override the default connection',
    );
    assert.equal(telegramDrivesFixture[0].destination_kind, 'saved_messages');
    await accountClick('[data-add-drive-for="44"]');
    await accountClick('[data-tg-drive-mode="saved"]');
    await wait('!!' + accountElement(driveModal + ' [role=status]'));
    assert.equal(
        await evaluate('!!' + accountElement('[data-tg-add-destination]')),
        false,
        'Saved Messages cannot be added twice',
    );
    await accountClick('[data-tg-drive-mode="pick"]');
    await wait('!!' + accountElement('[data-drive-chat="70002"]'));
    assert.equal(
        await evaluate('!!' + accountElement('[data-drive-chat="70003"]')),
        false,
        'Saved Messages is never a channel',
    );
    await accountClick('[data-drive-chat="70002"]');
    await accountClick('[data-tg-add-destination]');
    await wait('!!' + accountElement(driveIn('44', '702')));
    assert.equal(telegramDrivesFixture[1].destination_kind, 'group');
    assert.equal(telegramDrivesFixture[1].is_default, false, 'adding a drive keeps the existing default');
    await openDrivePicker();
    await accountClick('[data-choose-connection="44"]');
    await accountClick('[data-tg-drive-mode="pick"]');
    await wait(accountElement('[data-drive-chat="70002"]') + '?.disabled');
    await accountClick('[data-drive-chat="70001"]');
    await accountClick('[data-tg-add-destination]');
    await wait('!!' + accountElement(driveIn('44', '703')));
    await wait(
        'document.querySelectorAll("[data-telegram-connection-card=\\"44\\"] [data-telegram-drive-card]").length === 3',
    );
    for (const id of ['701', '702', '703']) {
        const label = await evaluate(
            accountElement(driveIn('44', id) + ' [data-drive-connection="44"]') + '.innerText',
        );
        assert.match(label, /Work/);
        assert.match(label, /متصل/);
    }
    assert.equal(await evaluate('!!' + accountElement(driveGroup('42') + ' [data-telegram-drive-card]')), false);
    await evaluate(accountElement(driveIn('44', '702')) + '.scrollIntoView({block:"center"})');
    await driveCapture('telegram-grouped-drives-rtl');
    await cdp('Emulation.setDeviceMetricsOverride', { width: 1857, height: 945, deviceScaleFactor: 1, mobile: false });
    await evaluate(accountElement('[data-telegram-drive-grid]') + '.scrollIntoView({block:"center"})');
    await driveCapture('telegram-desktop-rtl');
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await accountClick('[data-add-drive-for="44"]');
    workConnected = false;
    await evaluate('window.dispatchEvent(new Event("roxifile:telegram-connections-changed"))');
    await wait('!' + accountElement('[data-selected-connection]'));
    assert.equal(
        await evaluate('!!' + accountElement('[data-tg-add-destination]')),
        false,
        'availability changes cannot retarget a draft',
    );
    await closeAccountDialog(driveModal);
    workConnected = true;
    await evaluate('window.dispatchEvent(new Event("roxifile:telegram-connections-changed"))');
    await wait('!!' + accountElement('[data-add-drive-for="44"]'));
    await accountClick('[data-telegram-drive-connect="43"]');
    await wait('!!' + accountElement('[data-telegram-inline-auth-dialog] [data-telegram-inline-auth-form="43"]'));
    await closeAccountDialog(driveModal);
    await openDrivePicker();
    await accountClick('[data-choose-connection="43"]');
    await input('#inline-bot-43', 'synthetic-test-only');
    await accountClick('[data-telegram-inline-auth-form="43"] button[type="submit"]');
    await wait('!!' + accountElement('[data-selected-connection="43"]'));
    assert.equal(await evaluate('!!' + accountElement('[data-tg-drive-mode="saved"]')), false);
    await input('#sn-tg-auto-title', 'Bot backups');
    await input('#sn-tg-bot-chat-id', '-1001234567890');
    await accountClick('[data-tg-add-destination]');
    await wait('!!' + accountElement(driveIn('43', '704')));
    await openDrivePicker();
    await accountClick('[data-tg-dialog-mode="new_account"]');
    await pickSelect('#sn-tg-new-proxy', '71');
    await input('#sn-tg-new-label', 'New connection');
    await accountClick('[data-tg-inline-create-submit]');
    await wait('!!' + accountElement(driveModal + ' [data-telegram-inline-auth-form="45"]'));
    assert.equal(await evaluate('location.pathname'), '/storage-network');
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    assert.deepEqual(newDriveConnection.proxy_ids, ['71']);
    const countrySelect = accountElement('#inline-phone-45-country');
    const callingCode = accountElement('#inline-phone-45-calling-code');
    const nationalNumber = accountElement('#inline-phone-45');
    const phoneGroup = nationalNumber + '.closest("[data-telegram-phone-group]")';
    assert.equal(await evaluate(countrySelect + '.value'), 'IR');
    assert.equal(await evaluate(callingCode + '.value'), '98');
    assert.equal(await evaluate(phoneGroup + '.dir'), 'ltr');
    assert.equal(await evaluate(phoneGroup + '.innerText.includes("🇮🇷")'), true);
    assert.equal(await evaluate(phoneGroup + '.querySelector("span.ms-2").textContent'), '+');
    assert.equal(await evaluate(phoneGroup + '.scrollWidth <= ' + phoneGroup + '.clientWidth'), true);
    await evaluate(
        `(() => { const el = ${countrySelect}; el.value = "GB"; el.dispatchEvent(new Event("change", {bubbles:true})); })()`,
    );
    await wait(callingCode + '.value === "44"');
    await input('#inline-phone-45-calling-code', '۹۸');
    await wait(countrySelect + '.value === "IR"');
    await input('#inline-phone-45', '0912');
    assert.equal(await evaluate(nationalNumber + '.form.querySelector("button[type=submit]").disabled'), true);
    await input('#inline-phone-45', '9120000000');
    await wait('!' + nationalNumber + '.form.querySelector("button[type=submit]").disabled');
    await input('#inline-phone-45', '۰۹۱۲ ۰۰۰ ۰۰۰۰');
    assert.equal(await evaluate(nationalNumber + '.value'), '9120000000');
    await input('#inline-phone-45', '09120000001');
    await wait(nationalNumber + '.value === "9120000001"');
    await evaluate(
        `(() => {const data = new DataTransfer(); data.setData("text/plain", "+98 0912 000 0000"); ${nationalNumber}.dispatchEvent(new ClipboardEvent("paste", {bubbles:true, cancelable:true, clipboardData:data}));})()`,
    );
    await wait(nationalNumber + '.value === "9120000000"');
    await accountClick('[data-telegram-inline-auth-form="45"] button[type="submit"]');
    await wait('!!' + accountElement('[data-selected-connection="45"]'));
    assert.deepEqual(newDrivePhone, { phone: '+989120000000' });
    console.log('PASS: Telegram phone group in RTL, country selection, prefix editing and normalized phone request.');
    await accountClick('[data-tg-drive-mode="saved"]');
    await wait('!!' + accountElement(driveModal + ' [role=status]'));
    await closeAccountDialog(driveModal);
    await wait('!!' + accountElement(driveIn('45', '900')));
    await cdp('Emulation.clearDeviceMetricsOverride');
    await chooseLocale({ evaluate, wait }, 'en');
    await wait(accountElement(driveIn('44', '702')) + '.innerText.includes("Connected")');
    assert.ok(await evaluate(accountElement(driveIn('44', '702')) + '.getBoundingClientRect().height < 216'));
    assert.ok(
        await evaluate(
            accountElement(driveIn('44', '702')) +
                '.getBoundingClientRect().width < ' +
                accountElement('[data-telegram-drive-grid]') +
                '.clientWidth * 0.54',
        ),
    );
    await evaluate(accountElement('[data-telegram-drive-grid]') + '.scrollIntoView({block:"center"})');
    await driveCapture('telegram-grouped-drives-en');
    await button('Add Drive', 'document.querySelector("main section")');
    await wait('!!' + accountElement('[data-choose-connection="45"]'));
    await accountClick('[data-choose-connection="44"]');
    await driveCapture('telegram-drive-destination-en');
    assert.match(await evaluate(accountElement('[data-selected-connection="44"]') + '.innerText'), /3 drives/);
    await accountClick('[data-tg-drive-mode="pick"]');
    await wait('!!' + accountElement('[data-drive-chat="810123"]'));
    assert.equal(await evaluate('!!' + accountElement('[data-drive-chat="810125"]')), false);
    await accountClick('[data-drive-chat="810123"]');
    assert.equal(await evaluate(accountElement('[data-tg-add-destination]') + '.disabled'), true);
    assert.equal(await evaluate('!!' + accountElement('#sn-tg-default')), false);
    await accountClick('#sn-tg-confirm-recipient');
    await accountClick('[data-drive-chat="810124"]');
    assert.equal(await evaluate(accountElement('#sn-tg-confirm-recipient') + '.checked'), false);
    await accountClick('#sn-tg-confirm-recipient');
    await driveCapture('telegram-recipient-confirmation-en');
    await accountClick('[data-tg-add-destination]');
    await wait('!' + accountElement(driveModal));
    assert.equal(telegramDrivesFixture.at(-1).destination_kind, 'bot_chat');
    await openDrivePicker();
    await accountClick('[data-choose-connection="44"]');
    await accountClick('[data-tg-drive-mode="pick"]');
    await wait('!!' + accountElement('[data-drive-chat="810123"]'));
    await accountClick('[data-drive-chat="810123"]');
    await accountClick('#sn-tg-confirm-recipient');
    await accountClick('[data-tg-add-destination]');
    await wait('!' + accountElement(driveModal));
    assert.equal(telegramDrivesFixture.at(-1).destination_kind, 'private_chat');
    await wait(accountElement(driveIn('44', telegramDrivesFixture.at(-1).id)) + '?.innerText.includes("810123")');
    assert.equal(
        await evaluate(
            accountElement(driveIn('44', telegramDrivesFixture.at(-1).id)) + '.innerText.includes("Set as default")',
        ),
        false,
    );
    // Restore the pending bot used by the player warning and reconnection scenarios.
    botConnected = false;
    showServiceSession = false;
    newDriveConnection = undefined;
    telegramDrivesFixture = [];
    await evaluate('window.dispatchEvent(new Event("roxifile:telegram-connections-changed"))');
    await chooseLocale({ evaluate, wait }, 'fa');
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    assert.deepEqual(runtimeErrors, []);
    console.log(
        'PASS: Telegram connection picker, grouped drives, explicit non-default targets, duplicate prevention, stale connections, bot and new account sign-in, RTL/EN.',
    );
    console.log('Telegram screenshots: ' + temp);
    const quickPanel = `document.querySelector('[aria-labelledby="quick-drive-title"]')`;
    await wait('!!' + quickPanel + '?.querySelector("button")');
    await evaluate(quickPanel + '.querySelector("button").click()');
    await wait('!!' + quickPanel + '?.querySelector(\'a[href^="https://t.me/"]\')');
    assert.equal(
        await evaluate(quickPanel + '.querySelector(\'a[href^="https://t.me/"]\').href'),
        'https://t.me/roxi_fixture?text=' + quickCode,
    );
    assert.ok(
        await evaluate(quickPanel + '.querySelector(\'a[href="/account?section=vault"]\') !== null'),
        'Quick Drive panel must link to Private Vault',
    );
    const quickDetails = await evaluate(quickPanel + '.innerText');
    assert.ok(quickDetails.includes('@roxi_fixture'));
    assert.ok(quickDetails.includes('8192'));
    assert.ok(quickDetails.includes('1024'));
    assert.ok(quickDetails.includes('انتقال فایل هنوز فعال نیست'));
    quickState = 'observed';
    await cdp('Page.reload');
    await openTelegramTab();
    await wait(quickPanel + '?.innerText.includes("71623")');
    assert.equal(await evaluate(quickPanel + '.querySelector(\'a[href^="https://t.me/"]\')'), null);
    await evaluate(quickPanel + '.querySelector("button").click()');
    await wait(quickPanel + '?.innerText.includes("@roxi_fixture")');
    assert.equal(quickState, 'paired');
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    console.log('PASS: Quick Drive pairing with a synthetic private message and explicit confirmation.');
    await evaluate(
        `[...document.querySelectorAll('main [role=tab]')].find(tab => tab.textContent.includes('انتقال')).click()`,
    );
    await wait(
        `document.querySelector('#cross-mesh-root')?.getAttribute('data-select-value')==='13' && document.body.innerText.includes('در انتظار بارگذاری تلگرام')`,
    );
    const crossPanel = "document.querySelector('#cross-route-select').closest('section')";
    await evaluate(`document.querySelector('#cross-op-select').click()`);
    await wait('document.querySelectorAll("[role=option]").length > 0');
    assert.equal(await evaluate('document.querySelector("[role=option][data-select-option-value=move]")===null'), true);
    await evaluate(`document.querySelector('#cross-op-select').click()`);
    await pickSelect('#cross-route-select', 'mesh_to_telegram');
    await wait(`document.querySelector('#cross-mesh-root')?.getAttribute('data-select-value')==='12'`);
    assert.equal(await evaluate(`document.querySelector('#cross-mesh-path').required`), true);
    const readBefore = crossReads;
    crossStatus = 'completed';
    await wait(crossPanel + ".innerText.includes('تکمیل شد')");
    assert.ok(crossReads > readBefore);
    await evaluate(`(() => {
        const input = document.querySelector('#cross-mesh-path');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, 'mesh-fixture.bin');
        input.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    const submitCopy = "document.querySelector('#cross-mesh-path').form.requestSubmit()";
    await evaluate(submitCopy);
    await wait('document.querySelector("[data-slot=\\"toast-region\\"]")?.innerText.includes("موقتاً متوقف")');
    await evaluate(submitCopy);
    await wait(crossPanel + ".querySelector('button[type=submit]')?.disabled === false");
    assert.equal(crossRequests.length, 2);
    assert.equal(crossRequests[0].source_root_id, 12);
    assert.equal(crossRequests[0].operation, 'copy');
    assert.ok(crossRequests[0].request_id);
    assert.equal(crossRequests[1].request_id, crossRequests[0].request_id);
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    console.log('PASS: Telegram and Mesh copies, folder grants, upload confirmation and background status refresh.');
    await cdp('Page.reload');
    await openTelegramTab();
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
    await openTelegramTab();
    await wait(channelPanel + '?.innerText.includes("-1007778889991")');
    await evaluate(
        `Array.from(${channelPanel}.querySelectorAll("button")).find(b => b.textContent.includes("تأیید کانال خصوصی")).click()`,
    );
    await wait(channelPanel + '?.innerText.includes("Archive Vault")');
    assert.equal(channelDrives.length, 1);
    channelDrives[0].state = 'permission_lost';
    channelDrives[0].permission_loss_reason = 'service_missing_post_rights';
    await cdp('Page.reload');
    await openTelegramTab();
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
    const groupPanel = `document.querySelector('[data-managed-group-drives]')`;
    await wait(groupPanel + '?.innerText.includes("درایوهای گروه خصوصی")');
    assert.ok(
        (await evaluate(groupPanel + '.innerText')).includes('به‌تنهایی هیچ دسترسی وبی'),
        'Group Drive panel must disclose zero implicit web access',
    );
    assert.ok(
        (await evaluate(groupPanel + '.innerText')).includes('رمزنشده'),
        'Group Drive panel must disclose plaintext Telegram imports',
    );
    assert.ok(
        await evaluate(`!!${groupPanel}.querySelector('a[href="/account?section=vault"]')`),
        'Group Drive panel must link to Private Vault',
    );
    await evaluate(
        `(() => { const el = ${groupPanel}.querySelector('input'); const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set; setter.call(el, 'Family Backup'); el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); })()`,
    );
    await evaluate(
        `Array.from(${groupPanel}.querySelectorAll('button')).find(b => b.textContent.includes('اتصال گروه خصوصی')).click()`,
    );
    await wait(groupPanel + '?.innerText.includes("ROXI-GRP-")');
    groupChallengeState = 'observed';
    await evaluate(
        `Array.from(${groupPanel}.querySelectorAll('button')).find(b => b.textContent.includes('بازخوانی')).click()`,
    );
    await wait(groupPanel + '?.innerText.includes("تأیید درایو گروهی")');
    await evaluate(
        `Array.from(${groupPanel}.querySelectorAll('button')).find(b => b.textContent.includes('تأیید درایو گروهی')).click()`,
    );
    await wait('!!' + groupPanel + '?.querySelector("[data-group-drive=\\"99\\"]")');
    await evaluate(`${groupPanel}.querySelector('[data-group-deletion-policy="99"]').click()`);
    await wait(groupPanel + '?.innerText.includes("حذف پیام‌های تلگرام هنگام پاک‌سازی")');
    assert.equal(groupDrives[0].deletion_policy, 'delete_telegram');
    await evaluate(`${groupPanel}.querySelector('[data-group-grants-toggle="99"]').click()`);
    await wait(`!!${groupPanel}.querySelector('[data-group-grants="99"]')`);
    await evaluate(
        `(() => { const el = ${groupPanel}.querySelector('[data-grant-email="99"]'); const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set; setter.call(el, 'family@example.test'); el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); })()`,
    );
    await evaluate(`${groupPanel}.querySelector('[data-grant-role="uploader"]').click()`);
    await evaluate(`${groupPanel}.querySelector('[data-grant-submit="99"]').click()`);
    await wait(
        groupPanel + '?.querySelector("[data-group-grant=\\"701\\"]")?.innerText.includes("family@example.test")',
    );
    await evaluate(`${groupPanel}.querySelector('[data-revoke-grant="701"]').click()`);
    await wait(`!${groupPanel}.querySelector('[data-group-grant="701"]')`);
    assert.equal(groupGrants.length, 0);
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    console.log(
        'PASS: Private Group Drive challenge, confirmation, deletion policy, family grant/revoke, and 390px RTL containment.',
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
            inbox_import_documents: true,
            inbox_import_audio: true,
            inbox_import_video: true,
            inbox_import_photos: true,
            inbox_project_music: true,
            inbox_project_gallery: true,
            inbox_duplicate_policy: 'skip',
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
            audio_title: null,
            audio_artist: null,
            audio_duration_seconds: 0,
            state: 'imported',
            file_id: '881',
            music_track_id: null,
            gallery_projected: false,
            duplicate_of_file_id: null,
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
            audio_title: null,
            audio_artist: null,
            audio_duration_seconds: 0,
            state: 'quota_exceeded',
            file_id: null,
            music_track_id: null,
            gallery_projected: false,
            duplicate_of_file_id: null,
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
            audio_title: null,
            audio_artist: null,
            audio_duration_seconds: 0,
            state: 'skipped_protected',
            file_id: null,
            music_track_id: null,
            gallery_projected: false,
            duplicate_of_file_id: null,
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
            audio_title: 'Deleted Track',
            audio_artist: 'Roxi',
            audio_duration_seconds: 180,
            state: 'source_missing',
            file_id: null,
            music_track_id: null,
            gallery_projected: false,
            duplicate_of_file_id: null,
            failure_reason: 'source_message_missing',
            message_date_unix: '1765110080',
        },
        {
            id: '505',
            drive_id: '97',
            peer_kind: 'direct_user',
            message_id: 45,
            filename: 'album-track.flac',
            mime_type: 'audio/flac',
            size_bytes: '16384',
            media_kind: 'audio',
            is_protected_payload: false,
            audio_title: 'Album Track',
            audio_artist: 'Artist',
            audio_duration_seconds: 210,
            state: 'imported',
            file_id: '882',
            music_track_id: '77',
            gallery_projected: false,
            duplicate_of_file_id: null,
            failure_reason: null,
            message_date_unix: '1765110090',
        },
        {
            id: '506',
            drive_id: '97',
            peer_kind: 'direct_user',
            message_id: 46,
            filename: 'sunset.jpg',
            mime_type: 'image/jpeg',
            size_bytes: '4096',
            media_kind: 'photo',
            is_protected_payload: false,
            audio_title: null,
            audio_artist: null,
            audio_duration_seconds: 0,
            state: 'imported',
            file_id: '883',
            music_track_id: null,
            gallery_projected: true,
            duplicate_of_file_id: null,
            failure_reason: null,
            message_date_unix: '1765110095',
        },
        {
            id: '507',
            drive_id: '97',
            peer_kind: 'direct_user',
            message_id: 47,
            filename: 'sunset-dup.jpg',
            mime_type: 'image/jpeg',
            size_bytes: '4096',
            media_kind: 'photo',
            is_protected_payload: false,
            audio_title: null,
            audio_artist: null,
            audio_duration_seconds: 0,
            state: 'skipped_duplicate',
            file_id: null,
            music_track_id: null,
            gallery_projected: false,
            duplicate_of_file_id: '883',
            failure_reason: 'duplicate_document_skipped',
            message_date_unix: '1765110096',
        },
        {
            id: '508',
            drive_id: '97',
            peer_kind: 'direct_user',
            message_id: 48,
            filename: 'clip.mp4',
            mime_type: 'video/mp4',
            size_bytes: '8192',
            media_kind: 'video',
            is_protected_payload: false,
            audio_title: null,
            audio_artist: null,
            audio_duration_seconds: 0,
            state: 'skipped_rule',
            file_id: null,
            music_track_id: null,
            gallery_projected: false,
            duplicate_of_file_id: null,
            failure_reason: 'media_kind_excluded:video',
            message_date_unix: '1765110097',
        },
    ];
    await cdp('Page.reload');
    await openTelegramTab();
    const inboxPanel = `document.querySelector('[data-managed-telegram-inbox]')`;
    await wait(inboxPanel + '?.innerText.includes("notes-inbox.pdf")');
    const inboxText = await evaluate(inboxPanel + '.innerText');
    assert.ok(inboxText.includes('رمزنشده'), 'Inbox must disclose plaintext visibility in Persian');
    assert.ok(inboxText.includes('رمزنگاری‌شده (ردشده)'), 'Protected payload must show excluded status');
    assert.ok(inboxText.includes('پیام اصلی در تلگرام دیگر در دسترس نیست'), 'Missing source must be disclosed');
    assert.ok(inboxText.includes('موسیقی'), 'Audio receipt must show Music projection badge');
    assert.ok(inboxText.includes('گالری'), 'Photo receipt must show Gallery projection badge');
    assert.ok(inboxText.includes('تکراری (ردشده)'), 'Duplicate receipt must show skipped duplicate status');
    assert.ok(inboxText.includes('فیلترشده با قانون'), 'Rule-filtered receipt must show skipped rule status');
    await evaluate(`${inboxPanel}.querySelector('[data-inbox-rules-toggle="97"]').click()`);
    await wait(`!!${inboxPanel}.querySelector('[data-inbox-rules="97"]')`);
    await evaluate(`${inboxPanel}.querySelector('[data-inbox-rule="inbox_import_video"]').click()`);
    await wait(
        `document.querySelector('[data-inbox-rule="inbox_import_video"]')?.getAttribute('aria-pressed') === 'false'`,
    );
    assert.equal(inboxDrives[0].inbox_import_video, false);
    await evaluate(`${inboxPanel}.querySelector('[data-inbox-duplicate-policy="keep_both"]').click()`);
    await wait(
        `document.querySelector('[data-inbox-duplicate-policy="keep_both"]')?.getAttribute('aria-pressed') === 'true'`,
    );
    assert.equal(inboxDrives[0].inbox_duplicate_policy, 'keep_both');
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
        'PASS: Opt-in Telegram Inbox toggle, rules, projections, plaintext disclosure, receipt statuses, retry, and 390px RTL containment.',
    );
    await wait('!!document.querySelector("[data-managed-backup-export]")');
    assert.ok(
        await evaluate(
            'document.querySelector("[data-managed-backup-export]")?.innerText.includes("فهرست فایل‌های درایو مدیریت‌شده")',
        ),
    );
    assert.ok(
        await evaluate('!!document.querySelector("[data-managed-backup-export] a[href=\\"/account?section=vault\\"]")'),
    );
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    console.log('PASS: Managed backup & catalog export card and 390px RTL containment.');
    await cdp('Page.navigate', { url: base + '/music' });
    await wait(
        'location.pathname === "/music" && !!document.body && document.body.innerText.includes("Midnight Prelude")',
    );
    assert.equal(await evaluate('!!document.querySelector("header [data-slot=\\"segmented-control\\"]")'), true);
    musicAware = true;
    await evaluate('document.querySelector("[data-music-grid]").click()');
    await wait('document.querySelector("[data-music-layout]")?.dataset.musicLayout === "grid"');
    assert.equal(await evaluate('document.documentElement.scrollWidth <= innerWidth'), true);
    await evaluate('document.querySelector("[data-music-list]").click()');
    await wait('document.querySelector("[data-music-layout]")?.dataset.musicLayout === "list"');
    const musicReportsBefore = playbackReports.length;
    await evaluate(
        `document.querySelector('[data-player-slot] audio').muted=true;document.querySelector('button[aria-label*="Midnight Prelude"]:not([aria-pressed])').click()`,
        true,
    );
    await wait('document.querySelector("[data-player-slot] audio")?.currentTime>0.15');
    await wait(
        '!!document.querySelector("[data-wave-seek] canvas") && !!document.querySelector("[data-wave-seek] [data-buffered-range]")',
    );
    assert.equal(
        await evaluate('document.querySelector("[data-wave-seek] [data-buffered-percent]").dataset.bufferedPercent'),
        '100',
    );
    assert.equal(
        await evaluate(
            'document.querySelector("[data-player-crossfade]").getBoundingClientRect().width > 0 && document.querySelector("[data-music-player]").offsetHeight <= 84',
        ),
        true,
    );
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
    await evaluate(
        `Array.from(document.querySelectorAll('main button')).find(b=>b.textContent.includes('لیست پخش جدید')).click()`,
    );
    await wait('!!document.querySelector("[data-create-playlist] #pl-name")');
    await press('Escape');
    await wait('!document.querySelector("[data-create-playlist]")');
    assert.equal(createdPlaylists.length, 0);
    await evaluate('document.querySelector("[data-playlist-card]").click()');
    await wait('!!document.querySelector("[data-playlist-add]") && !!document.querySelector("[data-music-track]")');
    await evaluate('document.querySelector("[data-playlist-add]").click()');
    await wait('!!document.querySelector("[data-playlist-picker] [data-playlist-choice]")');
    await press('Escape');
    await wait('!document.querySelector("[data-playlist-picker]")');
    await evaluate('document.querySelector("[data-playlist-back]").click()');
    await wait('!!document.querySelector("[data-playlist-card]")');
    // Extended ROXI-16E/16F checks: folders, search, discover, follow/like, edit, reorder, copy, manage, bulk remove, snapshot restore, delete.
    await evaluate('document.querySelector("[data-folder-create]").click()');
    await wait('!!document.querySelector("[data-folder-dialog] #pl-folder-name")');
    await evaluate(`(() => {
        const el = document.querySelector("#pl-folder-name");
        const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
        set.call(el, "Studio Sets");
        el.dispatchEvent(new Event("input", { bubbles: true }));
    })()`);
    await evaluate('document.querySelector("[data-folder-save]").click()');
    await wait('document.body.innerText.includes("Studio Sets") && !document.querySelector("[data-folder-dialog]")');
    await evaluate('document.querySelector("[data-folder-chip]").click()');
    await wait('!document.querySelector("[data-playlist-card=\\"1101\\"]")');
    await evaluate('document.querySelector("[data-folder-chip]").click()');
    await wait('!!document.querySelector("[data-playlist-card=\\"1101\\"]")');
    await evaluate('document.querySelector("[data-folder-delete]").click()');
    await wait('!!document.querySelector("[data-folder-delete-confirm]")');
    await evaluate('document.querySelector("[data-folder-delete-confirm]").click()');
    await wait('!document.querySelector("[data-folder-chip]")');
    await evaluate('document.querySelector("[data-playlists-mode-discover]").click()');
    await wait('document.body.innerText.includes("Community Radio")');
    await evaluate('document.querySelector("[data-playlists-mode-mine]").click()');
    await wait('!!document.querySelector("[data-playlist-card=\\"1101\\"]")');
    await evaluate('document.querySelector("[data-playlist-card=\\"1101\\"]").click()');
    await wait(
        '!!document.querySelector("[data-playlist-follow]") && !!document.querySelector("[data-playlist-edit]")',
    );
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    await evaluate('document.querySelector("[data-playlist-follow]").click()');
    await wait('document.querySelector("[data-playlist-follow]").getAttribute("aria-pressed") === "true"');
    await evaluate('document.querySelector("[data-playlist-like]").click()');
    await wait('document.querySelector("[data-playlist-like]").getAttribute("aria-pressed") === "true"');
    await evaluate('document.querySelector("[data-playlist-edit]").click()');
    await wait('!!document.querySelector("[data-create-playlist] #pl-name")');
    await evaluate(`(() => {
        const el = document.querySelector("#pl-name");
        const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
        set.call(el, "Focus Mix Pro");
        el.dispatchEvent(new Event("input", { bubbles: true }));
    })()`);
    await pickSelect('[data-playlist-visibility-select]', 'public');
    await evaluate('document.querySelector("[data-playlist-collaborative-switch]").click()');
    await evaluate('document.querySelector("[data-playlist-copy-switch]").click()');
    await evaluate('document.querySelector("[data-create-playlist] button[type=submit]").click()');
    await wait(
        'document.body.innerText.includes("Focus Mix Pro") && !document.querySelector("[data-create-playlist]")',
    );
    await wait('document.body.innerText.includes("public")');
    await evaluate('document.querySelector("[data-music-actions=\\"1001\\"]").click()');
    await wait('!!document.querySelector("[data-playlist-move-down=\\"1001\\"]")');
    await evaluate('document.querySelector("[data-playlist-move-down=\\"1001\\"]").click()');
    await wait('document.querySelector("[data-music-track]").getAttribute("data-music-track") === "1099"');
    await evaluate('document.querySelector("[data-music-actions=\\"1099\\"]").click()');
    await wait('!!document.querySelector("[data-playlist-copy-track=\\"1099\\"]")');
    await evaluate('document.querySelector("[data-playlist-copy-track=\\"1099\\"]").click()');
    await wait('true');
    await sleep(250);
    assert.ok(copiedPlaylistTracks.includes('/media/playlists/1101/tracks/1099/copy'));
    await evaluate('document.querySelector("[data-playlist-manage]").click()');
    await wait('!!document.querySelector("[data-playlist-manage-dialog]")');
    await evaluate(`(() => {
        const el = document.querySelector("[data-member-email-input]");
        const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
        set.call(el, "collab@example.test");
        el.dispatchEvent(new Event("input", { bubbles: true }));
    })()`);
    await pickSelect('[data-member-role-select]', 'editor');
    await evaluate('document.querySelector("[data-member-invite-submit]").click()');
    await wait('document.body.innerText.includes("collab@example.test")');
    await evaluate('document.querySelector("[data-manage-tab-snapshots]").click()');
    await wait('!!document.querySelector("[data-snapshot-label-input]")');
    await evaluate(`(() => {
        const el = document.querySelector("[data-snapshot-label-input]");
        const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
        set.call(el, "Snapshot v1");
        el.dispatchEvent(new Event("input", { bubbles: true }));
    })()`);
    await evaluate('document.querySelector("[data-snapshot-save]").click()');
    await wait(
        'document.body.innerText.includes("Snapshot v1") && !!document.querySelector("[data-snapshot-restore]")',
    );
    await press('Escape');
    await wait('!document.querySelector("[data-playlist-manage-dialog]")');
    await evaluate('document.querySelector("[data-playlist-bulk-toggle]").click()');
    await wait('!!document.querySelector("[data-playlist-select=\\"1001\\"]")');
    await evaluate('document.querySelector("[data-playlist-select=\\"1001\\"]").click()');
    await wait('!!document.querySelector("[data-playlist-bulk-remove]")');
    await evaluate('document.querySelector("[data-playlist-bulk-remove]").click()');
    await wait('!document.querySelector("[data-music-track=\\"1001\\"]")');
    await evaluate('document.querySelector("[data-playlist-manage]").click()');
    await wait('!!document.querySelector("[data-manage-tab-snapshots]")');
    await evaluate('document.querySelector("[data-manage-tab-snapshots]").click()');
    await wait('!!document.querySelector("[data-snapshot-restore]")');
    await evaluate('document.querySelector("[data-snapshot-restore]").click()');
    await wait('!!document.querySelector("[data-music-track=\\"1001\\"]")');
    await press('Escape');
    await wait('!document.querySelector("[data-playlist-manage-dialog]")');
    await evaluate('document.querySelector("[data-playlist-back]").click()');
    await wait('!!document.querySelector("[data-playlist-card]")');
    // Create and delete a temporary playlist to confirm delete confirmation flow.
    await evaluate(
        `Array.from(document.querySelectorAll('main button')).find(b=>b.textContent.includes('لیست پخش جدید')).click()`,
    );
    await wait('!!document.querySelector("[data-create-playlist] #pl-name")');
    await evaluate(`(() => {
        const el = document.querySelector("#pl-name");
        const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
        set.call(el, "Temp Delete");
        el.dispatchEvent(new Event("input", { bubbles: true }));
    })()`);
    await evaluate('document.querySelector("[data-create-playlist] button[type=submit]").click()');
    await wait('document.body.innerText.includes("Temp Delete") && !document.querySelector("[data-create-playlist]")');
    await evaluate('document.querySelector("[data-playlist-card=\\"1102\\"]").click()');
    await wait('!!document.querySelector("[data-playlist-edit]")');
    await evaluate('document.querySelector("[data-playlist-edit]").click()');
    await wait('!!document.querySelector("[data-playlist-delete]")');
    await evaluate('document.querySelector("[data-playlist-delete]").click()');
    await wait('!!document.querySelector("[data-playlist-delete-confirm]")');
    await evaluate('document.querySelector("[data-playlist-delete-confirm]").click()');
    await wait(
        '!!document.querySelector("[data-playlist-card=\\"1101\\"]") && !document.body.innerText.includes("Temp Delete")',
    );
    assert.ok(deletedPlaylistIds.includes('1102'));
    assert.ok(playlistEdits.some((e) => e.op === 'reorder'));
    assert.ok(playlistEdits.some((e) => e.op === 'remove' && e.track_ids?.[0] === 1001));
    createdPlaylists.length = 0;
    playlistEdits.length = 0;
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    assert.deepEqual(runtimeErrors, []);
    console.log(
        'PASS: production Music workspace (library, favorites, playlists, ROXI-16E/16F) and 390px RTL containment.',
    );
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
    await wait('!!document.querySelector("dialog[open] [data-sync-pause-autoload]")');
    await evaluate('document.querySelector("dialog[open] [data-sync-pause-autoload]").click()');
    await sleep(600);
    assert.equal(telegramDialogRequests.length, firstOpenRequests, 'Pause stops automatic background dialog loading');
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
    // Refresh resumes automatic continuous background loading without clicking Load More.
    await evaluate(`document.querySelector('dialog[open] button[aria-label="به‌روزرسانی فهرست تلگرام"]').click()`);
    await evaluate(`(() => {
        const input = document.querySelector('dialog[open] input[type="search"]');
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setter.call(input, 'Special Choices');
        input.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    await wait(
        'document.querySelector("dialog[open]").innerText.includes("Special Choices Audio") && !document.querySelector("dialog[open] [data-sync-pause-autoload]")',
    );
    await evaluate(`(() => {
        const input = document.querySelector('dialog[open] input[type="search"]');
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setter.call(input, '');
        input.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    await wait(
        'document.querySelector("dialog[open]").innerText.includes("Synth Radio") && document.querySelector("dialog[open]").innerText.includes("Special Choices Audio") && !Array.from(document.querySelectorAll("dialog[open] button")).some(el => el.textContent.includes("بارگذاری بیشتر"))',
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
        '(() => { const b = Array.from(document.querySelectorAll("dialog[open] footer button")).find(el => el.textContent.includes("افزودن و همگام‌سازی همه (2)")); return !!b && !b.disabled; })()',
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
        'document.querySelector("dialog[open]").innerText.includes("2 مورد انتخاب‌شده") && document.querySelector("dialog[open]").innerText.includes("افزودن و همگام‌سازی همه (2)")',
    );
    const countSelector = 'dialog[open] input[inputmode="numeric"]';
    const setSyncCount = (count) =>
        evaluate(`(() => {
        const input = document.querySelector('${countSelector}');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, '${count}');
        input.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    assert.equal(
        await evaluate(`document.querySelector('dialog[open] [data-sync-scope=all]').getAttribute('aria-pressed')`),
        'true',
        'Telegram sync must default to All tracks',
    );
    assert.equal(
        await evaluate(`!document.querySelector('${countSelector}')`),
        true,
        'Numeric limit input is hidden when All tracks is active',
    );
    await evaluate(`document.querySelector('dialog[open] [data-sync-scope=limit]').click()`);
    await wait(`!!document.querySelector('${countSelector}')`);
    assert.equal(await evaluate(`document.querySelector('${countSelector}').value`), '50');
    await setSyncCount('۰');
    await wait(
        `Array.from(document.querySelectorAll('dialog[open] footer button')).find(b => b.textContent.includes('افزودن و همگام‌سازی')).disabled`,
    );
    await setSyncCount('۱۶۵');
    await wait(
        `!Array.from(document.querySelectorAll('dialog[open] footer button')).find(b => b.textContent.includes('افزودن و همگام‌سازی ۱۶۵ (2)')).disabled`,
    );
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] footer button')).find(b => b.textContent.includes('افزودن و همگام‌سازی ۱۶۵ (2)')).click()`,
    );
    await wait(
        `document.querySelector('dialog[open] [role=progressbar]')?.getAttribute('aria-valuenow') === '0' && document.querySelector('dialog[open] footer').innerText.includes('دریافت پیام‌های صوتی')`,
    );
    await wait(`document.querySelector('dialog[open] [role=progressbar]')?.getAttribute('aria-valuenow') === '1'`);
    await wait('document.querySelector("dialog[open]").innerText.includes("2 منبع همگام‌سازی شد")');
    assert.deepEqual(
        syncRequests.map(({ limit, all_history }) => [limit, all_history]),
        [
            [165, undefined],
            [165, undefined],
        ],
    );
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
    await wait('document.querySelector("dialog[open]")?.innerText.includes("همگام‌سازی همه (همهٔ آهنگ‌ها)")');
    assert.equal(telegramDialogRequests.length, afterSync, 'Saved sources open without Telegram discovery');
    assert.equal(musicDocumentsRequests, 0, 'Documents stay collapsed until requested');
    const startSync = `Array.from(document.querySelectorAll('dialog[open] button')).find(b => b.textContent.includes('همگام‌سازی همه (همهٔ آهنگ‌ها)')).click()`;
    assert.equal(
        await evaluate(
            `document.querySelector('dialog[open] [data-sync-scope=all]').getAttribute('aria-pressed') === 'true' && !document.querySelector('${countSelector}') && document.querySelector('dialog[open]').innerText.includes('تا ابتدای هر کانال یا چت')`,
        ),
        true,
        'Reopening saved sources defaults to All tracks',
    );
    syncMode = 'proxy';
    await evaluate(startSync);
    await wait(`document.querySelector('dialog[open] [role=alert]')?.innerText.includes('سلامت پروکسی')`);
    assert.equal(syncedMediaChatIds.length, 2, 'Proxy failure pauses the batch and preserves the selection');
    syncMode = 'stall';
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] [role=alert] button')).find(b => b.textContent.includes('تلاش دوباره')).click()`,
    );
    await wait(`document.querySelector('dialog[open] footer')?.innerText.includes('100 بررسی شد')`);
    assert.deepEqual(
        syncRequests.slice(-2).map(({ limit, all_history }) => [limit, all_history]),
        [
            [undefined, true],
            [undefined, true],
        ],
    );
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] footer button')).find(b => b.textContent.includes('توقف انتظار')).click()`,
    );
    await wait(
        `document.querySelector('dialog[open] [role=alert]')?.innerText.includes('انتظار متوقف شد') && !document.querySelector('dialog[open] [role=progressbar]')`,
    );
    await wait(`document.querySelector('dialog[open]').innerText.includes('ادامهٔ همگام‌سازی')`);
    assert.equal(
        await evaluate(
            `document.querySelector('dialog[open] [role=alert]').innerText.includes('100 آهنگ در کتابخانه')`,
        ),
        true,
    );
    assert.equal(
        await evaluate(
            `document.querySelector('dialog[open]').scrollWidth <= document.querySelector('dialog[open]').clientWidth`,
        ),
        true,
    );
    syncMode = 'normal';
    await evaluate(`document.querySelector('dialog[open] summary').click()`);
    await wait('document.querySelector("dialog[open] details[open]")?.innerText.includes("Radio Test.wav")');
    assert.equal(musicDocumentsRequests, 1);
    await pickSelect('dialog[open] [data-sync-playlist-select]', '__new__');
    await wait(`!!document.querySelector('dialog[open] [data-sync-new-playlist-name]')`);
    assert.equal(
        await evaluate(
            `Array.from(document.querySelectorAll('dialog[open] button')).find(b => b.textContent.includes('همگام‌سازی همه در لیست پخش')).disabled`,
        ),
        true,
        'Sync to new playlist stays disabled until a name is provided',
    );
    await evaluate(`(() => {
        const input = document.querySelector('dialog[open] [data-sync-new-playlist-name]');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, 'Roadtrip Mix');
        input.dispatchEvent(new Event('input', { bubbles: true }));
        for (const cb of document.querySelectorAll('dialog[open] input[type="checkbox"]')) cb.click();
    })()`);
    await wait(
        `(() => { const b = Array.from(document.querySelectorAll('dialog[open] footer button')).find(el => el.textContent.includes('همگام‌سازی همه در لیست پخش (2)')); return !!b && !b.disabled; })()`,
    );
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] footer button')).find(b => b.textContent.includes('همگام‌سازی همه در لیست پخش (2)')).click()`,
    );
    await wait(
        `document.querySelector('dialog[open]').innerText.includes('Roadtrip Mix') && document.querySelector('dialog[open]').innerText.includes('4 مورد به «Roadtrip Mix» اضافه شد')`,
    );
    assert.equal(createdPlaylists.length, 1, 'Sync creates the new playlist once');
    assert.equal(createdPlaylists[0].name, 'Roadtrip Mix');
    assert.deepEqual(
        syncRequests.slice(-2).map(({ all_history, playlist_id }) => [all_history, playlist_id]),
        [
            [true, Number(createdPlaylists[0].id)],
            [true, Number(createdPlaylists[0].id)],
        ],
    );
    assert.equal(
        await evaluate(
            `document.querySelector('dialog[open]').scrollWidth <= document.querySelector('dialog[open]').clientWidth`,
        ),
        true,
        'Sync-to-playlist controls stay contained in 390px RTL',
    );
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] nav button')).find(b => b.textContent.includes('کانال‌ها')).click()`,
    );
    await wait('document.querySelector("dialog[open]").innerText.includes("Synth Radio")');
    assert.equal(telegramDialogRequests.length, afterSync + 1, 'Rebound Telegram account cannot reuse old dialogs');
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] footer button')).find(b => b.textContent.trim() === 'بستن').click()`,
    );
    await wait('!document.querySelector("dialog[open]")');
    // Switching a saved source whose original connection is unavailable uses the current authorized connection.
    const choicesChatId = String(mediaChatNextId++);
    mediaChats = [
        ...mediaChats,
        {
            id: choicesChatId,
            session_id: '99',
            peer_kind: 'channel',
            external_chat_id: '-100999111',
            title: 'Choices',
            username: 'choices_music',
            last_synced_message_id: 50,
            synced_track_count: 5,
            history_in_progress: false,
            last_synced_at_unix: '1765110000',
        },
    ];
    await evaluate(
        `Array.from(document.querySelectorAll('main button')).find(b => b.textContent.includes('همگام‌سازی تلگرام')).click()`,
    );
    await wait(
        `document.querySelector('dialog[open] [data-source-switch-notice="${choicesChatId}"]')?.innerText.includes('اتصال قبلی در دسترس نیست')`,
    );
    assert.equal(
        await evaluate(
            `document.querySelector('dialog[open]').scrollWidth <= document.querySelector('dialog[open]').clientWidth`,
        ),
        true,
        'Source switch notice and button stay contained in 390px RTL',
    );
    await evaluate(`document.querySelector('dialog[open] [data-switch-sync-source="${choicesChatId}"]').click()`);
    await wait(`document.querySelector('dialog[open]').innerText.includes('5 قطعه به اتصال فعلی منتقل شد')`);
    assert.equal(syncRequests.at(-1).session_id, 42, 'Switch sync sends the current authorized connection ID');
    assert.equal(
        await evaluate(
            `!document.querySelector('dialog[open]').innerText.includes('اتصال اصلی «Choices» در دسترس نیست')`,
        ),
        true,
        'Old dead-end original-connection error is gone',
    );
    await wait(`!document.querySelector('dialog[open] [data-source-switch-notice="${choicesChatId}"]')`);
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] footer button')).find(b => b.textContent.trim() === 'بستن').click()`,
    );
    await wait('!document.querySelector("dialog[open]")');
    // Verify Quick Start Onboarding Guide in 390px RTL and deep-link to /music?action=sync.
    await evaluate(`window.dispatchEvent(new Event('roxifile:open-onboarding'))`);
    await wait('!!document.querySelector("[data-onboarding-dialog]")');
    assert.equal(
        await evaluate(
            '(() => { const d = document.querySelector("[data-onboarding-dialog]"); return !!d && d.scrollWidth <= d.clientWidth; })()',
        ),
        true,
        'Onboarding dialog stays horizontally contained in 390px RTL',
    );
    for (const stepId of ['telegram', 'drive', 'upload', 'music']) {
        await evaluate(`document.querySelector('[data-onboarding-step="${stepId}"]').click()`);
        await wait(
            `document.querySelector('[data-onboarding-step="${stepId}"]').getAttribute('aria-selected') === 'true'`,
        );
        if (stepId === 'upload' || stepId === 'music') {
            await wait(`!!document.querySelector('[data-onboarding-dialog] [data-tutorial-clip="${stepId}"]')`);
            assert.equal(
                await evaluate(
                    `(() => { const c = document.querySelector('[data-onboarding-dialog] [data-tutorial-clip="${stepId}"]'); return !!c && c.scrollWidth <= c.clientWidth; })()`,
                ),
                true,
                `${stepId} mini-tutorial clip stays horizontally contained in 390px RTL`,
            );
            await evaluate(
                `document.querySelector('[data-onboarding-dialog] [data-tutorial-clip="${stepId}"] [data-tutorial-scene="1"]').click()`,
            );
            await wait(
                `document.querySelector('[data-onboarding-dialog] [data-tutorial-clip="${stepId}"] [data-tutorial-scene="1"]').getAttribute('aria-pressed') === 'true'`,
            );
            await evaluate(
                `document.querySelector('[data-onboarding-dialog] [data-tutorial-clip="${stepId}"] [data-tutorial-toggle]').click()`,
            );
        }
    }
    await evaluate(
        `Array.from(document.querySelectorAll('[data-onboarding-dialog] button')).find(b => b.textContent.includes('همگام‌سازی کانال موسیقی')).click()`,
    );
    await wait(
        '!!document.querySelector("dialog[open][aria-modal=true]#telegram-sync-modal-title, dialog[open][aria-modal=true] #telegram-sync-modal-title")',
    );
    await evaluate(
        `Array.from(document.querySelectorAll('dialog[open] footer button')).find(b => b.textContent.trim() === 'بستن').click()`,
    );
    await wait('!document.querySelector("dialog[open]")');
    // Verify sidebar Help link and interactive /help docs in 390px RTL.
    await evaluate(`document.querySelector('header button[aria-haspopup=dialog]').click()`);
    await wait('!!document.querySelector("dialog[data-mobile-drawer] [data-sidebar-help]")');
    await evaluate(`document.querySelector("dialog[data-mobile-drawer] [data-sidebar-help]").click()`);
    await wait('location.pathname === "/help" && !!document.querySelector("[data-help-search]")');
    await inspectPersianFont({ cdp, evaluate }, 'main');
    assert.equal(
        await evaluate(
            'document.querySelector("[data-shell-content]").scrollWidth <= document.querySelector("[data-shell-content]").clientWidth',
        ),
        true,
        'Help page stays horizontally contained in 390px RTL',
    );
    assert.equal(
        await evaluate(
            'document.querySelectorAll("[data-help-group]").length === 3 && Array.from(document.querySelectorAll("[data-help-group]")).every(el => el.tagName !== "BUTTON" && getComputedStyle(el).pointerEvents === "none")',
        ),
        true,
        'Help group headers are distinct non-clickable headings',
    );
    for (const sec of ['mesh', 'introduction', 'howto-upload', 'howto-music', 'howto-devices', 'faq']) {
        await evaluate(`document.querySelector('[data-help-nav="${sec}"]').click()`);
        await wait(`document.querySelector('[data-help-nav="${sec}"]').getAttribute('aria-current') === 'page'`);
        if (sec === 'mesh') {
            await evaluate(`document.querySelector('[data-mesh-mode="relay"]').click()`);
            await wait(`document.querySelector('[data-mesh-mode="relay"]').getAttribute('aria-pressed') === 'true'`);
        }
    }
    await evaluate(`document.querySelector('[data-help-faq="internet-drop"]').click()`);
    await wait(`document.querySelector('[data-help-faq="internet-drop"]').getAttribute('aria-expanded') === 'true'`);
    await evaluate(`(() => {
        const input = document.querySelector('[data-help-search]');
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setter.call(input, 'آپلود');
        input.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    await wait('!!document.querySelector("[data-help-search-results]")');
    await evaluate(`history.back()`);
    const addAudioButton = `Array.from(document.querySelectorAll('main button')).find(b => b.textContent.includes('افزودن فایل صوتی'))`;
    await wait(`location.pathname === "/music" && !!${addAudioButton}`);
    console.log(
        'PASS: continuous Music channel auto-load, Upload dialog, Onboarding tutorial clips & interactive /help docs.',
    );
    files.push(file('5501', 'Studio Demo.mp3', null, false));
    await evaluate(`${addAudioButton}.click()`);
    await wait('!!document.querySelector(\'[role="dialog"] #music-reg-file-id\')');
    assert.equal(
        await evaluate(
            `(() => { const el = document.querySelector('#music-reg-file-id'); const dlg = el?.closest('[role="dialog"]'); return !!dlg && getComputedStyle(dlg).position === 'fixed'; })()`,
        ),
        true,
        'Add audio file form renders inside a fixed modal dialog',
    );
    assert.equal(
        await evaluate(
            `(() => { const d = document.querySelector('[role="dialog"]'); return !!d && d.scrollWidth <= d.clientWidth; })()`,
        ),
        true,
        'Add audio file modal stays horizontally contained in 390px RTL',
    );
    await wait('!!document.querySelector(\'[role="dialog"] [data-add-audio-file-select]\')');
    await evaluate(`document.querySelector('[role="dialog"] [data-add-audio-file-select]').click()`);
    await wait('!!document.querySelector(\'[role="option"][data-select-option-value="5501"]\')');
    await evaluate(`document.querySelector('[role="option"][data-select-option-value="5501"]').click()`);
    await wait('document.querySelector(\'[role="dialog"] #music-reg-title\').value.trim().length > 0');
    await evaluate('document.querySelector(\'[role="dialog"] button[type="submit"]\').click()');
    await wait('!document.querySelector(\'[role="dialog"]\')');
    await wait(
        'document.querySelector("[data-slot=\\"toast-region\\"]")?.innerText.includes("قطعه به کتابخانه موسیقی شما اضافه شد")',
    );
    assert.equal(registeredTracks.length, 1, 'Add audio file modal submits /media/tracks/from-file');
    assert.equal(registeredTracks[0].file_id, 5501);
    assert.equal(registeredTracks[0].title, 'Studio Demo');
    files = files.filter((f) => f.id !== '5501');
    accountAdmin = false;
    musicStreamState = 'pending';
    await wait('!!document.querySelector(\'[data-music-track="1002"] button\')');
    await evaluate(
        `document.querySelector('[data-player-slot] audio').muted=true;document.querySelector('[data-music-track="1002"] button').click()`,
        true,
    );
    const signInLink = '[data-player-slot] a[href="/account?section=connections#telegram-connection-42"]';
    await wait(`document.querySelector('${signInLink}')?.innerText.includes('تلگرام')`);
    assert.equal(musicStreamReads, 1, 'Diagnosing the failed media request must not download it again');
    assert.equal(musicStreamChecks, 1);
    await evaluate(`document.querySelector('${signInLink}').click()`);
    await wait(
        'location.pathname === "/account" && !!' +
            accountElement(tgDialog('sign-in')) +
            '?.querySelector("#tg-card-phone-42")',
    );
    assert.equal(await evaluate('!!document.querySelector("[data-account-tab=managed]")'), false);
    await input('#tg-card-phone-42', '+10000000000');
    await evaluate('document.querySelector("#tg-card-phone-42").form.requestSubmit()', true);
    await wait('!!document.querySelector("#tg-card-code-42")');
    await input('#tg-card-code-42', '12345');
    await evaluate('document.querySelector("#tg-card-code-42").form.requestSubmit()', true);
    await wait('!!document.querySelector("[data-login-recovery]")');
    assert.equal(await evaluate('!!document.querySelector("#tg-card-code-42")'), false);
    await wait('!!document.querySelector("#tg-card-phone-42")');
    assert.equal(loginCodesRequested, 1, 'an interrupted sign-in must never resend the login code automatically');
    console.log('PASS: interrupted Telegram sign-in waits and returns to the same account without resending a code.');
    await closeAccountDialog(tgDialog('sign-in'));
    await wait('document.activeElement?.id === "telegram-connection-42"');
    accountAdmin = true;
    for (const [state, expected] of [
        ['busy', 'مشغول'],
        ['migration', 'مرکز داده'],
        ['authentication', 'تنظیمات اتصال'],
    ]) {
        musicStreamState = state;
        await evaluate('document.querySelector("[data-playback-retry]").click()', true);
        await wait(
            `document.querySelector("[data-player-slot] [role=alert]")?.innerText.includes(${JSON.stringify(expected)})`,
        );
        assert.equal(await evaluate(`!!document.querySelector('${signInLink}')`), false);
    }
    assert.equal(musicStreamChecks, 4);
    console.log(
        'PASS: the player distinguishes a busy Telegram sender, DC review, authentication and pending sign-in.',
    );
    await wait(
        'document.querySelector(\'[data-telegram-warning-trigger="header"]\')?.textContent.includes("2") && !!document.querySelector(\'[data-telegram-warning-trigger="player"]\')',
    );
    await evaluate('document.querySelector(\'[data-telegram-warning-trigger="player"]\').click()', true);
    await wait(
        '!!document.querySelector("[data-warning-reconnect]") && document.querySelector("[data-warning-details-toggle]")?.getAttribute("aria-expanded") === "false" && document.querySelectorAll(\'[data-telegram-warning-popover] [data-telegram-step]\').length === 0',
    );
    await evaluate('document.querySelector("[data-warning-details-toggle]").click()', true);
    await wait(
        '!!document.querySelector(\'[data-telegram-warning-popover] [data-telegram-step="session"][data-step-status="error"]\')',
    );
    assert.equal(
        await evaluate(
            '!document.querySelector(\'[data-telegram-warning-popover] [data-telegram-step="session"]\').classList.contains("border")',
        ),
        true,
        'Telegram warning detail rows render without separate card borders',
    );
    await evaluate('document.querySelector("[data-warning-details-toggle]").click()', true);
    await wait("document.querySelectorAll('[data-telegram-warning-popover] [data-telegram-step]').length === 0");
    assert.equal(
        await evaluate('document.documentElement.scrollWidth <= window.innerWidth'),
        true,
        'Telegram warning popover stays horizontally contained in 390px RTL',
    );
    await evaluate('document.querySelector("[data-warning-reconnect]").click()', true);
    await wait(
        '!!document.querySelector("[data-warning-phone]") && document.querySelectorAll(\'[data-telegram-warning-popover] [data-telegram-step]\').length === 0',
    );
    await input('[data-warning-phone]', '+10000000042');
    await evaluate('document.querySelector("[data-warning-phone]").form.requestSubmit()', true);
    await wait('!!document.querySelector("[data-warning-code]")');
    await input('[data-warning-code]', '00000');
    await evaluate('document.querySelector("[data-warning-code]").form.requestSubmit()', true);
    await wait(
        '!!document.querySelector(\'[data-telegram-warning-popover] [role="alert"]\') && !!document.querySelector("[data-warning-code]")',
    );
    await input('[data-warning-code]', '99999');
    await evaluate('document.querySelector("[data-warning-code]").form.requestSubmit()', true);
    await wait(
        '(() => { const msg = document.querySelector(\'[data-telegram-warning-popover] [role="alert"]\')?.innerText || ""; return msg.includes("حساب تلگرام دیگری") && !msg.includes("هیچ تغییر گروهی ناقصی") && !!document.querySelector("[data-warning-phone]"); })()',
    );
    await evaluate('document.querySelector("[data-warning-phone]").form.requestSubmit()', true);
    await wait('!!document.querySelector("[data-warning-code]")');
    await input('[data-warning-code]', '54321');
    await evaluate('document.querySelector("[data-warning-code]").form.requestSubmit()', true);
    await wait(
        '!!document.querySelector("[data-warning-retry-playback]") && document.querySelector(\'[data-telegram-warning-trigger="header"]\')?.textContent.includes("1")',
    );
    await evaluate('document.querySelector("[data-warning-details-toggle]").click()', true);
    await wait(
        'document.querySelectorAll(\'[data-telegram-warning-popover] [data-telegram-step][data-step-status="done"]\').length === 4',
    );
    await evaluate('document.querySelector("[data-warning-retry-playback]").click()', true);
    await wait('!document.querySelector("[data-telegram-warning-popover]")');
    await wait('document.querySelector("[data-player-slot] audio").currentTime > 0.2');
    assert.equal(musicStreamChecks, 4, 'Successful playback needs no additional HEAD');
    console.log(
        'PASS: Telegram warning popover hides steps behind Details, reconnects inline, handles invalid code and terminal 409 account mismatch, and resumes playback.',
    );
    await evaluate('history.back()');
    await wait('location.pathname === "/music" && !!document.querySelector(\'[data-music-track="1002"] button\')');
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
    await wait(
        `document.querySelector('[data-shell-content]').getBoundingClientRect().bottom <= document.querySelector('[data-player-slot]').getBoundingClientRect().top`,
    );
    assert.ok(
        await evaluate('document.title.startsWith("▶ ") && document.title.includes("Radio Test")'),
        'Playing track updates document title dynamically',
    );
    assert.ok(
        await evaluate(
            'document.querySelector(\'link[rel="icon"]\')?.getAttribute("href")?.startsWith("data:image/svg+xml;utf8,")',
        ),
        'Playing track sets playback-aware SVG favicon',
    );
    assert.ok(
        await evaluate('!!localStorage.getItem("roxifile.media-resume.v1:7")'),
        'Playback resume snapshot is persisted for owner 7',
    );
    // Cross-tab playback notification pauses local audio.
    await evaluate(`window.dispatchEvent(new StorageEvent('storage', {
        key: 'roxifile.media-resume.v1:7',
        newValue: JSON.stringify({
            ownerKey: '7',
            trackId: '1002',
            positionSeconds: 1,
            volume: 0.7,
            repeat: 'off',
            shuffle: false,
            crossfadeSeconds: 0,
            updatedAtMs: Date.now(),
            tabId: 'other-tab-id',
            isPlaying: true,
        }),
    }))`);
    await wait('document.querySelector("[data-player-slot] audio").paused');
    // Keyboard mute shortcut & Player options (crossfade, visualizer mode & FFT persistence).
    await evaluate(`document.querySelector('[data-player-slot] button[aria-label="تنظیمات پخش"]').click()`);
    await wait('!!document.querySelector("[data-player-crossfade]")');
    await pickSelect('[data-player-crossfade]', '4');
    await evaluate(`window.dispatchEvent(new KeyboardEvent('keydown', { key: 'm', bubbles: true, cancelable: true }))`);
    await wait('document.querySelector("[data-player-mute]")?.getAttribute("aria-pressed") === "true"');
    await evaluate('document.querySelector("[data-wave-settings]").click()');
    await wait('!!document.querySelector("[data-visualizer-mode=bars]")');
    await evaluate('document.querySelector("[data-visualizer-mode=bars]").click()');
    await wait('JSON.parse(localStorage.getItem("roxifile.visualizer-prefs.v1:7") || "{}").mode === "bars"');
    await pickSelect('[data-visualizer-fft]', '512');
    await wait('JSON.parse(localStorage.getItem("roxifile.visualizer-prefs.v1:7") || "{}").fftSize === 512');
    await press('Escape');
    await wait('!document.querySelector("[data-visualizer-mode]")');
    // Return to Library and test Focus current track + keyboard 'f'.
    await evaluate(
        `Array.from(document.querySelectorAll('main nav button')).find(b => b.textContent.includes('کتابخانه')).click()`,
    );
    await wait(
        '!!document.querySelector(\'[data-music-track="1002"]\') && !!document.querySelector("[data-focus-current-track]:not([disabled])")',
    );
    await evaluate('document.querySelector("[data-focus-current-track]").click()');
    await wait('document.activeElement?.getAttribute("data-music-track") === "1002"');
    await evaluate('document.activeElement?.blur()');
    await evaluate(`window.dispatchEvent(new KeyboardEvent('keydown', { key: 'f', bubbles: true, cancelable: true }))`);
    await wait('document.activeElement?.getAttribute("data-music-track") === "1002"');
    await evaluate(`document.querySelector('[data-music-actions="1002"]').click()`);
    await wait(`!!document.querySelector('[data-music-add-to="1002"]')`);
    await evaluate(`document.querySelector('[data-music-add-to="1002"]').click()`);
    await wait(`!!document.querySelector('[data-playlist-choice="1101"]')`);
    await evaluate(`document.querySelector('[data-playlist-choice="1101"]').click()`);
    await wait('!!document.querySelector("[data-playlist-save]:not([disabled])")');
    await evaluate('document.querySelector("[data-playlist-save]").click()');
    await wait('!document.querySelector("[data-playlist-picker]")');
    assert.deepEqual(playlistEdits, [{ op: 'add', track_ids: [1002] }]);
    // TrackManageModal: rate 5 stars and assign a tag.
    await evaluate(`document.querySelector('[data-music-actions="1002"]').click()`);
    await wait(`!!document.querySelector('[data-track-manage="1002"]')`);
    await evaluate('document.querySelector("[data-track-manage=\\"1002\\"]").click()');
    await wait('!!document.querySelector(\'[role="dialog"] [data-track-rating="5"]\')');
    await evaluate('document.querySelector(\'[role="dialog"] [data-track-rating="5"]\').click()');
    await wait(
        'document.querySelector(\'[role="dialog"] [data-track-rating="5"]\').getAttribute("aria-pressed") === "true"',
    );
    if (tags.length > 0) {
        await wait('!!document.querySelector(\'[role="dialog"] [data-track-tag]\')');
        await evaluate('document.querySelector(\'[role="dialog"] [data-track-tag]\').click()');
        await wait(
            'document.querySelector(\'[role="dialog"] [data-track-tag]\').getAttribute("aria-pressed") === "true"',
        );
    }
    await evaluate(
        `Array.from(document.querySelectorAll('[role="dialog"] button')).find(b => b.textContent.trim() === 'بستن').click()`,
    );
    await wait('!document.querySelector(\'[role="dialog"]\')');
    await wait('document.querySelector(\'[data-music-track="1002"]\').innerText.includes("5")');
    // Multi-facet Filters panel (min rating = 5 keeps rated track, hides unrated).
    await evaluate('document.querySelector("[data-music-filters-toggle]").click()');
    await wait('!!document.querySelector("[data-music-filter-rating]")');
    await pickSelect('[data-music-filter-rating]', '5');
    await evaluate('document.querySelector("[data-apply-filters]").click()');
    await wait('!document.querySelector("[data-music-filter-rating]")');
    await wait(
        '!!document.querySelector(\'[data-music-track="1002"]\') && !document.querySelector(\'[data-music-track="1001"]\')',
    );
    assert.equal(
        await evaluate('document.documentElement.scrollWidth <= window.innerWidth'),
        true,
        'Music filters stay contained in 390px RTL',
    );
    // Recently played & full Stats dashboard.
    await evaluate(
        `Array.from(document.querySelectorAll('main nav button')).find(b => b.textContent.includes('اخیر')).click()`,
    );
    await wait('location.search.includes("view=recent") && document.body.innerText.includes("تکمیل‌شده")');
    await evaluate(
        `Array.from(document.querySelectorAll('main nav button')).find(b => b.textContent.includes('آمار')).click()`,
    );
    await wait(
        'location.search.includes("view=stats") && document.body.innerText.includes("پرپخش‌ترین قطعات") && document.body.innerText.includes("پخش‌های مشترک")',
    );
    assert.equal(
        await evaluate('document.documentElement.scrollWidth <= window.innerWidth'),
        true,
        'Music stats dashboard stays contained in 390px RTL',
    );
    await evaluate(`document.querySelector('[data-player-slot] button[aria-label="تنظیمات پخش"]').click()`);
    await wait('!!document.querySelector("[data-visualizer-mode]")');
    // Stop and close player; confirm title & favicon restore and resume snapshot clears.
    await evaluate(
        `Array.from(document.querySelectorAll('[data-player-slot] button')).find(b => b.textContent.includes('توقف و بستن')).click()`,
    );
    await wait('!localStorage.getItem("roxifile.media-resume.v1:7")');
    await wait('!document.title.startsWith("▶ ") && !document.title.startsWith("❚❚ ")');
    assert.equal(
        await evaluate(
            '!document.querySelector(\'link[rel="icon"]\')?.getAttribute("href")?.startsWith("data:image/svg+xml")',
        ),
        true,
        'Stopping playback restores original favicon',
    );
    assert.deepEqual(runtimeErrors, []);
    console.log(
        'PASS: production Music player (resume, cross-tab pause, crossfade, mute/focus shortcuts, MediaSession title/favicon, visualizer modes/FFT, rating/tags, filters, recent & stats) and 390px RTL containment.',
    );
    // Package 2 Offline Music E2E: save track offline -> /music?view=offline -> emulate offline -> play local blob -> 390px RTL containment -> remove.
    await cdp('Page.navigate', { url: base + '/music' });
    await wait('location.pathname === "/music" && !!document.querySelector("[data-music-actions=\\"1001\\"]")');
    await evaluate('document.querySelector("[data-music-actions=\\"1001\\"]").click()');
    await wait('!!document.querySelector("[data-track-save-offline=\\"1001\\"]")');
    await evaluate('document.querySelector("[data-track-save-offline=\\"1001\\"]").click()');
    await wait('!!document.querySelector("[data-music-track=\\"1001\\"] [data-track-offline=\\"true\\"]")');
    await evaluate(
        'Array.from(document.querySelectorAll("main nav button")).find(b => b.textContent.includes("آفلاین")).click()',
    );
    await wait('location.search.includes("view=offline") && !!document.querySelector("[data-music-track=\\"1001\\"]")');
    await cdp('Network.emulateNetworkConditions', {
        offline: true,
        latency: 0,
        downloadThroughput: 0,
        uploadThroughput: 0,
    });
    await wait('navigator.onLine === false');
    await evaluate(
        'const a = document.querySelector("[data-player-slot] audio"); if (a) a.muted = true; document.querySelector("[data-music-track=\\"1001\\"] button").click();',
        true,
    );
    await wait('!!document.querySelector("[data-playing-offline=\\"true\\"]")');
    await wait('(document.querySelector("[data-player-slot] audio")?.currentTime ?? 0) > 0.05');
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    await evaluate(`document.querySelector('[data-player-slot] button[aria-label="تنظیمات پخش"]').click()`);
    await wait('!!document.querySelector("[data-visualizer-mode]")');
    await evaluate(
        `Array.from(document.querySelectorAll('[data-player-slot] button')).find(b => b.textContent.includes('توقف و بستن')).click()`,
    );
    await cdp('Network.emulateNetworkConditions', {
        offline: false,
        latency: 0,
        downloadThroughput: -1,
        uploadThroughput: -1,
    });
    await wait('navigator.onLine === true');
    await evaluate('document.querySelector("[data-music-actions=\\"1001\\"]").click()');
    await wait('!!document.querySelector("[data-track-remove-offline=\\"1001\\"]")');
    await evaluate('document.querySelector("[data-track-remove-offline=\\"1001\\"]").click()');
    await wait('!document.querySelector("[data-music-track=\\"1001\\"]")');
    console.log('PASS: Package 2 Offline Music (save, offline playback badge/audio, 390px RTL, remove).');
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
    // Package 2 Offline Gallery E2E: save Pixel.png offline -> /gallery?view=offline -> emulate offline -> viewer blob img -> remove.
    await evaluate('document.querySelector("[data-gallery-offline-btn=\\"13\\"]").click()');
    await wait('!!document.querySelector("[data-gallery-item=\\"13\\"] [data-gallery-offline=\\"true\\"]")');
    await evaluate(
        'Array.from(document.querySelectorAll("main nav button")).find(b => b.textContent.includes("آفلاین")).click()',
    );
    await wait('location.search.includes("view=offline") && !!document.querySelector("[data-gallery-item=\\"13\\"]")');
    await cdp('Network.emulateNetworkConditions', {
        offline: true,
        latency: 0,
        downloadThroughput: 0,
        uploadThroughput: 0,
    });
    await wait('navigator.onLine === false');
    await evaluate('document.querySelector("[data-gallery-item=\\"13\\"] button").click()');
    await wait(
        '!!document.querySelector("[data-gallery-viewer-offline-badge=\\"true\\"]") && document.querySelector("[role=dialog] img")?.src.startsWith("blob:") && document.querySelector("[role=dialog] img")?.naturalWidth === 1',
    );
    await evaluate(`document.querySelector('[role="dialog"] button[aria-label="بستن نمایشگر"]').click()`);
    await wait('!document.querySelector("[role=dialog]")');
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    await cdp('Network.emulateNetworkConditions', {
        offline: false,
        latency: 0,
        downloadThroughput: -1,
        uploadThroughput: -1,
    });
    await wait('navigator.onLine === true');
    await evaluate('document.querySelector("[data-gallery-offline-btn=\\"13\\"]").click()');
    await wait('!document.querySelector("[data-gallery-item=\\"13\\"]")');
    console.log('PASS: Package 2 Offline Gallery (save, offline viewer blob/badge, 390px RTL, remove).');
    // Priority 2.3 Persistent Gallery Albums, Timeline Date Groups & EXIF extraction E2E (390px FA RTL).
    await cdp('Page.navigate', { url: base + '/gallery' });
    await wait('location.pathname === "/gallery" && !!document.querySelector("[data-gallery-date-group]")');
    await evaluate('document.querySelector(\'[data-gallery-item="13"] button\').click()');
    await wait('!!document.querySelector("[role=dialog]")');
    await evaluate('document.querySelector(\'[role="dialog"] button[aria-label="نمایش مشخصات"]\').click()');
    await wait('!!document.querySelector("[data-gallery-extract-exif]")');
    await evaluate('document.querySelector("[data-gallery-extract-exif]").click()');
    await wait('document.querySelector("[data-gallery-metadata-panel]")?.innerText.includes("Canon EOS R6")');
    const exifText = await evaluate('document.querySelector("[data-gallery-metadata-panel]").innerText');
    assert.ok(exifText.includes('4000 × 3000'), 'Extracted dimensions must render');
    assert.ok(exifText.includes('f/2.8'), 'Extracted exposure must render');
    await evaluate('document.querySelector(\'[role="dialog"] button[aria-label="بستن نمایشگر"]\').click()');
    await wait('!document.querySelector("[role=dialog]")');
    await evaluate('document.querySelector("[data-gallery-tab=\\"albums\\"]").click()');
    await wait('location.search.includes("view=albums") && !!document.querySelector("[data-gallery-new-album-btn]")');
    await evaluate('document.querySelector("[data-gallery-new-album-btn]").click()');
    await wait('!!document.querySelector("[data-gallery-album-form]")');
    await evaluate(
        `(() => {
            const el = document.querySelector('#new-album-name');
            const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
            setter.call(el, 'سفر شمال');
            el.dispatchEvent(new Event('input', { bubbles: true }));
            document.querySelector('[data-gallery-album-form] button[type="submit"]').click();
        })()`,
    );
    await wait('!!document.querySelector("[data-gallery-album-card=\\"1\\"]")');
    await evaluate(
        'Array.from(document.querySelectorAll("main nav button")).find(b => b.textContent.includes("همه رسانه‌ها")).click()',
    );
    await wait(
        'location.pathname === "/gallery" && !location.search && !!document.querySelector("[data-gallery-select=\\"13\\"]")',
    );
    await evaluate('document.querySelector("[data-gallery-select=\\"13\\"]").click()');
    await wait('!!document.querySelector("[data-gallery-selection-bar]")');
    await evaluate('document.querySelector("[data-gallery-add-to-album-btn]").click()');
    await wait('!document.querySelector("[data-gallery-selection-bar]")');
    await evaluate('document.querySelector("[data-gallery-tab=\\"albums\\"]").click()');
    await wait('!!document.querySelector("[data-gallery-album-card=\\"1\\"]")');
    await evaluate('document.querySelector("[data-gallery-album-card=\\"1\\"]").click()');
    await wait('location.search.includes("album=1") && !!document.querySelector("[data-gallery-item=\\"13\\"]")');
    await evaluate('document.querySelector("[data-album-cover-btn=\\"13\\"]").click()');
    await wait('document.querySelector("[data-album-cover-btn=\\"13\\"]")?.disabled === true');
    await evaluate('document.querySelector("[data-album-remove-btn=\\"13\\"]").click()');
    await wait('!document.querySelector("[data-gallery-item=\\"13\\"]")');
    await evaluate('document.querySelector("[data-gallery-album-delete-btn]").click()');
    await wait('!!document.querySelector("[data-gallery-album-delete-confirm-btn]")');
    await evaluate('document.querySelector("[data-gallery-album-delete-confirm-btn]").click()');
    await wait(
        'location.search.includes("view=albums") && !document.querySelector("[data-gallery-album-card=\\"1\\"]")',
    );
    await cdp('Page.navigate', { url: base + '/gallery' });
    await wait('location.pathname === "/gallery" && !!document.querySelector("[data-gallery-item=\\"13\\"]")');
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    assert.deepEqual(runtimeErrors, []);
    console.log('PASS: Priority 2.3 Gallery Albums, Timeline date groups, and EXIF extraction (390px FA RTL).');
    const savedFiles = files.slice();
    files.length = 0;
    for (let i = 0; i < 150; i++) {
        const fid = String(90000 + i);
        const fname = 'Large-' + String(i).padStart(3, '0') + '.bin';
        files.push(file(fid, fname, null, false));
    }
    await cdp('Page.navigate', { url: base + '/files' });
    await wait('location.pathname === "/files" && !!document.querySelector("[data-testid=pagination-caret]")');
    await evaluate('document.querySelector("[data-testid=pagination-caret]").click()');
    await wait('!!document.querySelector("[data-testid=page-size-select]")');
    const rootScrollOverflow = await evaluate('document.documentElement.scrollHeight - window.innerHeight');
    assert.ok(
        rootScrollOverflow <= 1,
        'Tall paginated page must not create outer document vertical scroll: ' + rootScrollOverflow,
    );
    await pickSelect('[data-testid="page-size-select"]', '200');
    await wait('document.querySelector("[data-virtualized=true]") !== null');
    const virtualizedDomRows = await evaluate('document.querySelectorAll("tr[data-entry]").length');
    assert.ok(
        virtualizedDomRows >= 5 && virtualizedDomRows < 80,
        'virtualized table bounds DOM rows: ' + virtualizedDomRows,
    );
    await pickSelect('[data-testid="page-size-select"]', '25');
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
    await cdp('Page.navigate', { url: base + '/account?section=vault' });
    await wait(
        '!!document.querySelector(\'[data-vault-card="connection:5"]\') && !!document.querySelector(\'[data-vault-card="managed_drive:5"]\')',
    );
    assert.ok(
        (await evaluate('document.body.innerText')).includes('اطلاعیهٔ شفافیت تلگرام'),
        'Vault section must show plaintext Telegram disclosure in Persian',
    );
    const managedCard = `document.querySelector('[data-vault-card="managed_drive:5"]')`;
    assert.ok(
        (await evaluate(managedCard + '.innerText')).includes('درایو سریع مدیریت‌شده'),
        'Managed drive vault card must show scope badge',
    );
    await input('#vault-create-managed_drive\\:5', 'managed-vault-pass-1');
    await evaluate(`${managedCard}.querySelector('button[type="submit"]').click()`);
    await wait(`!!document.querySelector('[data-vault-workbench="managed_drive:5"]')`);
    await evaluate(
        `Array.from(${managedCard}.querySelectorAll('button')).find(b => b.textContent.includes('قفل کردن')).click()`,
    );
    await wait('!!document.querySelector("#vault-unlock-managed_drive\\\\:5")');
    await input('#vault-unlock-managed_drive\\:5', 'managed-vault-pass-1');
    await evaluate(`${managedCard}.querySelector('button[type="submit"]').click()`);
    await wait(`!!document.querySelector('[data-vault-workbench="managed_drive:5"]')`);
    await evaluate(
        `Array.from(${managedCard}.querySelectorAll('button')).find(b => b.textContent.includes('تغییر رمز')).click()`,
    );
    await wait('!!document.querySelector("#vault-current-managed_drive\\\\:5")');
    await input('#vault-current-managed_drive\\:5', 'managed-vault-pass-1');
    await input('#vault-new-managed_drive\\:5', 'managed-vault-pass-2');
    await evaluate(`${managedCard}.querySelector('button[type="submit"]').click()`);
    await wait('!document.querySelector("#vault-current-managed_drive\\\\:5")');
    assert.equal(managedVaultPuts, 1, 'managed vault password rotation should persist updated envelope');
    assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true);
    console.log(
        'PASS: Private Vault managed_drive separation, create/unlock/lock/rotate flow, .roxif workbench, and plaintext disclosure.',
    );
    // Priority 2.1 E2E: Encrypted .roxif preview/decrypt, local Vault-only Search, and Encrypted Grants UI (EN + 390px FA RTL).
    const e2eVaultEnvelope = vaultsFixture.find(
        (v) => v.scope === 'managed_drive' && v.connection_id === '5',
    )?.envelope;
    assert.ok(e2eVaultEnvelope, 'expected managed_drive:5 vault envelope created above');
    const sealedInfo = await evaluate(`(async () => {
        const env = ${JSON.stringify(e2eVaultEnvelope)};
        const fromB64 = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
        const toB64 = (u8) => btoa(String.fromCharCode(...u8));
        const toHex = (ab) => Array.from(new Uint8Array(ab), (b) => b.toString(16).padStart(2, '0')).join('');
        const enc = new TextEncoder();
        const salt = fromB64(env.salt);
        const passKey = await crypto.subtle.importKey('raw', enc.encode('managed-vault-pass-2'), 'PBKDF2', false, ['deriveKey']);
        const wrapKey = await crypto.subtle.deriveKey(
            { name: 'PBKDF2', salt, iterations: 600000, hash: 'SHA-256' },
            passKey,
            { name: 'AES-GCM', length: 256 },
            false,
            ['unwrapKey'],
        );
        const ctxLabel = 'roxifile:managed-vault:1:7:5';
        const vaultKey = await crypto.subtle.unwrapKey(
            'raw',
            fromB64(env.password.ciphertext),
            wrapKey,
            { name: 'AES-GCM', iv: fromB64(env.password.iv), additionalData: enc.encode(ctxLabel + ':password'), tagLength: 128 },
            { name: 'HKDF', hash: 'SHA-256' },
            false,
            ['deriveKey'],
        );
        const plain = enc.encode('Confidential Vault Preview!');
        const header = new Uint8Array(64);
        header.set(enc.encode('ROXIF001'), 0);
        crypto.getRandomValues(header.subarray(8, 40));
        const view = new DataView(header.buffer);
        view.setBigUint64(40, BigInt(plain.byteLength));
        view.setBigUint64(48, 5n);
        view.setUint32(56, 1048576);
        view.setUint32(60, 0);
        const info = enc.encode(ctxLabel + ':contents:1');
        const fileKey = await crypto.subtle.deriveKey(
            { name: 'HKDF', hash: 'SHA-256', salt: header.subarray(8, 40), info },
            vaultKey,
            { name: 'AES-GCM', length: 256 },
            false,
            ['encrypt'],
        );
        const iv = new Uint8Array(12);
        const aad = new Uint8Array(68);
        aad.set(header, 0);
        const sealedChunk = new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: aad, tagLength: 128 }, fileKey, plain));
        const cipher = new Uint8Array(64 + sealedChunk.byteLength);
        cipher.set(header, 0);
        cipher.set(sealedChunk, 64);
        const identity = toHex(await crypto.subtle.digest('SHA-256', cipher));
        const metaSalt = crypto.getRandomValues(new Uint8Array(32));
        const metaIv = crypto.getRandomValues(new Uint8Array(12));
        const metaLabel = ctxLabel + ':metadata:1:' + identity;
        const metaKey = await crypto.subtle.deriveKey(
            { name: 'HKDF', hash: 'SHA-256', salt: metaSalt, info: enc.encode(metaLabel) },
            vaultKey,
            { name: 'AES-GCM', length: 256 },
            false,
            ['encrypt'],
        );
        const metaPlain = enc.encode(JSON.stringify({ name: 'board-secret-memo.txt', mime: 'text/plain', tags: ['board'], description: 'Private memo' }));
        const metaSealed = new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-GCM', iv: metaIv, additionalData: enc.encode(metaLabel), tagLength: 128 }, metaKey, metaPlain));
        return {
            cipherB64: toB64(cipher),
            headerB64: toB64(header),
            identity,
            metaEnvelope: { version: 1, salt: toB64(metaSalt), iv: toB64(metaIv), ciphertext: toB64(metaSealed) },
        };
    })()`);
    const sealedBytes = Buffer.from(sealedInfo.cipherB64, 'base64');
    files.push({
        ...file('99', 'secret-note.txt.roxif'),
        extension: 'roxif',
        mime_type: 'application/x-roxifile-encrypted',
        size_bytes: String(sealedBytes.length),
    });
    previews.set('99', { mime: 'application/x-roxifile-encrypted', bytes: sealedBytes, name: 'secret-note.txt.roxif' });
    prepared.add('99');

    const previousOfflineOwner = offlineOwner;
    offlineOwner = '7';
    await cdp('Page.navigate', { url: base + '/files' });
    await wait('!!document.querySelector(\'[data-encrypted-badge="true"]\')');
    await evaluate(
        `Array.from(document.querySelectorAll('tr[data-entry]')).find(r => r.innerText.includes('secret-note.txt.roxif')).querySelector('button[aria-label^="عملیات "]').click()`,
    );
    await wait('!!document.querySelector("[role=menu]")');
    await evaluate(
        `Array.from(document.querySelectorAll('[role=menu] [role=menuitem]')).find(m => m.textContent.includes('پیش‌نمایش')).click()`,
    );
    await wait('!!document.querySelector("[data-preview-vault-unlock]")');
    await evaluate(`(() => {
        const form = document.querySelector('[data-preview-vault-unlock]');
        const input = form.querySelector('input[type="password"]');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, 'managed-vault-pass-2');
        input.dispatchEvent(new Event('input', { bubbles: true }));
        form.querySelector('button[type="submit"]').click();
    })()`);
    await wait(
        'document.body.innerText.includes("Confidential Vault Preview!") && !!document.querySelector("[data-preview-decrypted-download]")',
    );
    await evaluate('document.querySelector("dialog[open]")?.dispatchEvent(new Event("cancel", { cancelable: true }))');
    await wait('!document.querySelector("dialog[open]")');

    // Local Vault-only Search check (never sends plaintext query to /search/results).
    await cdp('Page.navigate', { url: base + '/search' });
    await wait('!!document.querySelector("[data-protected-search-toggle]")');
    await evaluate(`localStorage.setItem('roxifile.protected-index.v1.7', JSON.stringify([{
        id: 'idx-99',
        fileId: '99',
        scope: 'managed_drive',
        connectionId: 5,
        identity: ${JSON.stringify(sealedInfo.identity)},
        sizeBytes: 27,
        updatedAtUnix: 1765111400,
        envelope: ${JSON.stringify(sealedInfo.metaEnvelope)},
    }]))`);
    await cdp('Page.navigate', { url: base + '/search' });
    await wait('!!document.querySelector("[data-protected-search-toggle]")');
    await evaluate('document.querySelector("[data-protected-search-toggle]").click()');
    await wait('!!document.querySelector("[data-protected-search-panel] input[type=\\"password\\"]")');
    await evaluate(`(() => {
        const el = document.querySelector('[data-protected-search-panel] input[type="password"]');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, 'managed-vault-pass-2');
        el.dispatchEvent(new Event('input', { bubbles: true }));
        Array.from(document.querySelectorAll('[data-protected-search-panel] button')).find(b => b.textContent.includes('باز کردن')).click();
    })()`);
    await wait('!!document.querySelector("[data-protected-search-results]")');
    await evaluate('document.querySelector("[data-vault-only-toggle]").click()');
    await wait('document.querySelector("[data-vault-only-toggle]")?.getAttribute("aria-checked") === "true"');
    const beforeVaultOnlySearch = searchRequests.length;
    await evaluate(`(() => {
        const el = document.querySelector('input[type="search"]');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, 'board-secret');
        el.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    await wait(
        'document.querySelector("[data-protected-search-results]")?.innerText.includes("board-secret-memo.txt")',
    );
    await sleep(400);
    assert.equal(
        searchRequests.length,
        beforeVaultOnlySearch,
        'vault-only search must not send plaintext query to server',
    );

    // Sharing Encrypted Grants tab: create RSA-OAEP-3072 grant, revoke outgoing, consume incoming, and verify 390px FA RTL.
    await cdp('Page.navigate', { url: base + '/sharing?view=encrypted' });
    await wait(
        '!!document.querySelector("[data-encrypted-grants-panel]") && !!document.querySelector(\'[data-incoming-encrypted-grant-id="600"]\')',
    );
    await evaluate(
        `Array.from(document.querySelectorAll('[data-encrypted-grants-panel] button')).find(b => b.textContent.includes('دسترسی رمزنگاری‌شده جدید')).click()`,
    );
    await wait('!!document.querySelector("[data-encrypted-grant-form]")');
    await pickSelect('#encrypted-grant-file', '99');
    await pickSelect('#encrypted-grant-recipient', '201');
    await evaluate(`(() => {
        const pw = document.querySelector('#encrypted-grant-vault-password');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(pw, 'managed-vault-pass-2');
        pw.dispatchEvent(new Event('input', { bubbles: true }));
        document.querySelector('[data-encrypted-grant-form] button[type="submit"]').click();
    })()`);
    await wait('!!document.querySelector(\'[data-encrypted-grant-id="601"]\')');
    await evaluate(`document.querySelector('[data-encrypted-grant-id="601"] button').click()`);
    await wait('document.querySelector(\'[data-encrypted-grant-id="601"]\')?.innerText?.includes("تأیید لغو")');
    await evaluate(
        `Array.from(document.querySelectorAll('[data-encrypted-grant-id="601"] button')).find(b => b.textContent.includes('تأیید لغو')).click()`,
    );
    await wait('document.querySelector(\'[data-encrypted-grant-id="601"]\')?.innerText?.includes("لغوشده")');
    await evaluate(
        `Array.from(document.querySelectorAll('[data-incoming-encrypted-grant-id="600"] button')).find(b => b.textContent.includes('مصرف و چرخش کد')).click()`,
    );
    await wait('document.querySelector(\'[data-incoming-encrypted-grant-id="600"]\')?.innerText?.includes("1")');
    assert.equal(encryptedGrantConsumeCount, 1);
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });
    await sleep(100);
    assert.equal(
        await evaluate('document.documentElement.scrollWidth <= window.innerWidth'),
        true,
        'Encrypted Grants panel overflowed 390px FA RTL',
    );
    await cdp('Emulation.clearDeviceMetricsOverride');
    // Clean up temporary .roxif file fixture so downstream UX audit sees the original baseline.
    offlineOwner = previousOfflineOwner;
    files = files.filter((f) => f.id !== '99');
    previews.delete('99');
    prepared.delete('99');
    await evaluate(`localStorage.removeItem('roxifile.protected-index.v1.7')`);
    console.log(
        'PASS: Priority 2.1 E2EE FilePreview decryption, local Vault-only Search, and Encrypted Grants UI (390px FA RTL).',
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
