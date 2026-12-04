import { usePage } from '@inertiajs/react';
import { useEffect, useState, type ReactNode } from 'react';
import type { Locale } from '../../lib/catalog-ui';
import TransferManager from './TransferManager';

export default function TransferLayout({ children }: { children: ReactNode }) {
    const page = usePage<{ directory?: string | null; trash?: boolean; collection?: string | null }>();
    const [locale, setLocale] = useState<Locale>('en');
    useEffect(() => {
        function readLocale() {
            try {
                setLocale(localStorage.getItem('roxifile.locale') === 'fa' ? 'fa' : 'en');
            } catch {
                /* browser storage is optional */
            }
        }
        readLocale();
        window.addEventListener('roxifile:locale-change', readLocale);
        window.addEventListener('storage', readLocale);
        return () => {
            window.removeEventListener('roxifile:locale-change', readLocale);
            window.removeEventListener('storage', readLocale);
        };
    }, [page.component]);
    const inFiles = page.component === 'Files/Index';
    return (
        <>
            {children}
            <TransferManager
                directory={inFiles ? (page.props.directory ?? null) : null}
                trash={inFiles && (page.props.trash === true || !!page.props.collection)}
                locale={locale}
            />
        </>
    );
}
