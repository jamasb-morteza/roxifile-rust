import { useState } from 'react';
import { Folder, Users, Shield, Clock, UserPlus } from 'lucide-react';
import { Button } from '../ui/button';
import { Input } from '../ui/input';
import { Badge } from '../ui/badge';
import { assignableRoles, canManageMember, permits, type Workspace, type Role } from './sharing-state';
type Locale = 'en' | 'fa';
type Change =
    | { kind: 'role'; id: string; role: Exclude<Role, 'owner'> }
    | { kind: 'remove' | 'revoke'; id: string }
    | { kind: 'invite'; email: string; role: Exclude<Role, 'owner'> };
const names: Record<Role, readonly [string, string]> = {
    viewer: ['Viewer', 'بیننده'],
    downloader: ['Downloader', 'دانلودکننده'],
    uploader: ['Uploader', 'ارسال‌کننده'],
    editor: ['Editor', 'ویرایشگر'],
    manager: ['Manager', 'مدیر'],
    owner: ['Owner', 'مالک'],
};
export default function WorkspacePanel({
    workspaces,
    workspaceId,
    locale,
    onOpen,
    onChange,
    now,
}: {
    workspaces: readonly Workspace[];
    workspaceId?: string;
    locale: Locale;
    onOpen: (id: string) => void;
    onChange?: (workspace: string, change: Change) => Promise<void>;
    now: number;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const roleLabel = (r: Role) => t(...names[r]);
    const workspace = workspaces.find((w) => w.id === workspaceId);
    const [tab, setTab] = useState<'files' | 'members' | 'activity'>('files');
    const [invite, setInvite] = useState(false);
    const [email, setEmail] = useState('');
    const [role, setRole] = useState<Exclude<Role, 'owner'>>('viewer');
    const [confirm, setConfirm] = useState<{ change: Change; label: string } | null>(null);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState(false);
    const [notice, setNotice] = useState(false);
    const field =
        'h-9 max-w-full rounded-md border border-input bg-background px-2 text-sm focus-visible:outline-2 focus-visible:outline-ring';
    const options = workspace ? assignableRoles(workspace.role) : [];
    const editable = !!onChange && options.length > 0;
    async function apply(change: Change) {
        if (!workspace || !onChange || busy) return;
        setBusy(true);
        setError(false);
        setNotice(false);
        try {
            await onChange(workspace.id, change);
            setConfirm(null);
            setInvite(false);
            setEmail('');
            setRole('viewer');
            setNotice(true);
        } catch {
            setError(true);
        } finally {
            setBusy(false);
        }
    }
    return (
        <main data-workspace-panel className="mx-auto max-w-screen-lg space-y-4 p-3 sm:p-6">
            {!workspace ? (
                <>
                    <header>
                        <h1 className="text-xl font-semibold">{t('Shared workspaces', 'فضاهای کاری مشترک')}</h1>
                        <p className="text-sm text-muted-foreground">
                            {t('Access files and collaborate with your team.', 'دسترسی به فایل‌ها و همکاری با تیم.')}
                        </p>
                    </header>
                    {workspaces.length ? (
                        <div className="divide-y rounded-lg border">
                            {workspaces.map((w) => (
                                <button
                                    key={w.id}
                                    className="flex w-full min-w-0 items-center gap-3 p-3 text-start hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
                                    onClick={() => onOpen(w.id)}
                                    data-workspace-id={w.id}
                                >
                                    <span className="rounded-md bg-muted p-2">
                                        <Users className="size-5" />
                                    </span>
                                    <span className="min-w-0 flex-1">
                                        <span className="block wrap-anywhere font-medium text-sm">{w.name}</span>
                                        <span className="block wrap-anywhere text-xs text-muted-foreground">
                                            {w.description}
                                        </span>
                                    </span>
                                    <Badge variant="outline">{roleLabel(w.role)}</Badge>
                                </button>
                            ))}
                        </div>
                    ) : (
                        <p className="rounded-md border p-6 text-sm text-muted-foreground">
                            {t('No workspaces', 'فضای کاری وجود ندارد')}
                        </p>
                    )}
                </>
            ) : (
                <>
                    <header className="flex flex-wrap items-center justify-between gap-2">
                        <div className="min-w-0">
                            <h1 className="text-xl font-semibold wrap-anywhere">{workspace.name}</h1>
                            <p className="text-sm text-muted-foreground wrap-anywhere">{workspace.description}</p>
                        </div>
                        <Badge variant="outline">
                            <Shield />
                            {roleLabel(workspace.role)}
                        </Badge>
                    </header>
                    <nav
                        aria-label={t('Workspace sections', 'بخش‌های فضای کاری')}
                        className="flex flex-wrap gap-1 border-b pb-2"
                    >
                        {(
                            [
                                ['files', t('Files', 'فایل‌ها'), Folder],
                                ['members', t('Members', 'اعضا'), Users],
                                ['activity', t('Activity', 'فعالیت‌ها'), Clock],
                            ] as const
                        ).map(([id, label, Icon]) => (
                            <Button
                                key={id}
                                size="sm"
                                variant={tab === id ? 'secondary' : 'ghost'}
                                aria-pressed={tab === id}
                                disabled={busy}
                                onClick={() => {
                                    setTab(id);
                                    setConfirm(null);
                                    setInvite(false);
                                    setNotice(false);
                                    setError(false);
                                }}
                            >
                                <Icon />
                                {label}
                            </Button>
                        ))}
                    </nav>
                    {notice && (
                        <p role="status" className="text-sm">
                            {t('Changes saved', 'تغییرات ذخیره شد')}
                        </p>
                    )}
                    {error && (
                        <p role="alert" className="text-sm text-danger-text">
                            {t('Action failed. Try again.', 'عملیات ناموفق بود؛ دوباره تلاش کنید.')}
                        </p>
                    )}
                    {tab === 'files' && (
                        <div className="space-y-2">
                            <p className="text-sm text-muted-foreground">
                                {t(
                                    'Effective access can be lower than your workspace role.',
                                    'دسترسی مؤثر ممکن است کمتر از نقش فضای کاری باشد.',
                                )}
                            </p>
                            <div className="divide-y rounded-md border">
                                {workspace.files.map((file) => (
                                    <div key={file.id} className="flex flex-wrap items-center gap-2 p-3 text-sm">
                                        <Folder className="size-4 shrink-0 text-muted-foreground" />
                                        <span className="min-w-0 flex-1 wrap-anywhere">{file.name}</span>
                                        <Badge variant="outline">{roleLabel(file.role)}</Badge>
                                    </div>
                                ))}
                            </div>
                        </div>
                    )}
                    {tab === 'activity' && (
                        <div className="divide-y rounded-md border">
                            {workspace.activity.length ? (
                                workspace.activity.map((a) => (
                                    <div key={a.id} className="p-3 text-sm">
                                        <p>{a.label}</p>
                                        <p className="text-xs text-muted-foreground">
                                            <bdi>{a.at}</bdi>
                                        </p>
                                    </div>
                                ))
                            ) : (
                                <p className="p-3 text-sm text-muted-foreground">
                                    {t('No activity', 'فعالیتی وجود ندارد')}
                                </p>
                            )}
                        </div>
                    )}
                    {tab === 'members' && (
                        <>
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <h2 className="font-medium text-sm">
                                    {workspace.members.length} {t('members', 'عضو')}
                                </h2>
                                {editable && (
                                    <Button
                                        size="sm"
                                        disabled={busy || invite || !!confirm}
                                        onClick={() => setInvite(true)}
                                    >
                                        <UserPlus />
                                        {t('Invite member', 'دعوت عضو')}
                                    </Button>
                                )}
                            </div>
                            {invite && (
                                <section
                                    aria-label={t('Invitation', 'دعوت‌نامه')}
                                    className="space-y-3 rounded-md border p-3"
                                >
                                    <label className="block space-y-1 text-sm">
                                        {t('Verified account email', 'ایمیل حساب تأییدشده')}
                                        <Input
                                            type="email"
                                            dir="ltr"
                                            value={email}
                                            onChange={(e) => setEmail(e.target.value)}
                                            maxLength={255}
                                            disabled={busy}
                                        />
                                    </label>
                                    <label className="block space-y-1 text-sm">
                                        {t('Role', 'نقش')}
                                        <select
                                            className={field + ' w-full'}
                                            value={role}
                                            onChange={(e) => setRole(e.target.value as typeof role)}
                                            disabled={busy}
                                        >
                                            {options.map((r) => (
                                                <option key={r} value={r}>
                                                    {roleLabel(r)}
                                                </option>
                                            ))}
                                        </select>
                                    </label>
                                    <p className="text-xs text-muted-foreground">
                                        {t(
                                            'The recipient must accept the invitation before joining.',
                                            'گیرنده برای عضویت باید دعوت‌نامه را بپذیرد.',
                                        )}
                                    </p>
                                    <div className="flex gap-2">
                                        <Button
                                            size="sm"
                                            disabled={busy || !/^\S+@\S+\.\S+$/.test(email.trim())}
                                            onClick={() => void apply({ kind: 'invite', email: email.trim(), role })}
                                        >
                                            {t('Send invitation', 'ارسال دعوت‌نامه')}
                                        </Button>
                                        <Button
                                            size="sm"
                                            variant="outline"
                                            disabled={busy}
                                            onClick={() => {
                                                setInvite(false);
                                                setEmail('');
                                            }}
                                        >
                                            {t('Cancel', 'انصراف')}
                                        </Button>
                                    </div>
                                </section>
                            )}
                            {confirm && (
                                <section
                                    aria-label={t('Confirm member change', 'تأیید تغییر عضو')}
                                    className="space-y-2 rounded-md border p-3 text-sm"
                                >
                                    <p>{confirm.label}</p>
                                    <div className="flex gap-2">
                                        <Button
                                            size="sm"
                                            disabled={busy}
                                            variant={confirm.change.kind === 'role' ? 'default' : 'destructive'}
                                            onClick={() => void apply(confirm.change)}
                                        >
                                            {t('Confirm', 'تأیید')}
                                        </Button>
                                        <Button
                                            size="sm"
                                            variant="outline"
                                            disabled={busy}
                                            onClick={() => setConfirm(null)}
                                        >
                                            {t('Cancel', 'انصراف')}
                                        </Button>
                                    </div>
                                </section>
                            )}
                            <div className="divide-y rounded-md border">
                                {workspace.members.map((m) => (
                                    <article
                                        key={m.id}
                                        data-member-id={m.id}
                                        className="flex flex-wrap items-center gap-2 p-3"
                                    >
                                        <div className="min-w-0 flex-1">
                                            <h3 className="text-sm font-medium wrap-anywhere">
                                                {m.name}
                                                {m.id === workspace.actorId ? ' · ' + t('You', 'شما') : ''}
                                            </h3>
                                            {permits(workspace.role, 'manager') && m.email && (
                                                <p className="text-xs text-muted-foreground wrap-anywhere">{m.email}</p>
                                            )}
                                        </div>
                                        {editable && canManageMember(workspace, m) ? (
                                            <>
                                                <select
                                                    aria-label={t('Role for ', 'نقش ') + m.name}
                                                    className={field}
                                                    value={m.role}
                                                    disabled={busy || !!confirm || invite}
                                                    onChange={(e) => {
                                                        const next = e.target.value as Exclude<Role, 'owner'>;
                                                        if (options.includes(next))
                                                            setConfirm({
                                                                change: { kind: 'role', id: m.id, role: next },
                                                                label:
                                                                    t('Change role for ', 'تغییر نقش ') +
                                                                    m.name +
                                                                    ' → ' +
                                                                    roleLabel(next),
                                                            });
                                                    }}
                                                >
                                                    {options.map((r) => (
                                                        <option key={r} value={r}>
                                                            {roleLabel(r)}
                                                        </option>
                                                    ))}
                                                </select>
                                                <Button
                                                    size="sm"
                                                    variant="outline"
                                                    disabled={busy || !!confirm || invite}
                                                    onClick={() =>
                                                        setConfirm({
                                                            change: { kind: 'remove', id: m.id },
                                                            label:
                                                                t('Remove access for ', 'حذف دسترسی ') + m.name + '?',
                                                        })
                                                    }
                                                >
                                                    {t('Remove', 'حذف')}
                                                </Button>
                                            </>
                                        ) : (
                                            <Badge variant="outline">{roleLabel(m.role)}</Badge>
                                        )}
                                    </article>
                                ))}
                            </div>
                            {editable && (
                                <section className="space-y-2">
                                    <h2 className="text-sm font-medium">{t('Invitations', 'دعوت‌نامه‌ها')}</h2>
                                    <div className="divide-y rounded-md border">
                                        {workspace.invitations.length ? (
                                            workspace.invitations.map((i) => {
                                                const active = i.state === 'pending' && Date.parse(i.expires) > now;
                                                return (
                                                    <article
                                                        data-invitation-id={i.id}
                                                        key={i.id}
                                                        className="flex flex-wrap items-center gap-2 p-3 text-sm"
                                                    >
                                                        <span className="min-w-0 flex-1 wrap-anywhere">
                                                            {i.email}
                                                            <span className="block text-xs text-muted-foreground">
                                                                {roleLabel(i.role)} ·{' '}
                                                                {new Intl.DateTimeFormat(locale, {
                                                                    dateStyle: 'medium',
                                                                }).format(new Date(i.expires))}
                                                            </span>
                                                        </span>
                                                        <Badge variant="outline">
                                                            {i.state === 'pending'
                                                                ? active
                                                                    ? t('Pending', 'در انتظار')
                                                                    : t('Expired', 'منقضی')
                                                                : i.state === 'revoked'
                                                                  ? t('Revoked', 'لغوشده')
                                                                  : t('Accepted', 'پذیرفته‌شده')}
                                                        </Badge>
                                                        {active && options.includes(i.role) && (
                                                            <Button
                                                                size="sm"
                                                                variant="outline"
                                                                disabled={busy || !!confirm || invite}
                                                                onClick={() =>
                                                                    setConfirm({
                                                                        change: { kind: 'revoke', id: i.id },
                                                                        label:
                                                                            t(
                                                                                'Revoke invitation for ',
                                                                                'لغو دعوت‌نامه ',
                                                                            ) +
                                                                            i.email +
                                                                            '?',
                                                                    })
                                                                }
                                                            >
                                                                {t('Revoke invitation', 'لغو دعوت')}
                                                            </Button>
                                                        )}
                                                    </article>
                                                );
                                            })
                                        ) : (
                                            <p className="p-3 text-sm text-muted-foreground">
                                                {t('No invitations', 'دعوت‌نامه‌ای وجود ندارد')}
                                            </p>
                                        )}
                                    </div>
                                </section>
                            )}
                        </>
                    )}
                </>
            )}
        </main>
    );
}
export type WorkspaceChange = Change;
