import { useEffect, useRef, useState } from 'react';

// Fast responses skip the placeholder. Once shown, it stays long enough to read as one state.
export function useLoadingIndicator(pending: boolean, delay = 180, minimum = 300) {
    const [visible, setVisible] = useState(false);
    const shownAt = useRef<number | null>(null);

    useEffect(() => {
        if (pending && shownAt.current !== null) return;
        const remaining = shownAt.current === null ? 0 : Math.max(0, minimum - (performance.now() - shownAt.current));
        const timer = window.setTimeout(
            () => {
                shownAt.current = pending ? performance.now() : null;
                setVisible(pending);
            },
            pending ? delay : remaining,
        );
        return () => window.clearTimeout(timer);
    }, [pending, delay, minimum]);

    return visible;
}
