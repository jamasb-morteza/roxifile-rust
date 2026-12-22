import parsePhoneNumber, { getCountries, getCountryCallingCode, type CountryCode } from 'libphonenumber-js/min';

export type PhoneFields = { callingCode: string; national: string };

export const phoneCountries = getCountries().map((country) => ({
    country,
    callingCode: getCountryCallingCode(country),
}));

const defaultCountries = new Map<string, CountryCode>(
    phoneCountries.map(({ callingCode, country }) => [callingCode, country]),
);
// Prefer the primary territory until a shared calling code can be disambiguated.
for (const country of ['US', 'RU', 'IT', 'GB', 'NO', 'AU', 'MA', 'RE', 'SH', 'FI', 'GP', 'CW'] as const) {
    defaultCountries.set(getCountryCallingCode(country), country);
}

export function phoneCountry(fields: PhoneFields, selected?: CountryCode) {
    const { callingCode, national } = fields;
    if (!defaultCountries.has(callingCode)) return undefined;
    if (selected && getCountryCallingCode(selected) === callingCode) return selected;
    return (
        (national && parsePhoneNumber(`+${callingCode}${national}`, { extract: false })?.country) ||
        defaultCountries.get(callingCode)
    );
}

export function countryFlag(country: CountryCode) {
    return String.fromCodePoint(...Array.from(country, (letter) => 0x1f1e6 + letter.charCodeAt(0) - 65));
}

export function normalizeTelegramDigits(value: string) {
    return value.replace(/[۰-۹٠-٩]/g, (digit) => String(digit.charCodeAt(0) % 16));
}

function compactPhone(value: string) {
    return normalizeTelegramDigits(value).replace(/[\s().\-\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, '');
}

export function editPhone(fields: PhoneFields, field: keyof PhoneFields, input: string): PhoneFields {
    const value = compactPhone(input);
    if (/^(?:\+|00)\d*$/.test(value)) {
        const digits = value.replace(/^(?:\+|00)/, '');
        const callingCode =
            [1, 2, 3].map((length) => digits.slice(0, length)).find((code) => defaultCountries.has(code)) ??
            digits.slice(0, 3);
        const rest = digits.slice(callingCode.length);
        return { callingCode, national: field === 'callingCode' && !rest ? fields.national : rest };
    }
    return { ...fields, [field]: value };
}

export function initialPhone(value: string): PhoneFields {
    return editPhone({ callingCode: '98', national: '' }, 'national', value);
}

// Only a complete international number may reach the sign-in request.
export function telegramPhone({ callingCode, national }: PhoneFields): string {
    if (!defaultCountries.has(callingCode) || !/^\d+$/.test(national)) return '';
    if (callingCode === '98' && !/^0?[1-9]\d{9}$/.test(national)) return '';
    const parsed = parsePhoneNumber(`+${callingCode}${national}`, { extract: false });
    if (!parsed?.isPossible() || parsed.countryCallingCode !== callingCode || !/^\+\d{7,15}$/.test(parsed.number))
        return '';
    return parsed.number;
}
