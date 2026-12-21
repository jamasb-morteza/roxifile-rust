export const TUTORIAL_SCENE_DURATION_MS = 3200;

export type TutorialMode = 'upload' | 'music';

export type TutorialScene = {
    id: string;
    titleEn: string;
    titleFa: string;
    captionEn: string;
    captionFa: string;
};

const UPLOAD_SCENES: readonly TutorialScene[] = [
    {
        id: 'pick',
        titleEn: 'Pick or drop a file',
        titleFa: 'فایل را انتخاب یا رها کنید',
        captionEn: 'Drag a photo, video, or folder into the Upload window or click Choose files.',
        captionFa: 'یک عکس، ویدیو یا پوشه را داخل پنجره بارگذاری بکشید یا روی «انتخاب فایل» بزنید.',
    },
    {
        id: 'transfer',
        titleEn: 'Sent straight to your Drive',
        titleFa: 'ارسال خودکار به درایو شما',
        captionEn: 'Your default Drive is already selected, and live progress appears softly in the bottom bar.',
        captionFa: 'درایو پیش‌فرض خودتان انتخاب شده و پیشرفت ارسال خیلی آرام در نوار پایین دیده می‌شود.',
    },
    {
        id: 'ready',
        titleEn: 'Verified in My files',
        titleFa: 'آماده و تأییدشده در فایل‌های من',
        captionEn: 'Once Telegram confirms the file, it shows up in My files with a green check.',
        captionFa: 'به‌محض تأیید تلگرام، فایل با تیک سبز داخل «فایل‌های من» آماده است.',
    },
];

const MUSIC_SCENES: readonly TutorialScene[] = [
    {
        id: 'sync',
        titleEn: 'Sync a Telegram channel',
        titleFa: 'همگام‌سازی یک کانال تلگرام',
        captionEn: 'Open Telegram sync in Music and search by name or @handle while channels load automatically.',
        captionFa: 'در بخش موسیقی، «همگام‌سازی تلگرام» را بزنید و نام یا @آیدی کانال را جست‌وجو کنید.',
    },
    {
        id: 'upload-audio',
        titleEn: 'Or add your own audio file',
        titleFa: 'یا فایل صوتی خودتان را اضافه کنید',
        captionEn: 'Upload an MP3 in Files, then click Add audio file in Music to bring it into your library.',
        captionFa: 'یک فایل صوتی در «فایل‌ها» آپلود کنید و سپس در موسیقی روی «افزودن فایل صوتی» بزنید.',
    },
    {
        id: 'play',
        titleEn: 'Listen without downloading',
        titleFa: 'پخش آنلاین بدون دانلود قبلی',
        captionEn: 'Press play on any track and keep listening while browsing Files or Gallery.',
        captionFa: 'روی هر آهنگ بزنید و حتی هنگام گشتن در فایل‌ها یا گالری به موسیقی گوش دهید.',
    },
];

export function getTutorialScenes(mode: TutorialMode): readonly TutorialScene[] {
    return mode === 'music' ? MUSIC_SCENES : UPLOAD_SCENES;
}

export function clampTutorialScene(index: number, total: number): number {
    if (total <= 0) return 0;
    if (!Number.isFinite(index)) return 0;
    return Math.max(0, Math.min(total - 1, Math.trunc(index)));
}

export function nextTutorialScene(index: number, total: number): number {
    if (total <= 0) return 0;
    const current = clampTutorialScene(index, total);
    return (current + 1) % total;
}
