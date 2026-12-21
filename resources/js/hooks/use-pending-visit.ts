import { router } from '@inertiajs/react';
import { useCallback, useEffect, useRef, useState } from 'react';

export function usePendingVisit() {
    const [pendingKey, setPendingKey] = useState<string | null>(null);
    const mountedRef = useRef(true);

    useEffect(() => {
        mountedRef.current = true;
        return () => {
            mountedRef.current = false;
        };
    }, []);

    const visit = useCallback((key: string, href: string, onDone?: () => void) => {
        setPendingKey(key);
        router.visit(href, {
            onFinish: () => {
                if (mountedRef.current) {
                    setPendingKey(null);
                    onDone?.();
                }
            },
        });
    }, []);

    return { pendingKey, visit };
}
