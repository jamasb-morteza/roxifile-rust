import { useState } from 'react';
import { router, usePage } from '@inertiajs/react';
import { Folder, Link2, Inbox, Upload, Users } from 'lucide-react';
import type { ShellLink } from '../../../resources/js/layouts/AppShell';
import { useLocale } from '../../../resources/js/lib/ui-preferences';
import SharingPanel, {
    type NewShare,
    type NewRequest,
    type SharingView,
    type IncomingShare,
} from '../../../resources/js/components/sharing/SharingPanel';
import WorkspacePanel, { type WorkspaceChange } from '../../../resources/js/components/sharing/WorkspacePanel';
import {
    assignableRoles,
    canManageMember,
    grantStatus,
    type Workspace,
    type Share,
    type FileRequest,
    type Resource,
} from '../../../resources/js/components/sharing/sharing-state';

const NOW = Date.parse('2026-12-06T12:00:00Z');
const resources: Resource[] = [
    { id: '9007199254740993', name: 'Project brief.pdf', encrypted: false },
    { id: '2', name: 'Design notes.txt', encrypted: false },
    { id: '3', name: 'Private archive.enc', encrypted: true },
];
const destinations = [
    { id: '10', name: 'Team submissions' },
    { id: '11', name: 'My files' },
];
const members = [
    { id: '1', name: 'Alex', email: 'alex@example.test', role: 'owner' as const },
    { id: '2', name: 'Sam', email: 'sam@example.test', role: 'manager' as const },
    { id: '3', name: 'Jo', email: 'jo@example.test', role: 'viewer' as const },
];
const sample: Workspace[] = [
    {
        id: 'team',
        name: 'Design team',
        description: 'Project files and team access',
        actorId: '1',
        role: 'owner',
        members,
        invitations: [
            {
                id: 'i-1',
                email: 'pending@example.test',
                role: 'viewer',
                expires: '2026-12-13T12:00:00Z',
                state: 'pending',
            },
        ],
        files: [{ id: '1', name: 'Project assets', role: 'owner' }],
        activity: [{ id: 'a', label: 'Workspace created', at: '2026-12-01' }],
    },
    {
        id: 'review',
        name: 'Review group',
        description: 'Limited management',
        actorId: '2',
        role: 'manager',
        members,
        invitations: [
            {
                id: 'i-2',
                email: 'manager@example.test',
                role: 'manager',
                expires: '2026-12-13T12:00:00Z',
                state: 'pending',
            },
        ],
        files: [{ id: '1', name: 'Review assets', role: 'viewer' }],
        activity: [],
    },
    {
        id: 'read',
        name: 'Reference library',
        description: 'Read-only access',
        actorId: '3',
        role: 'viewer',
        members,
        invitations: [],
        files: [{ id: '1', name: 'Reference files', role: 'viewer' }],
        activity: [],
    },
];
export function sharingNavigation(url: string, locale: 'en' | 'fa'): ShellLink[] {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const u = new URL(url, window.location.origin);
    const view = u.searchParams.get('view') ?? 'outgoing';
    return [
        { href: '/files', label: t('My files', 'فایل‌های من'), icon: Folder, active: u.pathname === '/files' },
        {
            href: '/sharing',
            label: t('Shared by me', 'اشتراک‌های من'),
            icon: Link2,
            active: u.pathname === '/sharing' && view === 'outgoing',
        },
        {
            href: '/sharing?view=incoming',
            label: t('Shared with me', 'اشتراک با من'),
            icon: Inbox,
            active: u.pathname === '/sharing' && view === 'incoming',
        },
        {
            href: '/sharing?view=requests',
            label: t('File requests', 'درخواست فایل'),
            icon: Upload,
            active: u.pathname === '/sharing' && view === 'requests',
        },
        {
            href: '/workspaces',
            label: t('Shared workspaces', 'فضاهای کاری مشترک'),
            icon: Users,
            active: u.pathname === '/workspaces',
        },
    ];
}
export function useSharingFixture() {
    const [shares, setShares] = useState<Share[]>([
        {
            id: 's1',
            resource: resources[0],
            audience: 'link',
            expires: null,
            limit: 10,
            used: 2,
            protected: false,
            revoked: false,
        },
        {
            id: 's2',
            resource: resources[1],
            audience: 'recipient',
            recipient: 'sam@example.test',
            expires: '2026-12-01T00:00:00Z',
            limit: null,
            used: 0,
            protected: true,
            revoked: false,
        },
        {
            id: 's3',
            resource: resources[1],
            audience: 'link',
            expires: null,
            limit: 1,
            used: 1,
            protected: false,
            revoked: false,
        },
    ]);
    const [requests, setRequests] = useState<FileRequest[]>([
        {
            id: 'r1',
            name: 'Project submissions',
            destination: 'Team submissions',
            expires: null,
            maxSubmissions: 20,
            submissions: 4,
            protected: false,
            revoked: false,
        },
    ]);
    const [spaces, setSpaces] = useState(sample);
    const [copied, setCopied] = useState<string[]>([]);
    const incoming: IncomingShare[] = [
        { id: 'in1', resource: resources[0], sender: 'Sam', expires: null, canDownload: true },
        { id: 'in2', resource: resources[2], sender: 'Jo', expires: null, canDownload: true },
        { id: 'in3', resource: resources[1], sender: 'Alex', expires: null, canDownload: false },
    ];
    async function createShare(d: NewShare) {
        if (d.resource.encrypted || (d.audience === 'recipient' && !d.recipient?.endsWith('@example.test')))
            throw Error('Fixture recipient');
        const { password, ...data } = d;
        setShares((old) => [
            { ...data, id: crypto.randomUUID(), used: 0, protected: !!password, revoked: false },
            ...old,
        ]);
    }
    async function createRequest(d: NewRequest) {
        const { password, ...data } = d;
        setRequests((old) => [
            {
                ...data,
                destination: destinations.find((x) => x.id === d.destination)!.name,
                id: crypto.randomUUID(),
                submissions: 0,
                protected: !!password,
                revoked: false,
            },
            ...old,
        ]);
    }
    async function revoke(kind: 'share' | 'request', id: string) {
        if (kind === 'share') setShares((old) => old.map((s) => (s.id === id ? { ...s, revoked: true } : s)));
        else setRequests((old) => old.map((s) => (s.id === id ? { ...s, revoked: true } : s)));
    }
    async function save(id: string) {
        const s = incoming.find((x) => x.id === id);
        if (
            !s ||
            !s.canDownload ||
            s.resource.encrypted ||
            grantStatus({ revoked: false, expires: s.expires, limit: null, used: 0 }, NOW) !== 'active'
        )
            throw Error('Unavailable');
        setCopied((old) => [...new Set([...old, id])]);
    }
    async function change(id: string, change: WorkspaceChange) {
        const w = spaces.find((x) => x.id === id);
        if (!w) throw Error('Unknown');
        const options = assignableRoles(w.role);
        if (change.kind === 'invite') {
            if (
                !options.includes(change.role) ||
                !change.email.endsWith('@example.test') ||
                w.members.some((m) => m.email === change.email) ||
                w.invitations.some((i) => i.email === change.email && i.state === 'pending')
            )
                throw Error('Unavailable invitation');
            setSpaces((old) =>
                old.map((x) =>
                    x.id !== id
                        ? x
                        : {
                              ...x,
                              invitations: [
                                  ...x.invitations,
                                  {
                                      id: crypto.randomUUID(),
                                      email: change.email,
                                      role: change.role,
                                      expires: new Date(NOW + 7 * 86400000).toISOString(),
                                      state: 'pending',
                                  },
                              ],
                          },
                ),
            );
        } else if (change.kind === 'revoke') {
            const i = w.invitations.find((x) => x.id === change.id);
            if (!i || !options.includes(i.role) || i.state !== 'pending') throw Error('Unavailable invitation');
            setSpaces((old) =>
                old.map((x) =>
                    x.id !== id
                        ? x
                        : {
                              ...x,
                              invitations: x.invitations.map((i) =>
                                  i.id === change.id ? { ...i, state: 'revoked' } : i,
                              ),
                          },
                ),
            );
        } else {
            const m = w.members.find((x) => x.id === change.id);
            if (!m || !canManageMember(w, m) || (change.kind === 'role' && !options.includes(change.role)))
                throw Error('Unavailable member');
            setSpaces((old) =>
                old.map((x) =>
                    x.id !== id
                        ? x
                        : {
                              ...x,
                              members:
                                  change.kind === 'remove'
                                      ? x.members.filter((m) => m.id !== change.id)
                                      : x.members.map((m) =>
                                            m.id === change.id && change.kind === 'role'
                                                ? { ...m, role: change.role }
                                                : m,
                                        ),
                          },
                ),
            );
        }
    }
    return {
        shares,
        requests,
        spaces,
        incoming: incoming.map((i) => ({ ...i, copyRequested: copied.includes(i.id) })),
        createShare,
        createRequest,
        revoke,
        save,
        change,
    };
}
export function SharingFixture({ state }: { state: ReturnType<typeof useSharingFixture> }) {
    const locale = useLocale(),
        page = usePage<{ view?: SharingView; workspaceId?: string }>();
    const workspace = page.component === 'SharingFixture/Workspaces';
    return (
        <>
            <p className="border-b bg-muted/40 px-4 py-1 text-xs text-muted-foreground">
                {locale === 'fa'
                    ? 'نمونه آزمایشی؛ دسترسی واقعی صادر نمی‌شود.'
                    : 'Design fixture — no real access is issued.'}
            </p>
            {workspace ? (
                <WorkspacePanel
                    workspaces={state.spaces}
                    workspaceId={page.props.workspaceId}
                    locale={locale}
                    now={NOW}
                    onOpen={(id) => router.visit('/workspaces?id=' + encodeURIComponent(id))}
                    onChange={state.change}
                />
            ) : (
                <SharingPanel
                    view={page.props.view ?? 'outgoing'}
                    resources={resources}
                    destinations={destinations}
                    shares={state.shares}
                    requests={state.requests}
                    incoming={state.incoming}
                    locale={locale}
                    now={NOW}
                    onCreateShare={state.createShare}
                    onCreateRequest={state.createRequest}
                    onRevoke={state.revoke}
                    onSaveIncoming={state.save}
                />
            )}
        </>
    );
}
