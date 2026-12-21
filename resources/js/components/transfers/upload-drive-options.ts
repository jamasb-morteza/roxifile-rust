export type UploadDriveLike = {
    id: string;
    session_id: string;
    label: string;
    account_label: string;
    destination_kind: string;
    destination_title: string | null;
    is_default: boolean;
};

export type UploadDriveCardModel = {
    id: string;
    sessionId: string;
    title: string;
    description: string;
    badge?: string;
    kind: 'channel' | 'saved_messages' | 'group';
    isDefault: boolean;
};

function kindLabel(kind: string, locale: 'en' | 'fa'): string {
    if (kind === 'saved_messages') return locale === 'fa' ? 'پیام‌های ذخیره‌شده' : 'Saved Messages';
    if (kind === 'channel') return locale === 'fa' ? 'کانال خصوصی' : 'Private Channel';
    return locale === 'fa' ? 'گروه' : 'Group';
}

export function formatUploadDriveCards(
    drives: readonly UploadDriveLike[],
    locale: 'en' | 'fa',
): UploadDriveCardModel[] {
    const signatureCounts = new Map<string, number>();
    for (const drive of drives) {
        const sig = `${drive.label}|${drive.destination_kind}|${drive.account_label}`;
        signatureCounts.set(sig, (signatureCounts.get(sig) ?? 0) + 1);
    }

    return drives.map((drive) => {
        const sig = `${drive.label}|${drive.destination_kind}|${drive.account_label}`;
        const isDuplicate = (signatureCounts.get(sig) ?? 0) > 1;
        const kind: UploadDriveCardModel['kind'] =
            drive.destination_kind === 'saved_messages'
                ? 'saved_messages'
                : drive.destination_kind === 'channel'
                  ? 'channel'
                  : 'group';
        const parts: string[] = [kindLabel(drive.destination_kind, locale)];
        if (drive.account_label) parts.push(drive.account_label);
        if (isDuplicate) {
            if (drive.destination_title && drive.destination_title !== drive.label) {
                parts.push(drive.destination_title);
            } else {
                parts.push(`#${drive.id}`);
            }
        }
        return {
            id: drive.id,
            sessionId: drive.session_id,
            title: drive.label,
            description: parts.join(' · '),
            badge: drive.is_default ? (locale === 'fa' ? 'پیش‌فرض ★' : 'Default ★') : undefined,
            kind,
            isDefault: drive.is_default,
        };
    });
}
