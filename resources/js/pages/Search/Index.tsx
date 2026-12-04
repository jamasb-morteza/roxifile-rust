import { Head, Link } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';
import { button, json, mutate, type Locale, type Page } from '../../lib/catalog-ui';
import ConditionEditor, { type Rule } from '../../components/search/ConditionEditor';

type Definition = {
    version: 1; q?: string; mode?: string; kind?: string; mime?: string; extension?: string;
    min_size?: number; max_size?: number; created_after?: number; created_before?: number;
    updated_after?: number; updated_before?: number; provider?: string; connection?: number;
    directory?: number; subtree?: boolean; trash?: boolean; encryption?: string;
    description?: string; metadata_key?: string; metadata_value?: string; sort?: string; direction?: string; favorite?: boolean; conditions?: Rule;
};
type Entry = { id: string; kind: 'file' | 'directory'; name: string; original_name: string | null;
    directory_id: string | null; size_bytes: string | null; mime_type: string | null;
    created_at_unix: string; updated_at_unix: string; trashed: boolean };
type Saved = { id: string; name: string; kind: 'search' | 'smart_folder'; definition: Definition };
const initial: Definition = { version: 1, mode: 'contains', sort: 'updated', direction: 'desc' };
const field = 'w-full rounded-md border border-zinc-300 bg-transparent px-3 py-2 text-sm dark:border-zinc-700';
const emptyPage: Page<Entry> = { data: [], next_cursor: null };

export default function Search() {
    const [locale, setLocale] = useState<Locale>('en');
    const [definition, setDefinition] = useState<Definition>(initial);
    const [cursor, setCursor] = useState<string | null>(null);
    const [history, setHistory] = useState<(string | null)[]>([]);
    const [page, setPage] = useState<Page<Entry>>(emptyPage);
    const [busy, setBusy] = useState(true);
    const [error, setError] = useState(false);
    const [savedError, setSavedError] = useState(false);
    const [saved, setSaved] = useState<Saved[]>([]);
    const [name, setName] = useState('');
    const [savedKind, setSavedKind] = useState<'search' | 'smart_folder'>('search');
    const [saving, setSaving] = useState(false);
    const [editing, setEditing] = useState<string | null>(null);
    const [revision, setRevision] = useState(0);
    const queryRef = useRef<HTMLInputElement>(null);
    const resultRef = useRef<HTMLUListElement>(null);
    const t = (en: string, fa: string) => locale === 'fa' ? fa : en;
    useEffect(() => { try { if (localStorage.getItem('roxifile.locale') === 'fa') setLocale('fa'); } catch { /* storage disabled */ } }, []);
    function change(next: Definition) {
        setDefinition(next); setCursor(null); setHistory([]); setPage(emptyPage); setBusy(true); setError(false);
    }
    function put<K extends keyof Definition>(key: K, value: Definition[K]) { change({ ...definition, [key]: value }); }
    useEffect(() => {
        const controller = new AbortController();
        const timer = window.setTimeout(async () => {
            try {
                const params = new URLSearchParams({ spec: JSON.stringify(definition) });
                if (cursor) params.set('cursor', cursor);
                const result = await json<Page<Entry>>('/search/results?' + params, { signal: controller.signal });
                if (!controller.signal.aborted) { setPage(result); setError(false); }
            } catch { if (!controller.signal.aborted) { setPage(emptyPage); setError(true); } }
            finally { if (!controller.signal.aborted) setBusy(false); }
        }, 300);
        return () => { controller.abort(); window.clearTimeout(timer); };
    }, [definition, cursor, revision]);
    useEffect(() => {
        const controller = new AbortController();
        json<Saved[]>('/search/saved', { signal: controller.signal })
            .then(rows => { if (!controller.signal.aborted) setSaved(rows); })
            .catch(() => { if (!controller.signal.aborted) setSavedError(true); });
        return () => controller.abort();
    }, [revision]);
    function pageTo(next: string | null) { setBusy(true); setPage(emptyPage); setCursor(next); }
    async function save() {
        setSaving(true); setSavedError(false);
        try {
            await mutate(editing ? '/search/saved/' + encodeURIComponent(editing) : '/search/saved', editing ? 'PATCH' : 'POST', { name: name.trim(), kind: savedKind, definition: JSON.stringify(definition) });
            setEditing(null);
            setName(''); setBusy(true); setBusy(true); setRevision(v => v + 1);
        } catch { setSavedError(true); } finally { setSaving(false); }
    }
    async function remove(id: string) {
        setSaving(true); setSavedError(false);
        try {
            const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
            if (!token) throw new Error('CSRF');
            await json('/search/saved/' + encodeURIComponent(id), { method: 'DELETE', headers: { 'X-CSRF-TOKEN': token } });
            setBusy(true); setRevision(v => v + 1);
        } catch { setSavedError(true); } finally { setSaving(false); }
    }
    function select(label: string, key: 'mode' | 'kind' | 'sort' | 'direction' | 'provider' | 'encryption', options: [string, string][]) {
        return <label className="space-y-1 text-sm"><span>{label}</span><select className={field} value={definition[key] ?? ''} onChange={e => put(key, e.target.value || undefined)}>{options.map(([value, title]) => <option key={value} value={value}>{title}</option>)}</select></label>;
    }
    function input(label: string, key: 'mime' | 'extension' | 'description' | 'metadata_key' | 'metadata_value') {
        return <label className="space-y-1 text-sm"><span>{label}</span><input className={field} value={definition[key] ?? ''} onChange={e => put(key, e.target.value || undefined)} /></label>;
    }
    function numeric(label: string, key: 'min_size' | 'max_size' | 'directory' | 'connection') {
        return <label className="space-y-1 text-sm"><span>{label}</span><input type="number" min={key === 'directory' || key === 'connection' ? 1 : 0} max={Number.MAX_SAFE_INTEGER} step="1" className={field} value={definition[key] ?? ''} onChange={e => { const n = e.target.valueAsNumber; if (e.target.value === '') put(key, undefined); else if (Number.isSafeInteger(n)) put(key, n); }} /></label>;
    }
    function date(label: string, key: 'created_after' | 'created_before' | 'updated_after' | 'updated_before') {
        const current = definition[key];
        return <label className="space-y-1 text-sm"><span>{label}</span><input type="date" className={field} value={current == null ? '' : new Date(current * 1000).toISOString().slice(0, 10)} onChange={e => put(key, e.target.value ? Date.parse(e.target.value + 'T00:00:00Z') / 1000 + (key.endsWith('before') ? 86399 : 0) : undefined)} /></label>;
    }
    return <main dir={locale === 'fa' ? 'rtl' : 'ltr'} lang={locale} className="min-h-screen bg-white p-4 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100 md:p-8">
        <Head title={t('File discovery', 'جست‌وجوی فایل')} />
        <div className="mx-auto max-w-5xl space-y-5">
            <header className="flex flex-wrap items-center justify-between gap-3">
                <h1 className="text-xl font-semibold">{t('File discovery', 'جست‌وجوی فایل')}</h1>
                <div className="flex gap-2"><Link className={button} href="/files">{t('Files', 'فایل‌ها')}</Link><button className={button} onClick={() => { const next = locale === 'en' ? 'fa' : 'en'; setLocale(next); try { localStorage.setItem('roxifile.locale', next); window.dispatchEvent(new Event('roxifile:locale-change')); } catch { /* storage disabled */ } }}>{locale === 'en' ? 'فارسی' : 'English'}</button></div>
            </header>
            <label className="block space-y-1"><span className="text-sm font-medium">{t('Search names and metadata', 'جست‌وجوی نام و فراداده')}</span><input ref={queryRef} type="search" maxLength={256} className={field} value={definition.q ?? ''} onChange={e => put('q', e.target.value || undefined)} onKeyDown={e => { if (e.key === 'ArrowDown') { e.preventDefault(); resultRef.current?.querySelector('a')?.focus(); } }} /></label>
            <div className="grid gap-3 sm:grid-cols-2 md:grid-cols-4">
                {select(t('Match', 'تطبیق'), 'mode', [['contains',t('Contains','شامل')],['exact',t('Exact','دقیق')],['prefix',t('Prefix','پیشوند')],['fuzzy',t('Fuzzy','تقریبی')],['fulltext',t('Full text','تمام‌متن')]])}
                {select(t('Entry type','نوع آیتم'),'kind',[['',t('All','همه')],['file',t('File','فایل')],['directory',t('Folder','پوشه')]])}
                {select(t('Sort','مرتب‌سازی'),'sort',[['updated',t('Updated','ویرایش')],['created',t('Created','ایجاد')],['name',t('Name','نام')],['size',t('Size','حجم')],['id','ID']])}
                {select(t('Direction','ترتیب'),'direction',[['desc',t('Descending','نزولی')],['asc',t('Ascending','صعودی')]])}
            </div>
            <details className="rounded-lg border border-zinc-200 p-3 dark:border-zinc-800">
                <summary className="cursor-pointer font-medium">{t('Advanced filters','فیلترهای پیشرفته')}</summary>
                <div className="mt-3 grid gap-3 sm:grid-cols-2 md:grid-cols-3">
                    {input('MIME','mime')}{input(t('Extension','پسوند'),'extension')}{input(t('Description','توضیحات'),'description')}
                    {numeric(t('Min bytes','حداقل بایت'),'min_size')}{numeric(t('Max bytes','حداکثر بایت'),'max_size')}
                    {select(t('Provider','ارائه‌دهنده'),'provider',[['',t('Any','همه')],['telegram','Telegram']])}
                    {numeric(t('Connection ID','شناسه اتصال'),'connection')}{numeric(t('Folder ID','شناسه پوشه'),'directory')}
                    {select(t('Encryption','رمزنگاری'),'encryption',[['',t('Any','همه')],['not_managed',t('Not managed','مدیریت‌نشده')]])}
                    {date(t('Created from (UTC)','ایجاد از (UTC)'),'created_after')}{date(t('Created through (UTC)','ایجاد تا (UTC)'),'created_before')}
                    {date(t('Updated from (UTC)','ویرایش از (UTC)'),'updated_after')}{date(t('Updated through (UTC)','ویرایش تا (UTC)'),'updated_before')}
                    <label className="space-y-1 text-sm"><span>{t('Favorites','علاقه‌مندی‌ها')}</span><select className={field} value={definition.favorite == null ? '' : String(definition.favorite)} onChange={e => put('favorite',e.target.value === '' ? undefined : e.target.value === 'true')}><option value="">{t('Any','همه')}</option><option value="true">{t('Favorites only','فقط علاقه‌مندی‌ها')}</option><option value="false">{t('Not favorites','غیرعلاقه‌مندی‌ها')}</option></select></label>
                    {input(t('Metadata key','کلید فراداده'),'metadata_key')}{input(t('Metadata value','مقدار فراداده'),'metadata_value')}
                    <label className="flex items-center gap-2"><input type="checkbox" checked={definition.subtree ?? false} onChange={e => put('subtree',e.target.checked)} />{t('Include subfolders','شامل زیرپوشه‌ها')}</label>
                    <label className="flex items-center gap-2"><input type="checkbox" checked={definition.trash ?? false} onChange={e => put('trash',e.target.checked)} />{t('Trash only','فقط زباله‌دان')}</label>
                    <button className={button} onClick={() => change(initial)}>{t('Reset filters','پاک کردن فیلترها')}</button>
                </div>
            </details>
            <ConditionEditor value={definition.conditions} onApply={value => put('conditions',value)} locale={locale} />
            <section className="space-y-2 rounded-lg border border-zinc-200 p-3 dark:border-zinc-800">
                <h2 className="font-medium">{t('Saved searches & smart folders','جست‌وجوهای ذخیره‌شده و پوشه‌های هوشمند')}</h2>
                <form className="flex flex-wrap gap-2" onSubmit={e => { e.preventDefault(); void save(); }}>
                    <input className={field + ' max-w-xs'} aria-label={t('Saved view name','نام نمای ذخیره‌شده')} required maxLength={120} value={name} onChange={e => setName(e.target.value)} />
                    <select className={field + ' max-w-xs'} aria-label={t('Saved view type','نوع نما')} value={savedKind} onChange={e => setSavedKind(e.target.value === 'smart_folder' ? 'smart_folder' : 'search')}><option value="search">{t('Saved search','جست‌وجوی ذخیره‌شده')}</option><option value="smart_folder">{t('Smart folder','پوشه هوشمند')}</option></select>
                    <button className={button} disabled={saving}>{editing ? t('Update saved view','به‌روزرسانی نما') : t('Save current filters','ذخیره فیلترها')}</button>
                    {editing && <button className={button} type="button" onClick={() => { setEditing(null);setName(''); }}>{t('Cancel edit','لغو ویرایش')}</button>}
                </form>
                {savedError && <p role="alert" className="text-sm text-red-600">{t('Saved view operation failed.','عملیات نمای ذخیره‌شده ناموفق بود.')}</p>}
                <ul className="flex flex-wrap gap-2">{saved.map(item => <li key={item.id} className="flex gap-1"><button className={button} onClick={() => change(item.definition)}>{item.kind === 'smart_folder' ? '▣ ' : ''}{item.name}</button><button className={button} onClick={() => {change(item.definition);setEditing(item.id);setName(item.name);setSavedKind(item.kind);}}>{t('Edit','ویرایش')}</button><button className={button} disabled={saving} aria-label={t('Delete saved view','حذف نما') + ': ' + item.name} onClick={() => void remove(item.id)}>×</button></li>)}</ul>
            </section>
            <section aria-busy={busy} aria-label={t('Results','نتایج')}>
                <div aria-live="polite" className="py-2 text-sm">{busy ? t('Searching…','در حال جست‌وجو…') : error ? t('Search failed or filters are invalid.','جست‌وجو ناموفق بود یا فیلتر نامعتبر است.') : page.data.length === 0 ? t('No matching entries','نتیجه‌ای یافت نشد') : t('Results on this page: ','نتایج این صفحه: ') + page.data.length}</div>
                {error && <button className={button} onClick={() => { setBusy(true); setRevision(v => v + 1); }}>{t('Retry','تلاش مجدد')}</button>}
                <ul ref={resultRef} className="divide-y divide-zinc-200 dark:divide-zinc-800" onKeyDown={e => {
                    if (!['ArrowDown','ArrowUp','Escape'].includes(e.key)) return;
                    e.preventDefault();
                    if (e.key === 'Escape') { queryRef.current?.focus(); return; }
                    const links = Array.from(e.currentTarget.querySelectorAll('a'));
                    const i = links.indexOf(document.activeElement as HTMLAnchorElement);
                    links[i + (e.key === 'ArrowDown' ? 1 : -1)]?.focus();
                }}>{page.data.map(item => {
                    const target = new URLSearchParams();
                    const folder = item.kind === 'directory' && !item.trashed ? item.id : item.directory_id;
                    if (folder) target.set('directory', folder);
                    if (item.trashed) target.set('trash', '1');
                    return <li key={item.kind + ':' + item.id} className="py-3"><Link className="block rounded p-1 focus-visible:outline-2 focus-visible:outline-sky-500" href={'/files' + (target.size ? '?' + target : '')}><span className="font-medium break-all">{item.kind === 'directory' ? '▣ ' : '▤ '}{item.name}</span><span className="block text-xs text-zinc-500">{item.mime_type ?? t('Folder','پوشه')}{item.size_bytes !== null ? ' · ' + item.size_bytes + ' B' : ''}{item.original_name && item.original_name !== item.name ? ' · ' + item.original_name : ''}</span></Link></li>;
                })}</ul>
                <nav className="flex gap-2 py-3" aria-label={t('Pagination','صفحه‌بندی')}><button className={button} disabled={busy || history.length === 0} onClick={() => { pageTo(history[history.length - 1]); setHistory(history.slice(0,-1)); }}>{t('Previous','قبلی')}</button><button className={button} disabled={busy || !page.next_cursor} onClick={() => { setHistory([...history,cursor]); pageTo(page.next_cursor); }}>{t('Next','بعدی')}</button></nav>
            </section>
        </div>
    </main>;
}
