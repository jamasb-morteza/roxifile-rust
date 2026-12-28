import { Link } from '@inertiajs/react';
import { toast } from '@ui-sdk/react/toast';
import { Bot, LogIn, UserRound } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import type { TelegramConnectionItem } from '@/components/account/TelegramConnectionsSection';
import { TelegramManagedTierBanner } from '@/components/telegram/TelegramTrustDisclosures';
import { Button } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { AppSelect } from '@/components/ui/select';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';

type ProxyOption = { id: string; name: string; scheme: string; host: string; port: number; enabled: boolean };

export function NewTelegramConnection({
    first,
    directLoginAllowed,
    onUseManaged,
    onBusy,
    onCreated,
}: {
    first: boolean;
    directLoginAllowed?: boolean;
    onUseManaged?: () => void;
    onBusy: (busy: boolean) => void;
    onCreated: (connection: TelegramConnectionItem) => void;
}) {
    const t = useAccountText();
    const locale = useLocale();
    const [bot, setBot] = useState(false);
    const [name, setName] = useState('');
    const [destination, setDestination] = useState('channel');
    const [chatId, setChatId] = useState('');
    const [proxies, setProxies] = useState<ProxyOption[]>();
    const [proxyId, setProxyId] = useState('');
    const [saving, setSaving] = useState(false);
    const [error, setError] = useState('');
    const proxyRequired = directLoginAllowed === false;
    useEffect(() => {
        const controller = new AbortController();
        void json<{ data: ProxyOption[] }>('/account/proxies', { signal: controller.signal })
            .then(({ data }) => {
                if (!controller.signal.aborted) setProxies(data.filter((proxy) => proxy.enabled));
            })
            .catch(() => {
                if (!controller.signal.aborted) setProxies([]);
            });
        return () => controller.abort();
    }, []);

    const canCreate = (!bot || Boolean(chatId.trim())) && (!proxyRequired || Boolean(proxyId));
    async function create() {
        if (!canCreate || saving) return;
        setError('');
        setSaving(true);
        onBusy(true);
        try {
            const connection = await mutate<TelegramConnectionItem>('/account/telegram-connections', 'POST', {
                kind: bot ? 'bot' : 'personal',
                label: name.trim() || (bot ? t('Telegram Bot', 'ربات تلگرام') : t('My Telegram', 'تلگرام من')),
                destination_kind: bot ? destination : 'saved_messages',
                ...(bot && { destination_chat_id: chatId.trim() }),
                ...(proxyId && { proxy_ids: [proxyId] }),
                is_default: first,
            });
            toast.success(t('Connection created. Sign in to continue.', 'اتصال ساخته شد. برای ادامه وارد شوید.'));
            onCreated(connection);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setSaving(false);
            onBusy(false);
        }
    }

    return (
        <div className="space-y-4">
            <div className="space-y-2.5" data-telegram-access-picker>
                <TelegramManagedTierBanner locale={locale} onSelectManaged={onUseManaged} />
                <ChoiceCardGroup label={t('Connection type', 'نوع اتصال')}>
                    <ChoiceCard
                        selected={bot}
                        onSelect={() => setBot(true)}
                        data-telegram-tier="bot"
                        title={t('Telegram bot', 'ربات تلگرام')}
                        badge={t('Tier 2 · Scoped', 'سطح ۲ · محدود')}
                        description={t('Channel/group token from @BotFather', 'توکن کانال/گروه از BotFather')}
                        icon={Bot}
                        tone="violet"
                    />
                    <ChoiceCard
                        selected={!bot}
                        onSelect={() => setBot(false)}
                        data-telegram-tier="personal"
                        title={t('Personal account', 'حساب شخصی')}
                        badge={t('Tier 3 · Full access', 'سطح ۳ · کامل')}
                        description={t('MTProto · QR preferred', 'MTProto · ورود با QR پیشنهاد می‌شود')}
                        icon={UserRound}
                        tone="sky"
                    />
                </ChoiceCardGroup>
            </div>
            <div className="space-y-1.5">
                <Label htmlFor="sn-tg-new-label">{t('Connection name (optional)', 'نام اتصال (اختیاری)')}</Label>
                <Input
                    id="sn-tg-new-label"
                    value={name}
                    onChange={(event) => setName(event.target.value)}
                    placeholder={t('e.g. Work Telegram', 'مثلاً تلگرام کاری')}
                    maxLength={120}
                />
            </div>
            {bot ? (
                <div className="grid gap-3 sm:grid-cols-2">
                    <div className="space-y-1.5">
                        <Label htmlFor="sn-tg-new-bot-kind">{t('First drive', 'اولین درایو')}</Label>
                        <AppSelect
                            id="sn-tg-new-bot-kind"
                            value={destination}
                            onValueChange={setDestination}
                            options={[
                                { value: 'channel', label: t('Channel', 'کانال') },
                                { value: 'group', label: t('Group', 'گروه') },
                            ]}
                        />
                    </div>
                    <div className="space-y-1.5">
                        <Label htmlFor="sn-tg-new-chat-id">{t('Chat ID', 'شناسهٔ عددی چت')}</Label>
                        <Input
                            id="sn-tg-new-chat-id"
                            dir="ltr"
                            value={chatId}
                            onChange={(event) => setChatId(event.target.value)}
                            placeholder="-1001234567890"
                            required
                        />
                    </div>
                    <p className="text-xs text-muted-foreground sm:col-span-2">
                        {t(
                            'The bot needs permission to post files in this channel or group.',
                            'ربات باید اجازهٔ ارسال فایل به این کانال یا گروه را داشته باشد.',
                        )}
                    </p>
                </div>
            ) : (
                <p className="text-xs text-muted-foreground">
                    {t(
                        'Saved Messages will be your first drive. You can add channels and groups after signing in.',
                        '«پیام‌های ذخیره‌شده» اولین درایو شماست. بعد از ورود می‌توانید کانال و گروه هم اضافه کنید.',
                    )}
                </p>
            )}
            {!proxies ? (
                <p role="status" className="text-xs text-muted-foreground">
                    {t('Loading proxies…', 'در حال دریافت پروکسی‌ها…')}
                </p>
            ) : proxies.length > 0 ? (
                <div className="space-y-1.5">
                    <Label htmlFor="sn-tg-new-proxy">
                        {proxyRequired ? t('Proxy', 'پروکسی') : t('Proxy (optional)', 'پروکسی (اختیاری)')}
                    </Label>
                    <AppSelect
                        id="sn-tg-new-proxy"
                        value={proxyId}
                        onValueChange={setProxyId}
                        placeholder={t('Select a proxy', 'انتخاب پروکسی')}
                        options={[
                            ...(proxyRequired ? [] : [{ value: '', label: t('Direct connection', 'اتصال مستقیم') }]),
                            ...proxies.map((p) => ({
                                value: p.id,
                                label: `${p.name} (${p.scheme}://${p.host}:${p.port})`,
                            })),
                        ]}
                    />
                </div>
            ) : (
                proxyRequired && (
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'Direct sign-in is disabled. Add an active proxy first.',
                            'ورود مستقیم غیرفعال است. ابتدا یک پروکسی فعال اضافه کنید.',
                        )}{' '}
                        <Link href="/account?section=proxies" className="font-medium underline">
                            {t('Manage proxies', 'مدیریت پروکسی‌ها')}
                        </Link>
                    </p>
                )
            )}
            {error && (
                <p role="alert" className="text-sm text-danger-text">
                    {error}
                </p>
            )}
            <Button
                type="button"
                data-tg-inline-create-submit
                className="w-full"
                disabled={!canCreate}
                loading={saving}
                onClick={() => void create()}
            >
                <LogIn />
                {t('Continue to sign in', 'ادامه به ورود تلگرام')}
            </Button>
        </div>
    );
}
