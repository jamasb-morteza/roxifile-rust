import { toast } from '@ui-sdk/react/toast';
import { Bot, Check, Plus, Radio, RefreshCw, Search, UserRound, Users } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import type { TelegramConnectionItem, TelegramDriveItem } from '@/components/account/TelegramConnectionsSection';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { Switch } from '@/components/ui/switch';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';

type DialogOption = {
    is_bot?: boolean;
    token?: string;
    peer_kind: string;
    external_chat_id: string;
    title: string;
    username: string | null;
};
type DialogPage = {
    recipient_tokens?: Record<string, string>;
    data: DialogOption[];
    offset: number;
    has_more: boolean;
};
type DestinationMode = 'auto' | 'pick' | 'saved' | 'bot';

export function TelegramDriveDestination({
    connection,
    drives,
    justConnected,
    hasDefault,
    onBusy,
    onAdded,
}: {
    connection: TelegramConnectionItem;
    drives: TelegramDriveItem[];
    justConnected?: boolean;
    hasDefault: boolean;
    onBusy: (busy: boolean) => void;
    onAdded: () => void;
}) {
    const t = useAccountText();
    const locale = useLocale();
    const [mode, setMode] = useState<DestinationMode>(connection.kind === 'bot' ? 'bot' : 'auto');
    const [kind, setKind] = useState<'channel' | 'group'>('channel');
    const [title, setTitle] = useState('');
    const [about, setAbout] = useState('');
    const [savedName, setSavedName] = useState('');
    const [botChatId, setBotChatId] = useState('');
    const [makeDefault, setMakeDefault] = useState(!hasDefault);
    const [query, setQuery] = useState('');
    const [results, setResults] = useState<{ chats: DialogOption[]; query: string; next?: number }>();
    const [selected, setSelected] = useState<DialogOption>();
    const [confirmed, setConfirmed] = useState(false);
    const recipient = mode === 'pick' && selected?.peer_kind === 'user' ? selected : undefined;
    const [loading, setLoading] = useState(false);
    const [saving, setSaving] = useState(false);
    const [error, setError] = useState('');
    const request = useRef<AbortController | null>(null);
    const base = `/account/telegram-connections/${connection.id}`;
    const saved = drives.find((drive) => drive.destination_kind === 'saved_messages');
    const existing = (chatId: string) => drives.some((drive) => drive.destination_chat_id === chatId);
    const normalized = query.trim().toLowerCase().replace(/^@/, '');
    const visible = results?.chats.filter(
        (chat) =>
            !normalized ||
            results.query === query.trim() ||
            chat.title.toLowerCase().includes(normalized) ||
            chat.external_chat_id.includes(normalized) ||
            chat.username?.toLowerCase().includes(normalized),
    );
    useEffect(() => () => request.current?.abort(), []);

    async function loadChats(search: string, offset = 0) {
        request.current?.abort();
        const controller = new AbortController();
        request.current = controller;
        setLoading(true);
        setError('');
        if (!offset) {
            setSelected(undefined);
            setConfirmed(false);
        }
        try {
            const params = new URLSearchParams({ drive_recipients: 'true', limit: '200', offset: String(offset) });
            if (search) params.set('q', search);
            const page = await json<DialogPage>(`${base}/dialogs?${params}`, { signal: controller.signal });
            if (controller.signal.aborted) return;
            const chats = page.data.flatMap<DialogOption>((chat) => {
                if (chat.peer_kind === 'channel' || chat.peer_kind === 'chat') return [chat];
                const token = page.recipient_tokens?.[chat.external_chat_id];
                if (chat.peer_kind !== 'user' || typeof chat.is_bot !== 'boolean' || !token) return [];
                return [{ ...chat, token }];
            });
            setResults((prev) => ({
                chats: offset && prev ? [...prev.chats, ...chats] : chats,
                query: search,
                next: page.has_more && page.data.length ? page.offset + page.data.length : undefined,
            }));
        } catch (err) {
            if (!controller.signal.aborted) setError(errorLabel(err, locale));
        } finally {
            if (!controller.signal.aborted) setLoading(false);
        }
    }

    function chooseMode(next: string | null) {
        if (next !== 'pick' && next !== 'saved' && next !== 'auto') return;
        setError('');
        setMode(next);
        setSelected(undefined);
        setConfirmed(false);
        if (next === 'pick' && !results && !loading) void loadChats(query.trim());
        if (next !== 'pick') {
            request.current?.abort();
            setLoading(false);
        }
    }

    const canSubmit =
        mode === 'pick'
            ? selected && !loading && !existing(selected.external_chat_id) && (!recipient || confirmed)
            : mode === 'saved'
              ? !saved
              : mode === 'bot'
                ? title.trim() && botChatId.trim() && !existing(botChatId.trim())
                : title.trim();

    async function addDrive() {
        if (!canSubmit || saving) return;
        setError('');
        setSaving(true);
        onBusy(true);
        try {
            if (mode === 'auto') {
                await mutate(`${base}/destinations/create`, 'POST', {
                    destination_kind: kind,
                    title: title.trim(),
                    about: about.trim(),
                    bind_as_destination: makeDefault,
                });
            } else {
                const destination =
                    mode === 'saved'
                        ? {
                              label: savedName.trim() || t('Saved Messages', 'پیام‌های ذخیره‌شده'),
                              destination_kind: 'saved_messages',
                          }
                        : mode === 'pick' && selected
                          ? {
                                label: Array.from(selected.title).slice(0, 120).join(''),
                                destination_kind: recipient
                                    ? recipient.is_bot
                                        ? 'bot_chat'
                                        : 'private_chat'
                                    : selected.peer_kind === 'chat'
                                      ? 'group'
                                      : 'channel',
                                ...(recipient
                                    ? { recipient_token: recipient.token, recipient_confirmed: confirmed }
                                    : {}),
                                destination_chat_id: selected.external_chat_id,
                                destination_title: selected.title,
                            }
                          : {
                                label: title.trim(),
                                destination_kind: kind,
                                destination_chat_id: botChatId.trim(),
                            };
                await mutate(`${base}/drives`, 'POST', { ...destination, is_default: recipient ? false : makeDefault });
            }
            toast.success(t('Telegram drive added.', 'درایو تلگرام اضافه شد.'));
            onAdded();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setSaving(false);
            onBusy(false);
        }
    }

    return (
        <div className="space-y-4">
            {justConnected && drives.length > 0 && (
                <p role="status" className="rounded-lg bg-muted/50 p-3 text-sm">
                    {t(
                        'Connected. You can finish now or add another drive.',
                        'اتصال برقرار شد. می‌توانید کار را تمام کنید یا یک درایو دیگر اضافه کنید.',
                    )}{' '}
                    {t('Available drives', 'درایوهای موجود')} ·{' '}
                    <bdi>{drives.map((drive) => drive.label).join(t(', ', '، '))}</bdi>
                </p>
            )}
            {connection.kind === 'personal' && (
                <SegmentedControl
                    aria-label={t('Drive source', 'منبع درایو')}
                    value={mode}
                    className="flex w-full"
                    onValueChange={chooseMode}
                >
                    <SegmentedControlItem
                        disabled={saving}
                        value="auto"
                        className="flex-1 px-1.5 py-2"
                        data-tg-drive-mode="auto"
                    >
                        {t('Create new', 'ساخت جدید')}
                    </SegmentedControlItem>
                    <SegmentedControlItem
                        disabled={saving}
                        value="pick"
                        className="flex-1 px-1.5 py-2"
                        data-tg-drive-mode="pick"
                    >
                        {t('Existing chat', 'چت موجود')}
                    </SegmentedControlItem>
                    <SegmentedControlItem
                        disabled={saving}
                        value="saved"
                        className="flex-1 px-1.5 py-2"
                        data-tg-drive-mode="saved"
                    >
                        {t('Saved Messages', 'پیام‌های ذخیره‌شده')}
                    </SegmentedControlItem>
                </SegmentedControl>
            )}
            {(mode === 'auto' || mode === 'bot') && (
                <div className="space-y-3">
                    {mode === 'bot' && (
                        <p className="text-xs text-muted-foreground">
                            {t(
                                'Choose a channel or group where this bot can send files.',
                                'کانال یا گروهی را انتخاب کنید که ربات در آن اجازهٔ ارسال فایل دارد.',
                            )}
                        </p>
                    )}
                    <div className="flex flex-wrap gap-2" role="group" aria-label={t('Destination type', 'نوع مقصد')}>
                        <Button
                            variant={kind === 'channel' ? 'default' : 'outline'}
                            aria-pressed={kind === 'channel'}
                            size="sm"
                            className="flex-1 text-xs"
                            onClick={() => setKind('channel')}
                        >
                            <Radio />
                            {mode === 'auto' ? t('Private channel', 'کانال خصوصی') : t('Channel', 'کانال')}
                        </Button>
                        <Button
                            variant={kind === 'group' ? 'default' : 'outline'}
                            aria-pressed={kind === 'group'}
                            size="sm"
                            className="flex-1 text-xs"
                            onClick={() => setKind('group')}
                        >
                            <Users />
                            {mode === 'auto' ? t('Private group', 'گروه خصوصی') : t('Group', 'گروه')}
                        </Button>
                    </div>
                    <div className="grid gap-3 sm:grid-cols-2">
                        <div className="space-y-1.5">
                            <Label htmlFor="sn-tg-auto-title">{t('Drive name', 'نام درایو')}</Label>
                            <Input
                                id="sn-tg-auto-title"
                                value={title}
                                onChange={(event) => setTitle(event.target.value)}
                                placeholder={t('e.g. Archive', 'مثلاً آرشیو شخصی')}
                                maxLength={120}
                                required
                            />
                        </div>
                        {mode === 'auto' ? (
                            <div className="space-y-1.5">
                                <Label htmlFor="sn-tg-auto-about">
                                    {t('Description (optional)', 'توضیحات (اختیاری)')}
                                </Label>
                                <Input
                                    id="sn-tg-auto-about"
                                    value={about}
                                    onChange={(event) => setAbout(event.target.value)}
                                    maxLength={255}
                                />
                            </div>
                        ) : (
                            <div className="space-y-1.5">
                                <Label htmlFor="sn-tg-bot-chat-id">{t('Chat ID', 'شناسهٔ عددی چت')}</Label>
                                <Input
                                    id="sn-tg-bot-chat-id"
                                    dir="ltr"
                                    value={botChatId}
                                    onChange={(event) => setBotChatId(event.target.value)}
                                    placeholder="-1001234567890"
                                    required
                                />
                                {existing(botChatId.trim()) && (
                                    <p className="text-xs text-muted-foreground">
                                        {t('Already added', 'قبلاً اضافه شده')}
                                    </p>
                                )}
                            </div>
                        )}
                    </div>
                </div>
            )}
            {mode === 'pick' && (
                <div className="space-y-2">
                    <div className="flex items-center gap-2">
                        <Input
                            type="search"
                            value={query}
                            className="min-w-0 flex-1"
                            aria-label={t('Search Telegram chats', 'جست‌وجو در چت‌های تلگرام')}
                            placeholder={t('Person, bot, channel or group', 'شخص، ربات، کانال یا گروه')}
                            onChange={(event) => {
                                setQuery(event.target.value);
                                setConfirmed(false);
                                setSelected(undefined);
                            }}
                            onKeyDown={(event) => {
                                if (event.key === 'Enter' && !loading) void loadChats(query.trim());
                            }}
                        />
                        <Button
                            size="sm"
                            variant="outline"
                            loading={loading}
                            onClick={() => void loadChats(query.trim())}
                        >
                            {query.trim() ? <Search /> : <RefreshCw />}
                            {query.trim() ? t('Search', 'جست‌وجو') : t('Refresh', 'تازه‌سازی')}
                        </Button>
                    </div>
                    <div className="max-h-56 space-y-1 overflow-y-auto">
                        {visible?.map((chat) => {
                            const added = existing(chat.external_chat_id);
                            const chosen = chat.external_chat_id === selected?.external_chat_id;
                            const direct = chat.peer_kind === 'user';
                            const Icon = direct
                                ? chat.is_bot
                                    ? Bot
                                    : UserRound
                                : chat.peer_kind === 'chat'
                                  ? Users
                                  : Radio;
                            return (
                                <button
                                    key={chat.external_chat_id}
                                    type="button"
                                    data-drive-chat={chat.external_chat_id}
                                    disabled={added || loading || saving}
                                    aria-pressed={chosen}
                                    onClick={() => {
                                        setSelected(chat);
                                        setConfirmed(false);
                                    }}
                                    className="flex w-full items-center gap-2 rounded-lg border p-2.5 text-start text-xs hover:bg-accent/40 focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring disabled:opacity-65 aria-pressed:border-primary aria-pressed:bg-primary/5"
                                >
                                    <Icon className="size-4 shrink-0" />
                                    <span className="grid min-w-0 flex-1 gap-0.5">
                                        <bdi className="truncate font-medium">{chat.title}</bdi>
                                        {direct && (
                                            <bdi dir="ltr" className="truncate text-muted-foreground">
                                                {chat.username && `@${chat.username} · `}
                                                {chat.external_chat_id}
                                            </bdi>
                                        )}
                                    </span>
                                    {added
                                        ? t('Already added', 'قبلاً اضافه شده')
                                        : direct
                                          ? chat.is_bot
                                              ? t('Bot chat', 'چت با ربات')
                                              : t('Private chat', 'چت خصوصی')
                                          : chat.peer_kind === 'chat'
                                            ? t('Group', 'گروه')
                                            : t('Channel', 'کانال')}
                                    {chosen && <Check className="size-4 shrink-0 text-primary" />}
                                </button>
                            );
                        })}
                        {!loading && visible?.length === 0 && (
                            <p className="p-2 text-xs text-muted-foreground">
                                {t('No matching chats found.', 'گفت‌وگویی پیدا نشد.')}
                            </p>
                        )}
                        {results?.next !== undefined && (
                            <Button
                                size="sm"
                                variant="ghost"
                                className="w-full"
                                disabled={loading}
                                onClick={() => void loadChats(results.query, results.next)}
                            >
                                {t('Load more chats', 'نمایش چت‌های بیشتر')}
                            </Button>
                        )}
                    </div>
                    {recipient ? (
                        <div className="space-y-2 rounded-lg border border-amber-500/35 bg-amber-500/5 p-3 text-xs leading-5">
                            <p className="flex flex-wrap items-center gap-x-2 font-semibold">
                                {recipient.is_bot ? t('Recipient bot', 'ربات گیرنده') : t('Recipient', 'گیرنده')}
                                <bdi className="break-all">{recipient.title}</bdi>
                                {recipient.username && (
                                    <bdi dir="ltr" className="break-all">
                                        @{recipient.username}
                                    </bdi>
                                )}
                                <bdi dir="ltr" className="font-mono">
                                    {recipient.external_chat_id}
                                </bdi>
                            </p>
                            <p>
                                {t(
                                    'This drive is available only when you select it manually for an upload.',
                                    'برای هر بار آپلود باید این درایو را دستی انتخاب کنید.',
                                )}
                            </p>
                            <label className="flex cursor-pointer items-start gap-2">
                                <input
                                    type="checkbox"
                                    id="sn-tg-confirm-recipient"
                                    checked={confirmed}
                                    disabled={saving}
                                    onChange={(event) => setConfirmed(event.target.checked)}
                                    className="mt-0.5 size-4 shrink-0 accent-primary"
                                />
                                <span>
                                    {t(
                                        'I confirm the name and ID above. This recipient can see and save all files I upload to this drive.',
                                        'نام و شناسهٔ بالا را تأیید می‌کنم و می‌دانم گیرنده می‌تواند همهٔ فایل‌هایی را که روی این درایو آپلود می‌کنم ببیند و ذخیره کند.',
                                    )}
                                </span>
                            </label>
                        </div>
                    ) : (
                        selected && (
                            <p className="text-xs text-muted-foreground">
                                {t(
                                    'Members of this chat may see the files you upload.',
                                    'اعضای این گفت‌وگو ممکن است فایل‌های آپلودی شما را ببینند.',
                                )}
                            </p>
                        )
                    )}
                </div>
            )}
            {mode === 'saved' &&
                (saved ? (
                    <p role="status" className="text-sm text-muted-foreground">
                        {t(
                            'Saved Messages is already a drive on this connection.',
                            'پیام‌های ذخیره‌شده قبلاً به این اتصال اضافه شده است.',
                        )}{' '}
                        <bdi>{saved.label}</bdi>
                    </p>
                ) : (
                    <div className="space-y-1.5">
                        <Label htmlFor="sn-tg-saved-label">{t('Drive name (optional)', 'نام درایو (اختیاری)')}</Label>
                        <Input
                            id="sn-tg-saved-label"
                            value={savedName}
                            onChange={(event) => setSavedName(event.target.value)}
                            placeholder={t('Saved Messages', 'پیام‌های ذخیره‌شده')}
                            maxLength={120}
                        />
                    </div>
                ))}
            {error && (
                <p role="alert" className="text-sm text-danger-text">
                    {error}
                </p>
            )}
            {!(mode === 'saved' && saved) && (
                <>
                    {hasDefault && !recipient && (
                        <div className="flex items-center justify-between gap-3">
                            <Label htmlFor="sn-tg-default" className="text-xs">
                                {t('Use as default upload drive', 'درایو پیش‌فرض برای آپلود')}
                            </Label>
                            <Switch id="sn-tg-default" checked={makeDefault} onCheckedChange={setMakeDefault} />
                        </div>
                    )}
                    <Button
                        type="button"
                        className="w-full"
                        data-tg-add-destination
                        loading={saving}
                        disabled={!canSubmit}
                        onClick={() => void addDrive()}
                    >
                        <Plus />
                        {mode === 'auto'
                            ? kind === 'channel'
                                ? t('Create channel and add drive', 'ساخت کانال و افزودن درایو')
                                : t('Create group and add drive', 'ساخت گروه و افزودن درایو')
                            : t('Add drive', 'افزودن درایو')}
                    </Button>
                </>
            )}
        </div>
    );
}
