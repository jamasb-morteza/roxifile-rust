export type UploadDriveLike = {
    id: string;
    session_id: string;
    label: string;
    account_label: string;
    destination_kind: string;
    destination_title: string | null;
    recipient_id?: string;
    is_default: boolean;
};

export type UploadDriveCardModel = {
    id: string;
    sessionId: string;
    title: string;
    description: string;
    badge?: string;
    kind: 'channel' | 'saved_messages' | 'group' | 'private_chat' | 'bot_chat';
    isDefault: boolean;
};

export function isRecipientDrive(kind: string): kind is 'private_chat' | 'bot_chat' {
    return kind === 'private_chat' || kind === 'bot_chat';
}

export function automaticUploadDrive(drives: readonly UploadDriveLike[], currentId = '') {
    const eligible = drives.filter(
        (d) => ['saved_messages', 'channel', 'group'].includes(d.destination_kind) && !d.recipient_id,
    );
    return eligible.find((d) => d.id === currentId) ?? eligible.find((d) => d.is_default) ?? eligible[0];
}

function kindLabel(kind: string, locale: 'en' | 'fa'): string {
    if (kind === 'private_chat') return locale === 'fa' ? 'چت خصوصی' : 'Private chat';
    if (kind === 'bot_chat') return locale === 'fa' ? 'چت با ربات' : 'Bot chat';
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
        const kind: UploadDriveCardModel['kind'] = isRecipientDrive(drive.destination_kind)
            ? drive.destination_kind
            : drive.destination_kind === 'saved_messages'
              ? 'saved_messages'
              : drive.destination_kind === 'channel'
                ? 'channel'
                : 'group';
        const parts: string[] = [kindLabel(drive.destination_kind, locale)];
        if (drive.account_label) parts.push(drive.account_label);
        if (drive.recipient_id) parts.push(drive.recipient_id);
        if (isDuplicate && !drive.recipient_id) {
            if (drive.destination_title && drive.destination_title !== drive.label) {
                parts.push(drive.destination_title);
            } else {
                parts.push(`#${drive.id}`);
            }
        }
        return {
            id: drive.id,
            sessionId: drive.session_id,
            title: isRecipientDrive(kind) ? drive.destination_title || drive.label : drive.label,
            description: parts.join(' · '),
            badge: isRecipientDrive(kind)
                ? locale === 'fa'
                    ? 'فقط دستی'
                    : 'Manual only'
                : drive.is_default
                  ? locale === 'fa'
                      ? 'پیش‌فرض ★'
                      : 'Default ★'
                  : undefined,
            kind,
            isDefault: !isRecipientDrive(kind) && drive.is_default,
        };
    });
}
