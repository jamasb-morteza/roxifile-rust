import { ChevronDown, Globe } from 'lucide-react';
import type { CountryCode } from 'libphonenumber-js/min';
import { useMemo, useState } from 'react';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import {
    countryFlag,
    editPhone,
    initialPhone,
    phoneCountries,
    phoneCountry,
    telegramPhone,
    type PhoneFields,
} from '@/lib/telegram-phone';
import { useLocale } from '@/lib/ui-preferences';

interface TelegramPhoneInputProps {
    id: string;
    value: string;
    onChange: (value: string) => void;
    disabled?: boolean;
    confirmAccount?: string | null;
    'data-warning-phone'?: boolean;
}

export function TelegramPhoneInput({
    id,
    value,
    onChange,
    disabled,
    confirmAccount,
    ...props
}: TelegramPhoneInputProps) {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [fields, setFields] = useState(() => initialPhone(value));
    const [selected, setSelected] = useState<CountryCode>();
    const [touched, setTouched] = useState(false);
    const country = phoneCountry(fields, selected);
    const number = telegramPhone(fields);
    const invalid = touched && !number && Boolean(fields.national || !country);
    const countries = useMemo(() => {
        const names = new Intl.DisplayNames([locale], { type: 'region' });
        const collator = new Intl.Collator(locale);
        return phoneCountries
            .map(({ country, callingCode }) => ({
                country,
                callingCode,
                name: names.of(country) ?? country,
            }))
            .sort((a, b) => collator.compare(a.name, b.name));
    }, [locale]);

    function update(next: PhoneFields, choice?: CountryCode) {
        const phone = telegramPhone(next);
        setSelected(choice);
        setFields(phone && next.callingCode === '98' ? initialPhone(phone) : next);
        onChange(confirmAccount ? '' : phone);
    }

    function edit(field: keyof PhoneFields, input: string) {
        const next = editPhone(fields, field, input);
        update(next, field === 'national' && next.callingCode === fields.callingCode ? selected : undefined);
    }

    function pasteInternational(event: React.ClipboardEvent<HTMLInputElement>) {
        const pasted = event.clipboardData.getData('text');
        if (!/^\s*(?:\+|00|۰۰|٠٠)/.test(pasted)) return;
        event.preventDefault();
        edit(event.currentTarget.id === id ? 'national' : 'callingCode', pasted);
    }

    return (
        <div className="min-w-0 space-y-1">
            <div
                role="group"
                aria-label={t('Telegram phone number', 'شماره تلفن تلگرام')}
                dir="ltr"
                data-telegram-phone-group
                className="flex h-9 min-w-0 items-center rounded-md border border-input bg-transparent shadow-xs focus-within:border-ring focus-within:ring-[3px] focus-within:ring-ring/50 has-[input:disabled]:opacity-50 has-[input[aria-invalid=true]]:border-destructive"
                onBlur={(event) => {
                    if (event.currentTarget.contains(event.relatedTarget)) return;
                    setTouched(true);
                    if (number) setFields(initialPhone(number));
                }}
            >
                <div className="relative flex h-full shrink-0 items-center gap-1 rounded-l-md border-r bg-muted/40 px-2 focus-within:ring-2 focus-within:ring-inset focus-within:ring-ring">
                    {country ? (
                        <span aria-hidden="true" className="text-lg leading-none">
                            {countryFlag(country)}
                        </span>
                    ) : (
                        <Globe className="size-4" aria-hidden="true" />
                    )}
                    <ChevronDown className="size-3 text-muted-foreground" aria-hidden="true" />
                    <select
                        id={`${id}-country`}
                        aria-label={t('Country or region', 'کشور یا منطقه')}
                        value={country ?? ''}
                        disabled={disabled}
                        className="absolute inset-0 w-full cursor-pointer opacity-0"
                        onChange={(event) => {
                            const choice = countries.find((item) => item.country === event.target.value);
                            if (choice) update({ ...fields, callingCode: choice.callingCode }, choice.country);
                        }}
                    >
                        <option value="" disabled>
                            {t('Select country', 'انتخاب کشور')}
                        </option>
                        {countries.map((item) => (
                            <option key={item.country} value={item.country}>
                                {countryFlag(item.country)} {item.name} (+{item.callingCode})
                            </option>
                        ))}
                    </select>
                </div>
                <span aria-hidden="true" className="ms-2 select-none text-sm">
                    +
                </span>
                <Input
                    id={`${id}-calling-code`}
                    aria-label={t('Country calling code', 'پیش‌شمارهٔ کشور')}
                    dir="ltr"
                    type="tel"
                    inputMode="numeric"
                    autoComplete="tel-country-code"
                    required
                    disabled={disabled}
                    value={fields.callingCode}
                    className="h-full w-10 shrink-0 rounded-none border-0 px-1 tabular-nums shadow-none focus-visible:bg-muted/50 focus-visible:ring-0"
                    onPaste={pasteInternational}
                    onChange={(event) => edit('callingCode', event.target.value)}
                />
                <span className="h-5 border-l" aria-hidden="true" />
                <Input
                    {...props}
                    id={id}
                    aria-label={t('Phone number', 'شماره تلفن')}
                    aria-invalid={invalid}
                    aria-describedby={invalid ? `${id}-error` : undefined}
                    dir="ltr"
                    type="tel"
                    inputMode="tel"
                    autoComplete="tel-national"
                    required
                    disabled={disabled}
                    value={fields.national}
                    placeholder={fields.callingCode === '98' ? '912 000 0000' : t('Phone number', 'شماره تلفن')}
                    className="h-full flex-1 rounded-none border-0 px-2 tabular-nums shadow-none focus-visible:ring-0"
                    onPaste={pasteInternational}
                    onChange={(event) => edit('national', event.target.value)}
                />
            </div>
            {confirmAccount && number && (
                <label className="flex items-start gap-2 py-1.5 text-xs leading-5">
                    <Checkbox
                        data-confirm-telegram-phone
                        className="mt-0.5"
                        checked={value === number}
                        disabled={disabled}
                        onCheckedChange={(checked) => onChange(checked ? number : '')}
                    />
                    <span>
                        {confirmAccount === 'new' ? (
                            t(
                                'I own this number and want to use its Telegram account on this connection.',
                                'این شماره متعلق به من است و می‌خواهم حساب تلگرام این اتصال را تغییر دهم.',
                            )
                        ) : (
                            <>
                                {t(
                                    'I confirm this is the number for Telegram ID ',
                                    'تأیید می‌کنم این شماره متعلق به شناسهٔ تلگرام ',
                                )}
                                <bdi dir="ltr">{confirmAccount}</bdi>
                                {t('.', ' است.')}
                            </>
                        )}
                    </span>
                </label>
            )}
            {invalid && (
                <p id={`${id}-error`} role="alert" className="text-xs text-danger-text">
                    {t('Check the country code and phone number.', 'پیش‌شمارهٔ کشور و شماره تلفن را بررسی کنید.')}
                </p>
            )}
        </div>
    );
}
