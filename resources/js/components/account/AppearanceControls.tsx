import { Button } from '@/components/ui/button';
import { useLocale, setLocale, useTheme, setTheme, type Theme } from '../../lib/ui-preferences';

export default function AppearanceControls() {
    const locale = useLocale();
    const theme = useTheme();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    return (
        <div className="flex flex-wrap items-center justify-end gap-2">
            <Button type="button" size="sm" variant="ghost" onClick={() => setLocale(locale === 'fa' ? 'en' : 'fa')}>
                <span lang={locale === 'fa' ? 'en' : 'fa'}>{locale === 'fa' ? 'English' : 'فارسی'}</span>
            </Button>
            <select
                aria-label={t('Appearance', 'ظاهر')}
                className="max-w-28 rounded-md border border-input bg-background px-2 py-1.5 text-sm focus-visible:outline-2 focus-visible:outline-ring"
                value={theme}
                onChange={(event) => setTheme(event.target.value as Theme)}
            >
                <option value="system">{t('System', 'سیستم')}</option>
                <option value="light">{t('Light', 'روشن')}</option>
                <option value="dark">{t('Dark', 'تیره')}</option>
            </select>
        </div>
    );
}
