import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import { IconBadge, iconToneClass } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { AppSelect } from '@/components/ui/select';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '@/components/ui/sheet';
import { Skeleton } from '@/components/ui/skeleton';
import { Switch } from '@/components/ui/switch';
import { useLoadingIndicator } from '@/hooks/use-loading-indicator';
import { toast } from '@ui-sdk/react/toast';
import {
    Bookmark,
    ChevronRight,
    FileText,
    Folder,
    FolderSearch,
    Image as ImageIcon,
    LockKeyhole,
    Music as MusicIcon,
    RotateCcw,
    Search as SearchIcon,
    SlidersHorizontal,
    Sparkles,
    Star,
    Tag,
} from 'lucide-react';
import CatalogIcon from '../../components/file-manager/CatalogIcon';
import { useNavigationGuard } from '../../layouts/navigation-guard';
import { useLocale } from '../../lib/ui-preferences';
import { Head, Link, usePage } from '@inertiajs/react';
import { useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { json, mutate, type Page } from '../../lib/catalog-ui';
import {
    filterProtectedItems,
    stripProtectedPredicatesForServer,
    type ProtectedCatalogItem,
    type ProtectedRule,
    type ProtectedSearchQuery,
} from '../../lib/protected-metadata-search';
import { decryptProtectedIndex, listProtectedIndexEntries } from '../../lib/protected-transfer';
import { unlockVault, type VaultContext, type VaultEnvelope, type VaultScope } from '../../lib/roxif001-crypto';
import { getVaultKey, rememberVaultKey, subscribeVaultLock } from '../../lib/vault-session';
import ConditionEditor, { type Rule } from '../../components/search/ConditionEditor';
import AiOrganizationPanel from '../../components/search/AiOrganizationPanel';

type Definition = {
    version: 1;
    q?: string;
    mode?: string;
    kind?: string;
    mime?: string;
    extension?: string;
    min_size?: number;
    max_size?: number;
    created_after?: number;
    created_before?: number;
    updated_after?: number;
    updated_before?: number;
    provider?: string;
    connection?: number;
    directory?: number;
    subtree?: boolean;
    trash?: boolean;
    encryption?: string;
    description?: string;
    metadata_key?: string;
    metadata_value?: string;
    sort?: string;
    direction?: string;
    favorite?: boolean;
    tags?: string[];
    tag_mode?: 'all' | 'any';
    exclude_tags?: string[];
    conditions?: Rule;
};
type Entry = {
    id: string;
    kind: 'file' | 'directory';
    name: string;
    original_name: string | null;
    directory_id: string | null;
    size_bytes: string | null;
    mime_type: string | null;
    created_at_unix: string;
    updated_at_unix: string;
    trashed: boolean;
};
type Saved = { id: string; name: string; kind: 'search' | 'smart_folder'; definition: Definition };
const initial: Definition = { version: 1, mode: 'contains', sort: 'updated', direction: 'desc' };
const button = buttonVariants({ variant: 'outline', size: 'sm' });
const field =
    'h-8 w-full min-w-0 rounded-md border border-input bg-background px-2.5 py-1 text-[13px] focus-visible:outline-2 focus-visible:outline-ring';
const emptyPage: Page<Entry> = { data: [], next_cursor: null };
const imageRule: Rule = { op: 'all', rules: [{ op: 'text', field: 'mime', mode: 'prefix', value: 'image/' }] };
const audioRule: Rule = { op: 'all', rules: [{ op: 'text', field: 'mime', mode: 'prefix', value: 'audio/' }] };

function isMimePreset(rule: Rule | undefined, prefix: string): boolean {
    if (!rule || (rule.op !== 'all' && rule.op !== 'any') || rule.rules.length !== 1) return false;
    const child = rule.rules[0];
    return child.op === 'text' && child.field === 'mime' && child.mode === 'prefix' && child.value === prefix;
}

function parseTagList(raw: string): string[] | undefined {
    const out: string[] = [];
    const seen = new Set<string>();
    for (const part of raw.split(/[,،]/)) {
        const trimmed = part.trim();
        if (!trimmed) continue;
        const lower = trimmed.toLowerCase();
        if (seen.has(lower)) continue;
        seen.add(lower);
        out.push(trimmed);
        if (out.length >= 20) break;
    }
    return out.length > 0 ? out : undefined;
}

function initialTagQuery(): string | undefined {
    if (typeof window === 'undefined') return undefined;
    const raw = new URLSearchParams(window.location.search).get('tag')?.trim();
    return raw ? raw : undefined;
}

export default function Search() {
    const locale = useLocale();
    const pageProps = usePage<{ auth?: { user?: { id?: string | number } | null } }>().props;
    const ownerId = pageProps.auth?.user?.id != null ? String(pageProps.auth.user.id) : null;
    const [initialTag] = useState<string | undefined>(() => initialTagQuery());
    const [vaultSearchOpen, setVaultSearchOpen] = useState(false);
    const [vaultOnlyMode, setVaultOnlyMode] = useState(false);
    const [protectedItems, setProtectedItems] = useState<ProtectedCatalogItem[]>([]);
    const [lockedVaultContexts, setLockedVaultContexts] = useState<Array<{ scope: VaultScope; connectionId: number }>>(
        [],
    );
    const [vaultList, setVaultList] = useState<
        Array<{
            scope?: VaultScope;
            connection_id: string;
            drive_id?: string;
            label: string;
            envelope: VaultEnvelope | null;
        }>
    >([]);
    const [vaultUnlockPassword, setVaultUnlockPassword] = useState('');
    const [vaultUnlockError, setVaultUnlockError] = useState('');
    const [vaultUnlockBusy, setVaultUnlockBusy] = useState(false);
    const [vaultRevision, setVaultRevision] = useState(0);
    const localIndexCount = useMemo(
        () => (ownerId ? listProtectedIndexEntries(ownerId).length : 0),
        [ownerId, vaultRevision],
    );
    const lockVersion = useSyncExternalStore(subscribeVaultLock, () =>
        lockedVaultContexts
            .map((ctx) =>
                getVaultKey({
                    userId: Number(ownerId ?? 0),
                    connectionId: ctx.connectionId,
                    ...(ctx.scope === 'managed_drive' ? { scope: 'managed_drive' as const } : {}),
                })
                    ? '1'
                    : '0',
            )
            .join(''),
    );
    const [definition, setDefinition] = useState<Definition>(() =>
        initialTag ? { ...initial, tags: [initialTag], tag_mode: 'all' } : initial,
    );
    const [includeTagsText, setIncludeTagsText] = useState(() => initialTag ?? '');
    const [excludeTagsText, setExcludeTagsText] = useState('');
    const [cursor, setCursor] = useState<string | null>(null);
    const [history, setHistory] = useState<(string | null)[]>([]);
    const [page, setPage] = useState<Page<Entry>>(emptyPage);
    const [busy, setBusy] = useState(true);
    const [error, setError] = useState(false);
    const [savedError, setSavedError] = useState(false);
    const [savedLoading, setSavedLoading] = useState(true);
    const [savedRevision, setSavedRevision] = useState(0);
    const [savedOpen, setSavedOpen] = useState(false);
    const [filtersOpen, setFiltersOpen] = useState(false);
    const [aiOpen, setAiOpen] = useState(false);
    const [conditionReset, setConditionReset] = useState(0);
    const [confirmId, setConfirmId] = useState<string | null>(null);
    const [savedNotice, setSavedNotice] = useState('');
    const [saved, setSaved] = useState<Saved[]>([]);
    const [name, setName] = useState('');
    const [savedKind, setSavedKind] = useState<'search' | 'smart_folder'>('search');
    const [saving, setSaving] = useState(false);
    const [editing, setEditing] = useState<string | null>(null);
    const [revision, setRevision] = useState(0);
    const showLoading = useLoadingIndicator(busy && !page.data.length);
    const showSavedLoading = useLoadingIndicator(savedLoading && !saved.length);
    useNavigationGuard(saving);
    const queryRef = useRef<HTMLInputElement>(null);
    const resultRef = useRef<HTMLUListElement>(null);
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const isPhotoActive = isMimePreset(definition.conditions, 'image/');
    const isAudioActive = isMimePreset(definition.conditions, 'audio/');
    const activeFilterEntries = Object.entries(definition).filter(
        ([key, value]) =>
            !['version', 'q', 'sort', 'direction', 'mode', 'tag_mode'].includes(key) &&
            value !== undefined &&
            value !== false &&
            value !== '' &&
            (!Array.isArray(value) || value.length > 0),
    );
    const activeFilterCount =
        activeFilterEntries.length +
        (definition.favorite === false ? 1 : 0) +
        (definition.mode && definition.mode !== 'contains' ? 1 : 0) +
        (definition.sort && definition.sort !== 'updated' ? 1 : 0) +
        (definition.direction && definition.direction !== 'desc' ? 1 : 0);
    function resetAllFilters() {
        change(initial);
        setIncludeTagsText('');
        setExcludeTagsText('');
        setConditionReset((v) => v + 1);
        setEditing(null);
        setName('');
    }
    function change(next: Definition) {
        setDefinition({ ...next });
        setCursor(null);
        setHistory([]);
        setBusy(true);
        setError(false);
    }
    function put<K extends keyof Definition>(key: K, value: Definition[K]) {
        change({ ...definition, [key]: value });
    }
    useEffect(() => {
        if (!ownerId || (!vaultSearchOpen && localIndexCount === 0)) return;
        let cancelled = false;
        void decryptProtectedIndex(ownerId, getVaultKey).then((res) => {
            if (!cancelled) {
                setProtectedItems(res.items);
                setLockedVaultContexts(res.lockedContexts);
            }
        });
        if (vaultSearchOpen && vaultList.length === 0) {
            void json<{
                data?: Array<{
                    scope?: VaultScope;
                    connection_id: string;
                    drive_id?: string;
                    label: string;
                    envelope: VaultEnvelope | null;
                }>;
            }>('/protection/vaults')
                .then((res) => {
                    if (!cancelled && Array.isArray(res?.data)) setVaultList(res.data);
                })
                .catch(() => {
                    /* Fail soft in lightweight fixtures. */
                });
        }
        return () => {
            cancelled = true;
        };
    }, [ownerId, vaultSearchOpen, localIndexCount, vaultRevision, lockVersion, vaultList.length]);

    const filteredProtectedItems = useMemo(() => {
        if (!vaultSearchOpen && protectedItems.length === 0) return [];
        const query: ProtectedSearchQuery = {
            q: definition.q,
            mode: (definition.mode as ProtectedSearchQuery['mode']) ?? 'contains',
            kind: definition.kind as ProtectedSearchQuery['kind'],
            mime: definition.mime,
            extension: definition.extension,
            min_size: definition.min_size,
            max_size: definition.max_size,
            created_after: definition.created_after,
            created_before: definition.created_before,
            updated_after: definition.updated_after,
            updated_before: definition.updated_before,
            favorite: definition.favorite,
            description: definition.description,
            metadata_key: definition.metadata_key,
            metadata_value: definition.metadata_value,
            tags: definition.tags,
            tag_mode: definition.tag_mode,
            exclude_tags: definition.exclude_tags,
            sort: (definition.sort as ProtectedSearchQuery['sort']) ?? 'updated',
            direction: (definition.direction as ProtectedSearchQuery['direction']) ?? 'desc',
            conditions: definition.conditions as ProtectedRule | undefined,
        };
        return filterProtectedItems(protectedItems, query);
    }, [vaultSearchOpen, protectedItems, definition]);

    async function handleUnlockSearchVault(ctx: { scope: VaultScope; connectionId: number }) {
        if (!ownerId || !vaultUnlockPassword) return;
        setVaultUnlockBusy(true);
        setVaultUnlockError('');
        let candidates = vaultList;
        if (candidates.length === 0) {
            try {
                const res = await json<{
                    data?: Array<{
                        scope?: VaultScope;
                        connection_id: string;
                        drive_id?: string;
                        label: string;
                        envelope: VaultEnvelope | null;
                    }>;
                }>('/protection/vaults');
                if (Array.isArray(res?.data)) {
                    candidates = res.data;
                    setVaultList(res.data);
                }
            } catch {
                /* Handled by missing match below. */
            }
        }
        const match = candidates.find((v) => {
            const s: VaultScope = v.scope === 'managed_drive' ? 'managed_drive' : 'connection';
            const id = Number(s === 'managed_drive' ? (v.drive_id ?? v.connection_id) : v.connection_id);
            return s === ctx.scope && id === ctx.connectionId;
        });
        if (!match?.envelope) {
            setVaultUnlockBusy(false);
            setVaultUnlockError(t('Vault envelope unavailable.', 'پوشش Vault در دسترس نیست.'));
            return;
        }
        try {
            const fullContext: VaultContext = {
                userId: Number(ownerId),
                connectionId: ctx.connectionId,
                ...(ctx.scope === 'managed_drive' ? { scope: 'managed_drive' as const } : {}),
            };
            const key = await unlockVault(match.envelope, vaultUnlockPassword, fullContext);
            rememberVaultKey(fullContext, key);
            setVaultUnlockPassword('');
            setVaultRevision((v) => v + 1);
        } catch {
            setVaultUnlockError(t('Incorrect vault password.', 'رمز Vault نادرست است.'));
        } finally {
            setVaultUnlockBusy(false);
        }
    }

    useEffect(() => {
        if (vaultOnlyMode) {
            setPage(emptyPage);
            setError(false);
            setBusy(false);
            return;
        }
        const controller = new AbortController();
        const timer = window.setTimeout(async () => {
            try {
                const safeSpec = vaultSearchOpen ? stripProtectedPredicatesForServer(definition) : definition;
                const params = new URLSearchParams({ spec: JSON.stringify(safeSpec) });
                if (cursor) params.set('cursor', cursor);
                const result = await json<Page<Entry>>('/search/results?' + params, { signal: controller.signal });
                if (!controller.signal.aborted) {
                    setPage(result);
                    setError(false);
                }
            } catch {
                if (!controller.signal.aborted) {
                    setPage(emptyPage);
                    setError(true);
                }
            } finally {
                if (!controller.signal.aborted) setBusy(false);
            }
        }, 300);
        return () => {
            controller.abort();
            window.clearTimeout(timer);
        };
    }, [definition, cursor, revision, vaultOnlyMode, vaultSearchOpen]);
    useEffect(() => {
        const controller = new AbortController();
        setSavedLoading(true);
        setSavedError(false);
        json<Saved[]>('/search/saved', { signal: controller.signal })
            .then((rows) => {
                if (!controller.signal.aborted) setSaved(rows);
            })
            .catch(() => {
                if (!controller.signal.aborted) setSavedError(true);
            })
            .finally(() => {
                if (!controller.signal.aborted) setSavedLoading(false);
            });
        return () => controller.abort();
    }, [savedRevision]);
    function pageTo(next: string | null) {
        setBusy(true);
        setCursor(next);
        setError(false);
    }
    async function save() {
        if (saving || savedLoading) return;
        setSaving(true);
        setSavedError(false);
        setSavedNotice('');
        try {
            await mutate(
                editing ? '/search/saved/' + encodeURIComponent(editing) : '/search/saved',
                editing ? 'PATCH' : 'POST',
                { name: name.trim(), kind: savedKind, definition: JSON.stringify(definition) },
            );
            setEditing(null);
            setName('');
            const msg = t('Saved view updated.', 'نما ذخیره شد.');
            setSavedNotice(msg);
            toast.success(msg);
            setSavedRevision((v) => v + 1);
        } catch {
            setSavedError(true);
            toast.error(t('Could not save view.', 'ذخیره نما ناموفق بود.'));
        } finally {
            setSaving(false);
        }
    }
    async function remove(id: string) {
        if (saving || savedLoading) return;
        setSaving(true);
        setSavedError(false);
        setSavedNotice('');
        try {
            const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
            if (!token) throw new Error('CSRF');
            await json('/search/saved/' + encodeURIComponent(id), {
                method: 'DELETE',
                headers: { 'X-CSRF-TOKEN': token },
            });
            setConfirmId(null);
            if (editing === id) {
                setEditing(null);
                setName('');
            }
            const msg = t('Saved view deleted.', 'نما حذف شد.');
            setSavedNotice(msg);
            toast.success(msg);
            setSavedRevision((v) => v + 1);
        } catch {
            setSavedError(true);
            toast.error(t('Could not delete view.', 'حذف نما ناموفق بود.'));
        } finally {
            setSaving(false);
        }
    }
    function select(
        label: string,
        key: 'mode' | 'kind' | 'sort' | 'direction' | 'provider' | 'encryption',
        options: [string, string][],
    ) {
        return (
            <div className="block min-w-0 space-y-1 text-xs">
                <span className="font-medium text-muted-foreground">{label}</span>
                <AppSelect
                    aria-label={label}
                    size="sm"
                    className="h-8 text-xs"
                    value={definition[key] ?? ''}
                    onValueChange={(nextValue) => put(key, nextValue || undefined)}
                    options={options.map(([value, title]) => ({ value, label: title }))}
                />
            </div>
        );
    }
    function input(label: string, key: 'mime' | 'extension' | 'description' | 'metadata_key' | 'metadata_value') {
        return (
            <label className="block min-w-0 space-y-1 text-xs">
                <span className="font-medium text-muted-foreground">{label}</span>
                <Input
                    className={field}
                    value={definition[key] ?? ''}
                    onChange={(e) => put(key, e.target.value || undefined)}
                />
            </label>
        );
    }
    function numeric(label: string, key: 'min_size' | 'max_size' | 'directory' | 'connection') {
        return (
            <label className="block min-w-0 space-y-1 text-xs">
                <span className="font-medium text-muted-foreground">{label}</span>
                <Input
                    type="number"
                    min={key === 'directory' || key === 'connection' ? 1 : 0}
                    max={Number.MAX_SAFE_INTEGER}
                    step="1"
                    className={field}
                    value={String(definition[key] ?? '')}
                    onChange={(e) => {
                        const n = e.target.valueAsNumber;
                        if (e.target.value === '') put(key, undefined);
                        else if (Number.isSafeInteger(n)) put(key, n);
                    }}
                />
            </label>
        );
    }
    function date(label: string, key: 'created_after' | 'created_before' | 'updated_after' | 'updated_before') {
        const current = definition[key];
        return (
            <label className="block min-w-0 space-y-1 text-xs">
                <span className="font-medium text-muted-foreground">{label}</span>
                <Input
                    type="date"
                    className={field}
                    value={current == null ? '' : new Date(current * 1000).toISOString().slice(0, 10)}
                    onChange={(e) =>
                        put(
                            key,
                            e.target.value
                                ? Date.parse(e.target.value + 'T00:00:00Z') / 1000 +
                                      (key.endsWith('before') ? 86399 : 0)
                                : undefined,
                        )
                    }
                />
            </label>
        );
    }
    return (
        <main dir={locale === 'fa' ? 'rtl' : 'ltr'} lang={locale} className="min-h-full">
            <Head title={t('File discovery', 'جست‌وجوی فایل')} />
            <div className="workspace-frame workspace-page">
                <header className="workspace-heading">
                    <div className="min-w-0 space-y-1">
                        <h1 className="page-title">{t('File discovery', 'جست‌وجوی فایل')}</h1>
                    </div>
                    <div className="flex flex-wrap items-center gap-2">
                        <Link href="/tags/explorer" className={button}>
                            <Tag aria-hidden="true" />
                            {t('Manage tags', 'مدیریت برچسب‌ها')}
                        </Link>
                        <Button
                            variant={savedOpen ? 'secondary' : 'outline'}
                            size="sm"
                            aria-expanded={savedOpen}
                            onClick={() => setSavedOpen((v) => !v)}
                        >
                            <Bookmark aria-hidden="true" />
                            {t('Saved views', 'نماهای ذخیره‌شده')}
                        </Button>
                    </div>
                </header>
                <div className="space-y-3 rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
                    <div className="flex flex-wrap items-end justify-between gap-2.5">
                        <label className="min-w-[14rem] flex-1 space-y-1.5">
                            <span className="text-xs font-medium text-muted-foreground">
                                {t('Search names and metadata', 'جست‌وجوی نام و فراداده')}
                            </span>
                            <div className="relative">
                                <SearchIcon
                                    className="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-primary"
                                    aria-hidden="true"
                                />
                                <Input
                                    ref={queryRef}
                                    type="search"
                                    maxLength={256}
                                    className="h-9 ps-9 text-sm"
                                    placeholder={t('Search your library…', 'جست‌وجو در کتابخانه…')}
                                    value={definition.q ?? ''}
                                    onChange={(e) => put('q', e.target.value || undefined)}
                                    onKeyDown={(e) => {
                                        if (e.key === 'ArrowDown') {
                                            e.preventDefault();
                                            resultRef.current?.querySelector('a')?.focus();
                                        }
                                    }}
                                />
                            </div>
                        </label>
                        <div className="flex flex-wrap items-center gap-2">
                            <SegmentedControl
                                aria-label={t('Search mode', 'حالت جست‌وجو')}
                                value={aiOpen ? 'ai' : 'standard'}
                                onValueChange={(next) => setAiOpen(next === 'ai')}
                            >
                                <SegmentedControlItem value="standard">
                                    <SearchIcon className="size-3.5" aria-hidden="true" />
                                    {t('Standard', 'عادی')}
                                </SegmentedControlItem>
                                <SegmentedControlItem value="ai">
                                    <Sparkles className="size-3.5" aria-hidden="true" />
                                    {t('Smart AI', 'هوشمند AI')}
                                </SegmentedControlItem>
                            </SegmentedControl>
                            <Button
                                type="button"
                                size="sm"
                                variant={filtersOpen || activeFilterCount > 0 ? 'secondary' : 'outline'}
                                aria-expanded={filtersOpen}
                                onClick={() => setFiltersOpen(true)}
                            >
                                <SlidersHorizontal className="size-3.5" aria-hidden="true" />
                                <span>{t('Filters', 'فیلترها')}</span>
                                {activeFilterCount > 0 && (
                                    <Badge variant="default" className="h-4 min-w-4 px-1 text-[10px] tabular-nums">
                                        {activeFilterCount}
                                    </Badge>
                                )}
                            </Button>
                        </div>
                    </div>
                    <div
                        className="flex flex-wrap items-center gap-1.5"
                        role="group"
                        aria-label={t('Quick filters', 'فیلترهای سریع')}
                    >
                        <Button
                            type="button"
                            size="sm"
                            variant={
                                !definition.kind && definition.favorite !== true && !isPhotoActive && !isAudioActive
                                    ? 'secondary'
                                    : 'outline'
                            }
                            aria-pressed={
                                !definition.kind && definition.favorite !== true && !isPhotoActive && !isAudioActive
                            }
                            onClick={() =>
                                change({
                                    ...definition,
                                    kind: undefined,
                                    favorite: undefined,
                                    conditions: isPhotoActive || isAudioActive ? undefined : definition.conditions,
                                })
                            }
                        >
                            <Sparkles className={`size-3.5 ${iconToneClass('primary')}`} aria-hidden="true" />
                            {t('All', 'همه')}
                        </Button>
                        <Button
                            type="button"
                            size="sm"
                            variant={
                                definition.kind === 'file' && !isPhotoActive && !isAudioActive ? 'secondary' : 'outline'
                            }
                            aria-pressed={definition.kind === 'file' && !isPhotoActive && !isAudioActive}
                            onClick={() =>
                                change({
                                    ...definition,
                                    kind:
                                        definition.kind === 'file' && !isPhotoActive && !isAudioActive
                                            ? undefined
                                            : 'file',
                                    conditions: isPhotoActive || isAudioActive ? undefined : definition.conditions,
                                })
                            }
                        >
                            <FileText className={`size-3.5 ${iconToneClass('sky')}`} aria-hidden="true" />
                            {t('Files', 'فایل‌ها')}
                        </Button>
                        <Button
                            type="button"
                            size="sm"
                            variant={definition.kind === 'directory' ? 'secondary' : 'outline'}
                            aria-pressed={definition.kind === 'directory'}
                            onClick={() =>
                                change({
                                    ...definition,
                                    kind: definition.kind === 'directory' ? undefined : 'directory',
                                    conditions: isPhotoActive || isAudioActive ? undefined : definition.conditions,
                                })
                            }
                        >
                            <Folder className={`size-3.5 ${iconToneClass('amber')}`} aria-hidden="true" />
                            {t('Folders', 'پوشه‌ها')}
                        </Button>
                        <Button
                            type="button"
                            size="sm"
                            variant={isPhotoActive ? 'secondary' : 'outline'}
                            aria-pressed={isPhotoActive}
                            onClick={() =>
                                change(
                                    isPhotoActive
                                        ? { ...definition, kind: undefined, conditions: undefined }
                                        : { ...definition, kind: 'file', conditions: imageRule },
                                )
                            }
                        >
                            <ImageIcon className={`size-3.5 ${iconToneClass('emerald')}`} aria-hidden="true" />
                            {t('Photos', 'تصاویر')}
                        </Button>
                        <Button
                            type="button"
                            size="sm"
                            variant={isAudioActive ? 'secondary' : 'outline'}
                            aria-pressed={isAudioActive}
                            onClick={() =>
                                change(
                                    isAudioActive
                                        ? { ...definition, kind: undefined, conditions: undefined }
                                        : { ...definition, kind: 'file', conditions: audioRule },
                                )
                            }
                        >
                            <MusicIcon className={`size-3.5 ${iconToneClass('indigo')}`} aria-hidden="true" />
                            {t('Audio', 'صوت')}
                        </Button>
                        <Button
                            type="button"
                            size="sm"
                            variant={definition.favorite === true ? 'secondary' : 'outline'}
                            aria-pressed={definition.favorite === true}
                            onClick={() => put('favorite', definition.favorite === true ? undefined : true)}
                        >
                            <Star className={`size-3.5 ${iconToneClass('amber')}`} aria-hidden="true" />
                            {t('Favorites', 'علاقه‌مندی‌ها')}
                        </Button>
                        <Button
                            type="button"
                            size="sm"
                            data-protected-search-toggle
                            variant={vaultSearchOpen ? 'secondary' : 'outline'}
                            aria-pressed={vaultSearchOpen}
                            onClick={() => {
                                const next = !vaultSearchOpen;
                                setVaultSearchOpen(next);
                                if (!next) setVaultOnlyMode(false);
                            }}
                        >
                            <LockKeyhole className={`size-3.5 ${iconToneClass('emerald')}`} aria-hidden="true" />
                            {t('Private Vault (local)', 'Vault خصوصی (محلی)')}
                            {localIndexCount > 0 && (
                                <Badge variant="outline" className="h-4 min-w-4 px-1 text-[10px] tabular-nums">
                                    {localIndexCount}
                                </Badge>
                            )}
                        </Button>
                    </div>
                    {vaultSearchOpen && (
                        <section
                            data-protected-search-panel
                            className="space-y-2.5 rounded-lg border border-emerald-500/30 bg-emerald-500/5 p-3 text-xs"
                        >
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <span className="flex items-center gap-1.5 font-medium">
                                    <LockKeyhole
                                        className="size-3.5 text-emerald-600 dark:text-emerald-400"
                                        aria-hidden="true"
                                    />
                                    {t(
                                        'Local encrypted index — plaintext queries stay in this browser.',
                                        'نمایهٔ رمزشدهٔ محلی — عبارت جستجو در همین مرورگر می‌ماند.',
                                    )}
                                </span>
                                <label className="inline-flex cursor-pointer items-center gap-2">
                                    <Switch
                                        data-vault-only-toggle
                                        checked={vaultOnlyMode}
                                        onCheckedChange={setVaultOnlyMode}
                                    />
                                    <span>
                                        {t(
                                            'Vault only (do not send query to server)',
                                            'فقط Vault (عدم ارسال جستجو به سرور)',
                                        )}
                                    </span>
                                </label>
                            </div>
                            {lockedVaultContexts.length > 0 && (
                                <div className="flex flex-wrap items-center gap-2 rounded-md border border-border/75 bg-background p-2">
                                    <Input
                                        type="password"
                                        autoComplete="off"
                                        placeholder={t('Unlock Vault password', 'رمز باز کردن Vault')}
                                        value={vaultUnlockPassword}
                                        onChange={(e) => setVaultUnlockPassword(e.target.value)}
                                        className="h-8 min-w-[160px] flex-1 text-xs"
                                    />
                                    <Button
                                        type="button"
                                        size="sm"
                                        loading={vaultUnlockBusy}
                                        disabled={!vaultUnlockPassword}
                                        onClick={() => void handleUnlockSearchVault(lockedVaultContexts[0])}
                                    >
                                        {t('Unlock', 'باز کردن')}
                                    </Button>
                                    {vaultUnlockError && (
                                        <p role="alert" className="w-full text-[11px] text-danger-text">
                                            {vaultUnlockError}
                                        </p>
                                    )}
                                </div>
                            )}
                            {filteredProtectedItems.length === 0 ? (
                                <p className="text-muted-foreground">
                                    {localIndexCount === 0
                                        ? t(
                                              'No encrypted files indexed in this browser yet.',
                                              'هنوز فایل رمزنگاری‌شده‌ای در این مرورگر فهرست نشده است.',
                                          )
                                        : lockedVaultContexts.length > 0 && protectedItems.length === 0
                                          ? t(
                                                'Unlock your Vault to search encrypted metadata locally.',
                                                'برای جستجوی محلی فرادادهٔ رمزشده، Vault را باز کنید.',
                                            )
                                          : t(
                                                'No encrypted items match the current query.',
                                                'هیچ آیتم رمزنگاری‌شده‌ای با جستجوی فعلی مطابقت ندارد.',
                                            )}
                                </p>
                            ) : (
                                <ul data-protected-search-results className="divide-y rounded-md border bg-background">
                                    {filteredProtectedItems.map((item) => (
                                        <li
                                            key={item.id}
                                            className="flex flex-wrap items-center justify-between gap-2 px-3 py-2"
                                        >
                                            <div className="min-w-0">
                                                <p className="break-all font-medium">{item.name}</p>
                                                {item.description && (
                                                    <p className="truncate text-[11px] text-muted-foreground">
                                                        {item.description}
                                                    </p>
                                                )}
                                            </div>
                                            <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                                                {(item.tags ?? []).map((tag) => (
                                                    <Badge key={tag} variant="outline" className="text-[10px]">
                                                        {tag}
                                                    </Badge>
                                                ))}
                                                <Badge variant="secondary" className="text-[10px]">
                                                    {t('Private Vault (local)', 'Vault خصوصی (محلی)')}
                                                </Badge>
                                            </div>
                                        </li>
                                    ))}
                                </ul>
                            )}
                        </section>
                    )}
                    {(activeFilterCount > 0 || definition.q) && (
                        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-2.5">
                            <div className="flex flex-wrap gap-1">
                                {activeFilterEntries.map(([key]) => {
                                    const labels: Record<string, [string, string]> = {
                                        kind: ['Type', 'نوع'],
                                        mime: ['MIME', 'MIME'],
                                        extension: ['Extension', 'پسوند'],
                                        min_size: ['Min size', 'حداقل حجم'],
                                        max_size: ['Max size', 'حداکثر حجم'],
                                        created_after: ['Created from', 'ایجاد از'],
                                        created_before: ['Created through', 'ایجاد تا'],
                                        updated_after: ['Updated from', 'ویرایش از'],
                                        updated_before: ['Updated through', 'ویرایش تا'],
                                        provider: ['Provider', 'ارائه‌دهنده'],
                                        connection: ['Connection', 'اتصال'],
                                        directory: ['Folder', 'پوشه'],
                                        subtree: ['Subfolders', 'زیرپوشه‌ها'],
                                        trash: ['Trash', 'زباله‌دان'],
                                        encryption: ['Encryption', 'رمزنگاری'],
                                        description: ['Description', 'توضیحات'],
                                        metadata_key: ['Metadata key', 'کلید فراداده'],
                                        metadata_value: ['Metadata value', 'مقدار فراداده'],
                                        favorite: ['Favorites', 'علاقه‌مندی‌ها'],
                                        tags: ['Tags', 'برچسب‌ها'],
                                        exclude_tags: ['Excluded tags', 'برچسب‌های مستثنا'],
                                        conditions: ['Conditions', 'شرایط'],
                                    };
                                    return (
                                        <Badge key={key} variant="secondary">
                                            {labels[key] ? t(...labels[key]) : key}
                                        </Badge>
                                    );
                                })}
                                {definition.favorite === false && (
                                    <Badge variant="secondary">{t('Not favorites', 'غیرعلاقه‌مندی‌ها')}</Badge>
                                )}
                            </div>
                            <Button type="button" variant="ghost" size="sm" onClick={resetAllFilters}>
                                <RotateCcw aria-hidden="true" />
                                {t('Reset filters', 'پاک کردن فیلترها')}
                            </Button>
                        </div>
                    )}
                </div>
                <Sheet side={locale === 'fa' ? 'left' : 'right'} open={filtersOpen} onOpenChange={setFiltersOpen}>
                    <SheetContent className="flex w-[min(94vw,38rem)] max-w-none flex-col overflow-hidden p-0">
                        <SheetHeader className="border-b border-border/70 px-4 py-3.5">
                            <SheetTitle className="flex items-center gap-2 text-base">
                                <SlidersHorizontal className="size-4 text-primary" aria-hidden="true" />
                                <span>{t('Search filters & rules', 'فیلترها و شروط پیشرفته')}</span>
                                {activeFilterCount > 0 && (
                                    <Badge variant="secondary" className="tabular-nums">
                                        {activeFilterCount}
                                    </Badge>
                                )}
                            </SheetTitle>
                            <SheetDescription>
                                {t(
                                    'Refine match mode, size, dates, metadata, tags, and AND/OR rules.',
                                    'تنظیم دقیق تطبیق، حجم، تاریخ، فراداده، برچسب‌ها و شروط منطقی AND/OR.',
                                )}
                            </SheetDescription>
                        </SheetHeader>
                        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-4 py-4">
                            <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-4">
                                {select(t('Match', 'تطبیق'), 'mode', [
                                    ['contains', t('Contains', 'شامل')],
                                    ['exact', t('Exact', 'دقیق')],
                                    ['prefix', t('Prefix', 'پیشوند')],
                                    ['fuzzy', t('Fuzzy', 'تقریبی')],
                                    ['fulltext', t('Full text', 'تمام‌متن')],
                                ])}
                                {select(t('Entry type', 'نوع آیتم'), 'kind', [
                                    ['', t('All', 'همه')],
                                    ['file', t('File', 'فایل')],
                                    ['directory', t('Folder', 'پوشه')],
                                ])}
                                {select(t('Sort', 'مرتب‌سازی'), 'sort', [
                                    ['updated', t('Updated', 'ویرایش')],
                                    ['created', t('Created', 'ایجاد')],
                                    ['name', t('Name', 'نام')],
                                    ['size', t('Size', 'حجم')],
                                    ['id', 'ID'],
                                ])}
                                {select(t('Direction', 'ترتیب'), 'direction', [
                                    ['desc', t('Descending', 'نزولی')],
                                    ['asc', t('Ascending', 'صعودی')],
                                ])}
                            </div>

                            <details open className="min-w-0 rounded-lg border border-border/75 bg-card/60 px-3 py-2">
                                <summary className="flex cursor-pointer list-none items-center gap-2 text-sm font-medium">
                                    <SlidersHorizontal
                                        className="size-4 shrink-0 text-muted-foreground"
                                        aria-hidden="true"
                                    />
                                    <span>{t('Advanced filters', 'فیلترهای پیشرفته')}</span>
                                </summary>
                                <div className="mt-3 space-y-3 border-t border-border/60 pt-3">
                                    <div className="space-y-2">
                                        <p className="text-[11px] font-medium tracking-wide text-muted-foreground">
                                            {t('File & content', 'فایل و محتوا')}
                                        </p>
                                        <div className="grid gap-2.5 sm:grid-cols-2">
                                            {input(t('Extension', 'پسوند'), 'extension')}
                                            {input('MIME', 'mime')}
                                            {input(t('Description', 'توضیحات'), 'description')}
                                            <div className="block min-w-0 space-y-1 text-xs">
                                                <span className="font-medium text-muted-foreground">
                                                    {t('Favorites', 'علاقه‌مندی‌ها')}
                                                </span>
                                                <AppSelect
                                                    aria-label={t('Favorites', 'علاقه‌مندی‌ها')}
                                                    size="sm"
                                                    className="h-8 text-xs"
                                                    value={
                                                        definition.favorite == null ? '' : String(definition.favorite)
                                                    }
                                                    onValueChange={(nextValue) =>
                                                        put(
                                                            'favorite',
                                                            nextValue === '' ? undefined : nextValue === 'true',
                                                        )
                                                    }
                                                    options={[
                                                        { value: '', label: t('Any', 'همه') },
                                                        {
                                                            value: 'true',
                                                            label: t('Favorites only', 'فقط علاقه‌مندی‌ها'),
                                                        },
                                                        {
                                                            value: 'false',
                                                            label: t('Not favorites', 'غیرعلاقه‌مندی‌ها'),
                                                        },
                                                    ]}
                                                />
                                            </div>
                                        </div>
                                    </div>

                                    <div className="space-y-2 border-t border-border/50 pt-2.5">
                                        <p className="text-[11px] font-medium tracking-wide text-muted-foreground">
                                            {t('Size & dates', 'حجم و تاریخ')}
                                        </p>
                                        <div className="grid gap-2.5 sm:grid-cols-2">
                                            {numeric(t('Min bytes', 'حداقل بایت'), 'min_size')}
                                            {numeric(t('Max bytes', 'حداکثر بایت'), 'max_size')}
                                            {date(t('Created from (UTC)', 'ایجاد از (UTC)'), 'created_after')}
                                            {date(t('Created through (UTC)', 'ایجاد تا (UTC)'), 'created_before')}
                                            {date(t('Updated from (UTC)', 'ویرایش از (UTC)'), 'updated_after')}
                                            {date(t('Updated through (UTC)', 'ویرایش تا (UTC)'), 'updated_before')}
                                        </div>
                                    </div>

                                    <div className="space-y-2 border-t border-border/50 pt-2.5">
                                        <p className="text-[11px] font-medium tracking-wide text-muted-foreground">
                                            {t('Location & metadata', 'مکان و فراداده')}
                                        </p>
                                        <div className="grid gap-2.5 sm:grid-cols-2">
                                            {numeric(t('Folder ID', 'شناسه پوشه'), 'directory')}
                                            {numeric(t('Connection ID', 'شناسه اتصال'), 'connection')}
                                            {select(t('Provider', 'ارائه‌دهنده'), 'provider', [
                                                ['', t('Any', 'همه')],
                                                ['telegram', 'Telegram'],
                                            ])}
                                            {select(t('Encryption', 'رمزنگاری'), 'encryption', [
                                                ['', t('Any', 'همه')],
                                                ['not_managed', t('Not managed', 'مدیریت‌نشده')],
                                            ])}
                                            {input(t('Metadata key', 'کلید فراداده'), 'metadata_key')}
                                            {input(t('Metadata value', 'مقدار فراداده'), 'metadata_value')}
                                        </div>
                                        <div className="flex flex-wrap items-center gap-5 pt-1 text-xs">
                                            <label className="flex cursor-pointer items-center gap-2">
                                                <Switch
                                                    checked={definition.subtree ?? false}
                                                    onCheckedChange={(checked) => put('subtree', Boolean(checked))}
                                                    aria-label={t('Include subfolders', 'شامل زیرپوشه‌ها')}
                                                />
                                                {t('Include subfolders', 'شامل زیرپوشه‌ها')}
                                            </label>
                                            <label className="flex cursor-pointer items-center gap-2">
                                                <Switch
                                                    checked={definition.trash ?? false}
                                                    onCheckedChange={(checked) => put('trash', Boolean(checked))}
                                                    aria-label={t('Trash only', 'فقط زباله‌دان')}
                                                />
                                                {t('Trash only', 'فقط زباله‌دان')}
                                            </label>
                                        </div>
                                    </div>

                                    <div className="space-y-2 border-t border-border/50 pt-2.5">
                                        <p className="text-[11px] font-medium tracking-wide text-muted-foreground">
                                            {t('Tags', 'برچسب‌ها')}
                                        </p>
                                        <div className="grid gap-2.5 sm:grid-cols-2">
                                            <label className="block min-w-0 space-y-1 text-xs">
                                                <span className="font-medium text-muted-foreground">
                                                    {t('Include tags', 'برچسب‌های شامل')}
                                                </span>
                                                <Input
                                                    className="h-8 text-[13px]"
                                                    aria-label={t('Include tags', 'برچسب‌های شامل')}
                                                    placeholder={t('tag1, tag2…', 'برچسب۱، برچسب۲…')}
                                                    value={includeTagsText}
                                                    onChange={(e) => {
                                                        const raw = e.target.value;
                                                        setIncludeTagsText(raw);
                                                        put('tags', parseTagList(raw));
                                                    }}
                                                />
                                            </label>
                                            <div className="block min-w-0 space-y-1 text-xs">
                                                <span className="font-medium text-muted-foreground">
                                                    {t('Tag match', 'تطبیق برچسب')}
                                                </span>
                                                <AppSelect
                                                    aria-label={t('Tag match logic', 'منطق تطبیق برچسب')}
                                                    size="sm"
                                                    className="h-8 text-xs"
                                                    value={definition.tag_mode ?? 'all'}
                                                    onValueChange={(nextValue) =>
                                                        put('tag_mode', nextValue === 'any' ? 'any' : 'all')
                                                    }
                                                    options={[
                                                        {
                                                            value: 'all',
                                                            label: t('All tags (AND)', 'همه برچسب‌ها (AND)'),
                                                        },
                                                        { value: 'any', label: t('Any tag (OR)', 'هر برچسب (OR)') },
                                                    ]}
                                                />
                                            </div>
                                            <label className="block min-w-0 space-y-1 text-xs sm:col-span-2">
                                                <span className="font-medium text-muted-foreground">
                                                    {t('Exclude tags', 'برچسب‌های مستثنا')}
                                                </span>
                                                <Input
                                                    className="h-8 text-[13px]"
                                                    aria-label={t('Exclude tags', 'برچسب‌های مستثنا')}
                                                    placeholder={t('archive, draft…', 'بایگانی، پیش‌نویس…')}
                                                    value={excludeTagsText}
                                                    onChange={(e) => {
                                                        const raw = e.target.value;
                                                        setExcludeTagsText(raw);
                                                        put('exclude_tags', parseTagList(raw));
                                                    }}
                                                />
                                            </label>
                                        </div>
                                    </div>
                                </div>
                            </details>

                            <ConditionEditor
                                key={conditionReset}
                                value={definition.conditions}
                                onApply={(value) => put('conditions', value)}
                                locale={locale}
                            />
                        </div>
                        <SheetFooter className="flex-row items-center justify-between gap-2 border-t border-border/70 px-4 py-3">
                            <Button type="button" variant="ghost" size="sm" onClick={resetAllFilters}>
                                <RotateCcw aria-hidden="true" />
                                {t('Reset filters', 'پاک کردن فیلترها')}
                            </Button>
                            <Button type="button" size="sm" onClick={() => setFiltersOpen(false)}>
                                {t('Done', 'انجام شد')}
                            </Button>
                        </SheetFooter>
                    </SheetContent>
                </Sheet>
                {aiOpen && <AiOrganizationPanel onOrganized={() => setRevision((v) => v + 1)} />}
                {savedOpen && (
                    <section
                        className="space-y-3 rounded-xl border border-border/75 bg-card p-3.5 shadow-xs"
                        aria-label={t('Saved searches & smart folders', 'جست‌وجوهای ذخیره‌شده و پوشه‌های هوشمند')}
                    >
                        <div>
                            <h2 className="font-semibold">
                                {t('Saved searches & smart folders', 'جست‌وجوهای ذخیره‌شده و پوشه‌های هوشمند')}
                            </h2>
                            <p className="text-sm text-muted-foreground">
                                {t(
                                    'Save the current query and filters to reuse later.',
                                    'جست‌وجو و فیلترهای فعلی را برای استفاده مجدد ذخیره کنید.',
                                )}
                            </p>
                        </div>
                        <form
                            className="space-y-3"
                            onSubmit={(e) => {
                                e.preventDefault();
                                void save();
                            }}
                        >
                            <ChoiceCardGroup label={t('Saved view type', 'نوع نما')} columns={2}>
                                <ChoiceCard
                                    testId="saved-kind-search"
                                    selected={savedKind === 'search'}
                                    disabled={saving || savedLoading}
                                    icon={SearchIcon}
                                    tone="indigo"
                                    title={t('Saved search', 'جست‌وجوی ذخیره‌شده')}
                                    description={t(
                                        'Re-run these filters anytime from your list.',
                                        'اجرای سریع همین فیلترها در هر زمان.',
                                    )}
                                    onSelect={() => setSavedKind('search')}
                                />
                                <ChoiceCard
                                    testId="saved-kind-smart-folder"
                                    selected={savedKind === 'smart_folder'}
                                    disabled={saving || savedLoading}
                                    icon={FolderSearch}
                                    tone="amber"
                                    title={t('Smart folder', 'پوشه هوشمند')}
                                    description={t(
                                        'Pin as a dynamic virtual folder matching these rules.',
                                        'پین به عنوان یک پوشه پویا بر اساس این شروط.',
                                    )}
                                    onSelect={() => setSavedKind('smart_folder')}
                                />
                            </ChoiceCardGroup>
                            <div className="flex flex-wrap items-center gap-2">
                                <Input
                                    aria-label={t('Saved view name', 'نام نمای ذخیره‌شده')}
                                    placeholder={t('View name', 'نام نما')}
                                    required
                                    maxLength={120}
                                    className="min-w-48 flex-1"
                                    value={name}
                                    disabled={saving || savedLoading}
                                    onChange={(e) => setName(e.target.value)}
                                />
                                <Button type="submit" size="sm" disabled={saving || savedLoading || !name.trim()}>
                                    {editing
                                        ? t('Update saved view', 'به‌روزرسانی نما')
                                        : t('Save current filters', 'ذخیره فیلترها')}
                                </Button>
                                {editing && (
                                    <Button
                                        variant="ghost"
                                        size="sm"
                                        type="button"
                                        disabled={saving}
                                        onClick={() => {
                                            setEditing(null);
                                            setName('');
                                        }}
                                    >
                                        {t('Cancel edit', 'لغو ویرایش')}
                                    </Button>
                                )}
                            </div>
                        </form>
                        {savedError && (
                            <div
                                role="alert"
                                className="flex flex-wrap items-center justify-between gap-2 text-sm text-danger-text"
                            >
                                {t('Saved view operation failed.', 'عملیات نمای ذخیره‌شده ناموفق بود.')}
                                <Button
                                    variant="outline"
                                    size="sm"
                                    disabled={saving || savedLoading}
                                    onClick={() => setSavedRevision((v) => v + 1)}
                                >
                                    {t('Reload saved views', 'بارگذاری مجدد نماها')}
                                </Button>
                            </div>
                        )}
                        {savedNotice && (
                            <p role="status" className="text-sm text-muted-foreground">
                                {savedNotice}
                            </p>
                        )}
                        {showSavedLoading ? (
                            <div className="flex items-center gap-3 p-3">
                                <Skeleton className="size-6" />
                                <Skeleton className="h-3 w-1/3" />
                            </div>
                        ) : !savedLoading && saved.length === 0 && !savedError ? (
                            <p className="text-sm text-muted-foreground">
                                {t('No saved views yet.', 'هنوز نمایی ذخیره نشده است.')}
                            </p>
                        ) : null}
                        <ul className="divide-y rounded-xl border empty:hidden">
                            {saved.map((item) => (
                                <li key={item.id} className="flex flex-wrap items-center gap-2 p-2">
                                    <Button
                                        variant="ghost"
                                        size="sm"
                                        disabled={saving}
                                        className="min-w-0 flex-1 justify-start whitespace-normal wrap-anywhere text-start"
                                        onClick={() => {
                                            change(item.definition);
                                            setIncludeTagsText(item.definition.tags?.join(', ') ?? '');
                                            setExcludeTagsText(item.definition.exclude_tags?.join(', ') ?? '');
                                            setConditionReset((v) => v + 1);
                                            setEditing(null);
                                            setName('');
                                            setConfirmId(null);
                                        }}
                                    >
                                        <IconBadge
                                            icon={item.kind === 'smart_folder' ? FolderSearch : Bookmark}
                                            tone={item.kind === 'smart_folder' ? 'violet' : 'sky'}
                                            size="xs"
                                        />
                                        <span className="min-w-0 wrap-anywhere">{item.name}</span>
                                    </Button>
                                    <Badge variant="outline">
                                        {item.kind === 'smart_folder'
                                            ? t('Smart folder', 'پوشه هوشمند')
                                            : t('Search', 'جست‌وجو')}
                                    </Badge>
                                    <Button
                                        variant="ghost"
                                        size="sm"
                                        disabled={saving}
                                        onClick={() => {
                                            change(item.definition);
                                            setIncludeTagsText(item.definition.tags?.join(', ') ?? '');
                                            setExcludeTagsText(item.definition.exclude_tags?.join(', ') ?? '');
                                            setConditionReset((v) => v + 1);
                                            setEditing(item.id);
                                            setName(item.name);
                                            setSavedKind(item.kind);
                                            setConfirmId(null);
                                        }}
                                    >
                                        {t('Edit', 'ویرایش')}
                                    </Button>
                                    {confirmId === item.id ? (
                                        <>
                                            <Button
                                                variant="destructive"
                                                size="sm"
                                                disabled={saving}
                                                onClick={() => void remove(item.id)}
                                            >
                                                {t('Confirm delete', 'تأیید حذف')}
                                            </Button>
                                            <Button
                                                variant="ghost"
                                                size="sm"
                                                disabled={saving}
                                                onClick={() => setConfirmId(null)}
                                            >
                                                {t('Cancel', 'انصراف')}
                                            </Button>
                                        </>
                                    ) : (
                                        <Button
                                            variant="ghost"
                                            size="sm"
                                            disabled={saving}
                                            aria-label={t('Delete saved view', 'حذف نما') + ': ' + item.name}
                                            onClick={() => setConfirmId(item.id)}
                                        >
                                            {t('Delete', 'حذف')}
                                        </Button>
                                    )}
                                </li>
                            ))}
                        </ul>
                    </section>
                )}
                <section
                    className="rounded-xl border border-border/75 bg-card shadow-xs"
                    aria-busy={busy}
                    aria-label={t('Results', 'نتایج')}
                >
                    <div aria-live="polite" className="border-b px-3 py-3 text-sm font-medium">
                        {busy
                            ? t('Searching…', 'در حال جست‌وجو…')
                            : error
                              ? t('Search failed or filters are invalid.', 'جست‌وجو ناموفق بود یا فیلتر نامعتبر است.')
                              : page.data.length === 0
                                ? t('No matching entries', 'نتیجه‌ای یافت نشد')
                                : t('Results on this page: ', 'نتایج این صفحه: ') + page.data.length}
                    </div>
                    {error && (
                        <div className="p-3">
                            <Button
                                size="sm"
                                variant="outline"
                                onClick={() => {
                                    setBusy(true);
                                    setRevision((v) => v + 1);
                                }}
                            >
                                {t('Retry', 'تلاش مجدد')}
                            </Button>
                        </div>
                    )}
                    {showLoading && (
                        <div className="divide-y divide-border/60">
                            {Array.from({ length: 3 }, (_, i) => {
                                const titleWidths = ['w-2/5', 'w-1/3', 'w-1/2'];
                                const subWidths = ['w-1/4', 'w-1/5', 'w-1/3'];
                                return (
                                    <div key={i} className="flex items-center gap-3 px-3 py-2.5">
                                        <Skeleton className="size-7 shrink-0 rounded-md" />
                                        <div className="flex-1 space-y-1.5">
                                            <Skeleton className={'h-3 ' + titleWidths[i]} />
                                            <Skeleton className={'h-2 ' + subWidths[i]} />
                                        </div>
                                    </div>
                                );
                            })}
                        </div>
                    )}
                    {!busy && !showLoading && !error && !page.data.length && (
                        <div className="content-arrive p-8 text-center text-sm text-muted-foreground">
                            <IconBadge icon={SearchIcon} tone="indigo" size="lg" className="mx-auto mb-2.5" />
                            <p>
                                {t(
                                    'Try another name or adjust the filters.',
                                    'نام دیگری امتحان کنید یا فیلترها را تغییر دهید.',
                                )}
                            </p>
                        </div>
                    )}
                    <ul
                        inert={busy || showLoading}
                        data-updating={busy}
                        ref={resultRef}
                        className="content-arrive divide-y transition-opacity duration-200 data-[updating=true]:opacity-60"
                        onKeyDown={(e) => {
                            if (!['ArrowDown', 'ArrowUp', 'Escape'].includes(e.key)) return;
                            e.preventDefault();
                            if (e.key === 'Escape') {
                                queryRef.current?.focus();
                                return;
                            }
                            const links = Array.from(e.currentTarget.querySelectorAll('a'));
                            const i = links.indexOf(document.activeElement as HTMLAnchorElement);
                            links[i + (e.key === 'ArrowDown' ? 1 : -1)]?.focus();
                        }}
                    >
                        {!showLoading &&
                            page.data.map((item) => {
                                const target = new URLSearchParams();
                                const folder = item.kind === 'directory' && !item.trashed ? item.id : item.directory_id;
                                if (folder) target.set('directory', folder);
                                if (item.trashed) target.set('trash', '1');
                                return (
                                    <li key={item.kind + ':' + item.id}>
                                        <Link
                                            className="flex min-w-0 items-center gap-3 p-3 hover:bg-muted/50 focus-visible:outline-2 focus-visible:outline-ring"
                                            href={'/files' + (target.size ? '?' + target : '')}
                                        >
                                            <CatalogIcon kind={item.kind} mime={item.mime_type} />
                                            <div className="min-w-0 flex-1">
                                                <span className="block font-medium wrap-anywhere" dir="auto">
                                                    {item.name}
                                                </span>
                                                <span className="block text-xs text-muted-foreground wrap-anywhere">
                                                    {item.mime_type ?? t('Folder', 'پوشه')}
                                                    {item.size_bytes !== null ? ' · ' + item.size_bytes + ' B' : ''}
                                                    {item.original_name && item.original_name !== item.name
                                                        ? ' · ' + item.original_name
                                                        : ''}
                                                </span>
                                            </div>
                                            {item.trashed && <Badge variant="outline">{t('Trash', 'زباله‌دان')}</Badge>}
                                            <ChevronRight
                                                className="size-4 shrink-0 text-muted-foreground rtl:rotate-180"
                                                aria-hidden="true"
                                            />
                                        </Link>
                                    </li>
                                );
                            })}
                    </ul>
                    <nav
                        className="flex items-center justify-end gap-2 border-t p-3"
                        aria-label={t('Pagination', 'صفحه‌بندی')}
                    >
                        <button
                            className={button}
                            disabled={busy || history.length === 0}
                            onClick={() => {
                                pageTo(history[history.length - 1]);
                                setHistory(history.slice(0, -1));
                            }}
                        >
                            {t('Previous', 'قبلی')}
                        </button>
                        <button
                            className={button}
                            disabled={busy || !page.next_cursor}
                            onClick={() => {
                                setHistory([...history, cursor]);
                                pageTo(page.next_cursor);
                            }}
                        >
                            {t('Next', 'بعدی')}
                        </button>
                    </nav>
                </section>
            </div>
        </main>
    );
}
