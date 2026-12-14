export type ColorTheme = 'ocean' | 'emerald' | 'violet';

export type ColorThemeMeta = {
    id: ColorTheme;
    label: readonly [en: string, fa: string];
    description: readonly [en: string, fa: string];
    swatches: readonly [primary: string, accent: string, surface: string];
};

export const COLOR_THEMES: readonly ColorThemeMeta[] = [
    {
        id: 'ocean',
        label: ['Ocean Breeze', 'اقیانوس آرام'],
        description: ['Soft sky surfaces with vibrant cobalt accents', 'رنگ‌های آسمانی ملایم با تاکید آبی آرامش‌بخش'],
        swatches: ['#155bca', '#61afff', '#eaf3fc'],
    },
    {
        id: 'emerald',
        label: ['Emerald Grove', 'باغ زمردی'],
        description: ['Fresh sage surfaces with calming emerald accents', 'پس‌زمینه سبز ملایم با حس آرامش و تازگی'],
        swatches: ['#006e40', '#39c78e', '#e7f6ef'],
    },
    {
        id: 'violet',
        label: ['Violet Dusk', 'ارغوانی ملایم'],
        description: [
            'Warm soft canvas with plush lavender-violet accents',
            'ظاهر گرم و لطیف با رنگ‌های ارغوانی و بنفش',
        ],
        swatches: ['#6b3dc1', '#b097fd', '#f1ecfc'],
    },
];

export function parseColorTheme(value: string | null | undefined): ColorTheme {
    return value === 'emerald' || value === 'violet' ? value : 'ocean';
}
