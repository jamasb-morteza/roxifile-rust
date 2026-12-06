import { useState } from 'react';
import { Link2, LockKeyhole, Plus, Shield, Upload, Users, X } from 'lucide-react';
import { Button } from '../ui/button';
import { Badge } from '../ui/badge';
import { Input } from '../ui/input';
import {
    grantStatus,
    parseExpiry,
    parseLimit,
    type Share,
    type Resource,
    type FileRequest,
    type GrantStatus,
} from './sharing-state';

export type SharingView = 'outgoing' | 'incoming' | 'requests';
type Locale = 'en' | 'fa';
export type NewShare = {
    resource: Resource;
    audience: Share['audience'];
    recipient?: string;
    expires: string | null;
    limit: number | null;
    password?: string;
};
export type NewRequest = {
    name: string;
    destination: string;
    expires: string | null;
    maxSubmissions: number | null;
    password?: string;
};
export type IncomingShare = {
    id: string;
    resource: Resource;
    sender: string;
    expires: string | null;
    canDownload: boolean;
    copyRequested?: boolean;
};
const field =
    'h-9 w-full min-w-0 rounded-md border border-input bg-background px-2 text-sm focus-visible:outline-2 focus-visible:outline-ring';
export function statusLabel(status: GrantStatus, locale: Locale) {
    const labels = {
        active: ['Active', 'فعال'],
        expired: ['Expired', 'منقضی'],
        exhausted: ['Limit reached', 'سقف مصرف تکمیل شده'],
        revoked: ['Revoked', 'لغوشده'],
    };
    return labels[status][locale === 'fa' ? 1 : 0];
}
function dateLabel(date: string | null, locale: Locale) {
    return date === null
        ? locale === 'fa'
            ? 'بدون انقضا'
            : 'No expiration'
        : new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(date));
}
export default function SharingPanel({
    view,
    resources,
    destinations,
    shares,
    incoming,
    requests,
    locale,
    onCreateShare,
    onCreateRequest,
    onRevoke,
    onSaveIncoming,
    now,
    status = 'ready',
    onRetry,
}: {
    view: SharingView;
    resources: readonly Resource[];
    destinations: readonly { id: string; name: string }[];
    shares: readonly Share[];
    incoming: readonly IncomingShare[];
    requests: readonly FileRequest[];
    locale: Locale;
    now: number;
    onCreateShare?: (draft: NewShare) => Promise<void>;
    onCreateRequest?: (draft: NewRequest) => Promise<void>;
    onRevoke?: (kind: 'share' | 'request', id: string) => Promise<void>;
    onSaveIncoming?: (id: string) => Promise<void>;
    status?: 'ready' | 'loading' | 'error';
    onRetry?: () => void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [create, setCreate] = useState(false);
    const [confirm, setConfirm] = useState<{ kind: 'share' | 'request' | 'save'; id: string; name: string } | null>(
        null,
    );
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState(false);
    const [notice, setNotice] = useState('');
    const [query, setQuery] = useState('');
    const title =
        view === 'outgoing'
            ? t('Shared by me', 'اشتراک‌های من')
            : view === 'incoming'
              ? t('Shared with me', 'اشتراک با من')
              : t('File requests', 'درخواست فایل');
    async function apply() {
        if (!confirm || busy) return;
        setBusy(true);
        setError(false);
        setNotice('');
        try {
            if (confirm.kind === 'save') {
                if (!onSaveIncoming) return;
                await onSaveIncoming(confirm.id);
                setNotice(t('Independent copy requested', 'درخواست کپی مستقل ثبت شد'));
            } else {
                if (!onRevoke) return;
                await onRevoke(confirm.kind, confirm.id);
                setNotice(t('Access revoked', 'دسترسی لغو شد'));
            }
            setConfirm(null);
        } catch {
            setError(true);
        } finally {
            setBusy(false);
        }
    }
    const match = (name: string) => name.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase());
    const rows =
        view === 'outgoing'
            ? shares.filter((s) => match(s.resource.name))
            : view === 'requests'
              ? requests.filter((r) => match(r.name))
              : incoming.filter((s) => match(s.resource.name));
    return (
        <main data-sharing-panel className="mx-auto max-w-screen-lg space-y-4 p-3 sm:p-6">
            <header className="flex flex-wrap items-center justify-between gap-2">
                <div>
                    <h1 className="text-xl font-semibold">{title}</h1>
                    <p className="text-sm text-muted-foreground">
                        {view === 'requests'
                            ? t('Receive uploads without exposing your files.', 'دریافت فایل بدون نمایش فایل‌های شما.')
                            : view === 'outgoing'
                              ? t('Review and revoke access you have granted.', 'مدیریت و لغو دسترسی‌های اعطاشده.')
                              : t('Files shared with your account.', 'فایل‌های به‌اشتراک‌گذاشته‌شده با حساب شما.')}
                    </p>
                </div>
                {status === 'ready' &&
                    ((view === 'outgoing' && onCreateShare) || (view === 'requests' && onCreateRequest)) && (
                        <Button size="sm" onClick={() => setCreate((v) => !v)} disabled={busy || create}>
                            <Plus />
                            {view === 'outgoing' ? t('New share', 'اشتراک جدید') : t('New request', 'درخواست جدید')}
                        </Button>
                    )}
            </header>
            {status === 'loading' ? (
                <p role="status" className="text-sm text-muted-foreground">
                    {t('Loading…', 'در حال بارگذاری…')}
                </p>
            ) : status === 'error' ? (
                <div role="alert" className="rounded-md border p-3 text-sm">
                    {t('Unable to load access records', 'بارگذاری دسترسی‌ها ناموفق بود')}
                    {onRetry && (
                        <Button size="sm" variant="outline" onClick={onRetry}>
                            {t('Retry', 'تلاش مجدد')}
                        </Button>
                    )}
                </div>
            ) : (
                <>
                    {create && (
                        <GrantForm
                            kind={view === 'requests' ? 'request' : 'share'}
                            resources={resources}
                            destinations={destinations}
                            locale={locale}
                            now={now}
                            onClose={() => setCreate(false)}
                            onCreateShare={onCreateShare}
                            onCreateRequest={onCreateRequest}
                        />
                    )}
                    <Input
                        type="search"
                        aria-label={t('Search access records', 'جست‌وجوی دسترسی‌ها')}
                        placeholder={t('Search by name…', 'جست‌وجو بر اساس نام…')}
                        value={query}
                        onChange={(e) => setQuery(e.target.value)}
                    />
                    {notice && (
                        <p role="status" className="text-sm">
                            {notice}
                        </p>
                    )}
                    {error && (
                        <p role="alert" className="text-sm text-danger-text">
                            {t('Action failed. Try again.', 'عملیات ناموفق بود؛ دوباره تلاش کنید.')}
                        </p>
                    )}
                    {confirm && (
                        <section
                            aria-label={t('Confirm action', 'تأیید عملیات')}
                            className="space-y-2 rounded-md border p-3 text-sm"
                        >
                            <p className="font-medium wrap-anywhere">{confirm.name}</p>
                            <p>
                                {confirm.kind === 'save'
                                    ? t(
                                          'Request an independent copy in your library. The source remains unchanged.',
                                          'درخواست کپی مستقل در کتابخانه شما؛ فایل مبدأ بدون تغییر می‌ماند.',
                                      )
                                    : t(
                                          'Revoke access? Previously downloaded copies cannot be recalled.',
                                          'دسترسی لغو شود؟ نسخه‌های قبلاً دانلودشده قابل بازپس‌گیری نیستند.',
                                      )}
                            </p>
                            <div className="flex gap-2">
                                <Button
                                    size="sm"
                                    variant={confirm.kind === 'save' ? 'default' : 'destructive'}
                                    disabled={busy}
                                    onClick={() => void apply()}
                                >
                                    {confirm.kind === 'save'
                                        ? t('Confirm copy', 'تأیید کپی')
                                        : t('Confirm revoke', 'تأیید لغو')}
                                </Button>
                                <Button size="sm" variant="outline" disabled={busy} onClick={() => setConfirm(null)}>
                                    {t('Cancel', 'انصراف')}
                                </Button>
                            </div>
                        </section>
                    )}
                    {rows.length === 0 ? (
                        <div className="rounded-lg border p-8 text-center text-sm text-muted-foreground">
                            {t('No matching records', 'موردی یافت نشد')}
                        </div>
                    ) : (
                        <div className="divide-y rounded-lg border">
                            {view === 'outgoing' &&
                                shares
                                    .filter((s) => match(s.resource.name))
                                    .map((s) => {
                                        const state = grantStatus(s, now);
                                        return (
                                            <article
                                                data-share-id={s.id}
                                                key={s.id}
                                                className="flex flex-wrap items-center justify-between gap-3 p-3"
                                            >
                                                <div className="flex min-w-0 flex-1 items-start gap-3">
                                                    <span className="rounded-md bg-muted p-2">
                                                        {s.audience === 'link' ? (
                                                            <Link2 className="size-4" />
                                                        ) : (
                                                            <Users className="size-4" />
                                                        )}
                                                    </span>
                                                    <div className="min-w-0 space-y-1">
                                                        <h2 className="wrap-anywhere text-sm font-medium">
                                                            {s.resource.name}
                                                        </h2>
                                                        <p className="wrap-anywhere text-xs text-muted-foreground">
                                                            {s.audience === 'link'
                                                                ? t('Anyone with link', 'دارنده لینک')
                                                                : s.recipient}{' '}
                                                            · {dateLabel(s.expires, locale)}
                                                        </p>
                                                        <p className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                                                            {s.protected && (
                                                                <span className="flex items-center gap-1">
                                                                    <LockKeyhole className="size-3" />
                                                                    {t('Password protected', 'رمزدار')}
                                                                </span>
                                                            )}
                                                            <bdi>
                                                                {s.used} / {s.limit ?? '∞'}
                                                            </bdi>{' '}
                                                            {t('downloads', 'دانلود')}
                                                        </p>
                                                    </div>
                                                </div>
                                                <Badge variant="outline">{statusLabel(state, locale)}</Badge>
                                                {state === 'active' && onRevoke && (
                                                    <Button
                                                        size="sm"
                                                        variant="outline"
                                                        disabled={busy || !!confirm}
                                                        onClick={() =>
                                                            setConfirm({
                                                                kind: 'share',
                                                                id: s.id,
                                                                name: s.resource.name,
                                                            })
                                                        }
                                                    >
                                                        {t('Revoke', 'لغو دسترسی')}
                                                    </Button>
                                                )}
                                            </article>
                                        );
                                    })}
                            {view === 'requests' &&
                                requests
                                    .filter((r) => match(r.name))
                                    .map((r) => {
                                        const state = grantStatus(
                                            {
                                                revoked: r.revoked,
                                                expires: r.expires,
                                                limit: r.maxSubmissions,
                                                used: r.submissions,
                                            },
                                            now,
                                        );
                                        return (
                                            <article
                                                key={r.id}
                                                data-request-id={r.id}
                                                className="flex flex-wrap items-center justify-between gap-3 p-3"
                                            >
                                                <div className="flex min-w-0 flex-1 items-start gap-3">
                                                    <span className="rounded-md bg-muted p-2">
                                                        <Upload className="size-4" />
                                                    </span>
                                                    <div className="min-w-0 space-y-1">
                                                        <h2 className="wrap-anywhere text-sm font-medium">{r.name}</h2>
                                                        <p className="text-xs text-muted-foreground wrap-anywhere">
                                                            {t('Upload only', 'فقط ارسال')} · {r.destination} ·{' '}
                                                            {dateLabel(r.expires, locale)}
                                                        </p>
                                                        <p className="text-xs text-muted-foreground">
                                                            <bdi>
                                                                {r.submissions} / {r.maxSubmissions ?? '∞'}
                                                            </bdi>{' '}
                                                            {t('submissions', 'ارسال')}
                                                            {r.protected
                                                                ? ' · ' + t('Password protected', 'رمزدار')
                                                                : ''}
                                                        </p>
                                                    </div>
                                                </div>
                                                <Badge variant="outline">{statusLabel(state, locale)}</Badge>
                                                {state === 'active' && onRevoke && (
                                                    <Button
                                                        size="sm"
                                                        variant="outline"
                                                        disabled={busy || !!confirm}
                                                        onClick={() =>
                                                            setConfirm({ kind: 'request', id: r.id, name: r.name })
                                                        }
                                                    >
                                                        {t('Revoke', 'لغو دسترسی')}
                                                    </Button>
                                                )}
                                            </article>
                                        );
                                    })}
                            {view === 'incoming' &&
                                incoming
                                    .filter((s) => match(s.resource.name))
                                    .map((s) => {
                                        const active =
                                            grantStatus(
                                                { revoked: false, expires: s.expires, used: 0, limit: null },
                                                now,
                                            ) === 'active';
                                        return (
                                            <article
                                                key={s.id}
                                                className="flex flex-wrap items-center justify-between gap-3 p-3"
                                            >
                                                <div className="min-w-0 flex-1">
                                                    <h2 className="wrap-anywhere text-sm font-medium">
                                                        {s.resource.name}
                                                    </h2>
                                                    <p className="text-xs text-muted-foreground">
                                                        {s.sender} · {dateLabel(s.expires, locale)}
                                                    </p>
                                                </div>
                                                <Badge variant="outline">
                                                    {active
                                                        ? s.canDownload
                                                            ? t('Download allowed', 'دانلود مجاز')
                                                            : t('View only', 'فقط مشاهده')
                                                        : t('Expired', 'منقضی')}
                                                </Badge>
                                                {s.copyRequested && (
                                                    <Badge variant="secondary">
                                                        {t('Copy requested', 'درخواست کپی ثبت شد')}
                                                    </Badge>
                                                )}
                                                {active &&
                                                    s.canDownload &&
                                                    !s.resource.encrypted &&
                                                    !s.copyRequested &&
                                                    onSaveIncoming && (
                                                        <Button
                                                            variant="outline"
                                                            size="sm"
                                                            disabled={busy || !!confirm}
                                                            onClick={() =>
                                                                setConfirm({
                                                                    kind: 'save',
                                                                    id: s.id,
                                                                    name: s.resource.name,
                                                                })
                                                            }
                                                        >
                                                            {t('Save to library', 'ذخیره در کتابخانه')}
                                                        </Button>
                                                    )}
                                            </article>
                                        );
                                    })}
                        </div>
                    )}
                </>
            )}
        </main>
    );
}
function GrantForm({
    kind,
    resources,
    destinations,
    locale,
    now,
    onClose,
    onCreateShare,
    onCreateRequest,
}: {
    kind: 'share' | 'request';
    resources: readonly Resource[];
    destinations: readonly { id: string; name: string }[];
    locale: Locale;
    now: number;
    onClose: () => void;
    onCreateShare?: (d: NewShare) => Promise<void>;
    onCreateRequest?: (d: NewRequest) => Promise<void>;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [resource, setResource] = useState('');
    const [name, setName] = useState('');
    const [audience, setAudience] = useState<Share['audience']>('recipient');
    const [recipient, setRecipient] = useState('');
    const [expiry, setExpiry] = useState('');
    const [limit, setLimit] = useState('');
    const [password, setPassword] = useState('');
    const [advanced, setAdvanced] = useState(false);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');
    async function submit() {
        if (busy) return;
        setBusy(true);
        setError('');
        try {
            const expires = parseExpiry(expiry, now),
                max = parseLimit(limit);
            if (password && (password.length < 8 || password.length > 72)) throw Error('password');
            if (kind === 'share') {
                const selected = resources.find((r) => r.id === resource);
                if (
                    !selected ||
                    selected.encrypted ||
                    !onCreateShare ||
                    (audience === 'recipient' && !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(recipient.trim()))
                )
                    throw Error('resource');
                await onCreateShare({
                    resource: selected,
                    audience,
                    recipient: audience === 'recipient' ? recipient.trim() : undefined,
                    expires,
                    limit: max,
                    password: password || undefined,
                });
            } else {
                if (!name.trim() || !destinations.some((d) => d.id === resource) || !onCreateRequest)
                    throw Error('request');
                await onCreateRequest({
                    name: name.trim(),
                    destination: resource,
                    expires,
                    maxSubmissions: max,
                    password: password || undefined,
                });
            }
            setPassword('');
            onClose();
        } catch {
            setError(
                t(
                    'Check the resource, recipient, future expiration, limits and password (8–72 characters), or retry.',
                    'منبع، گیرنده، تاریخ انقضای آینده، سقف و رمز عبور (۸ تا ۷۲ کاراکتر) را بررسی کنید.',
                ),
            );
        } finally {
            setBusy(false);
        }
    }
    return (
        <section
            data-grant-form
            aria-label={kind === 'share' ? t('Create share', 'ایجاد اشتراک') : t('Create request', 'ایجاد درخواست')}
            className="space-y-3 rounded-lg border p-3"
        >
            <div className="flex items-center justify-between">
                <h2 className="font-medium text-sm">
                    {kind === 'share' ? t('Create share', 'ایجاد اشتراک') : t('Create request', 'ایجاد درخواست')}
                </h2>
                <Button
                    size="icon"
                    variant="ghost"
                    disabled={busy}
                    aria-label={t('Close form', 'بستن فرم')}
                    onClick={onClose}
                >
                    <X />
                </Button>
            </div>
            {kind === 'request' && (
                <label className="block space-y-1 text-sm">
                    {t('Request name', 'نام درخواست')}
                    <Input value={name} maxLength={120} onChange={(e) => setName(e.target.value)} disabled={busy} />
                </label>
            )}
            <label className="block space-y-1 text-sm">
                {kind === 'share' ? t('File', 'فایل') : t('Destination folder', 'پوشه مقصد')}
                <select
                    className={field}
                    value={resource}
                    onChange={(e) => setResource(e.target.value)}
                    disabled={busy}
                >
                    <option value="">{t('Choose…', 'انتخاب…')}</option>
                    {kind === 'share'
                        ? resources.map((r) => (
                              <option key={r.id} value={r.id} disabled={r.encrypted}>
                                  {r.name}
                                  {r.encrypted ? ' · ' + t('Encrypted — unavailable', 'رمزگذاری‌شده؛ غیرمجاز') : ''}
                              </option>
                          ))
                        : destinations.map((d) => (
                              <option key={d.id} value={d.id}>
                                  {d.name}
                              </option>
                          ))}
                </select>
            </label>
            {kind === 'share' ? (
                <>
                    <label className="block space-y-1 text-sm">
                        {t('Audience', 'مخاطب')}
                        <select
                            className={field}
                            value={audience}
                            disabled={busy}
                            onChange={(e) => {
                                setAudience(e.target.value as Share['audience']);
                                setRecipient('');
                            }}
                        >
                            <option value="recipient">{t('Verified recipient', 'گیرنده تأییدشده')}</option>
                            <option value="link">{t('Anyone with link', 'دارنده لینک')}</option>
                        </select>
                    </label>
                    {audience === 'recipient' ? (
                        <label className="block space-y-1 text-sm">
                            {t('Recipient email', 'ایمیل گیرنده')}
                            <Input
                                type="email"
                                dir="ltr"
                                value={recipient}
                                disabled={busy}
                                maxLength={255}
                                onChange={(e) => setRecipient(e.target.value)}
                            />
                        </label>
                    ) : (
                        <p className="text-xs text-muted-foreground">
                            {t(
                                'Anyone who obtains the link may use it while active.',
                                'هر فرد دارای لینک می‌تواند تا زمان اعتبار از آن استفاده کند.',
                            )}
                        </p>
                    )}
                </>
            ) : (
                <p className="flex items-center gap-2 text-sm">
                    <Shield className="size-4 shrink-0" />
                    {t(
                        'Upload only · no folder listing or download access',
                        'فقط ارسال؛ بدون دسترسی به فهرست پوشه یا دانلود',
                    )}
                </p>
            )}
            <Button size="sm" variant="ghost" aria-expanded={advanced} onClick={() => setAdvanced((v) => !v)}>
                {t('Access limits & password', 'محدودیت دسترسی و رمز')}
            </Button>
            {advanced && (
                <div className="grid gap-3 sm:grid-cols-2">
                    <label className="block space-y-1 text-sm">
                        {t('Expiration (local time)', 'انقضا (زمان محلی)')}
                        <Input
                            type="datetime-local"
                            value={expiry}
                            disabled={busy}
                            onChange={(e) => setExpiry(e.target.value)}
                        />
                    </label>
                    <label className="block space-y-1 text-sm">
                        {kind === 'share' ? t('Download limit', 'سقف دانلود') : t('Submission limit', 'سقف ارسال')}
                        <Input
                            inputMode="numeric"
                            value={limit}
                            disabled={busy}
                            placeholder={t('Unlimited', 'نامحدود')}
                            onChange={(e) => setLimit(e.target.value)}
                        />
                    </label>
                    <label className="block space-y-1 text-sm sm:col-span-2">
                        {t('Optional password', 'رمز عبور اختیاری')}
                        <Input
                            type="password"
                            autoComplete="new-password"
                            value={password}
                            maxLength={72}
                            disabled={busy}
                            onChange={(e) => setPassword(e.target.value)}
                        />
                    </label>
                </div>
            )}
            {error && (
                <p role="alert" className="text-sm text-danger-text">
                    {error}
                </p>
            )}
            <div className="flex gap-2">
                <Button size="sm" disabled={busy || !resource} onClick={() => void submit()}>
                    {t('Create', 'ایجاد')}
                </Button>
                <Button variant="outline" size="sm" disabled={busy} onClick={onClose}>
                    {t('Cancel', 'انصراف')}
                </Button>
            </div>
        </section>
    );
}
