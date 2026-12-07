import { createContext, useContext, useEffect, useLayoutEffect } from 'react';

export const NavigationGuard = createContext<(blocked: boolean) => void>(() => {});

const useIsomorphicLayoutEffect = typeof document !== 'undefined' ? useLayoutEffect : useEffect;

// Retain page-local operation guards when navigation is owned by the persistent shell.
export function useNavigationGuard(blocked: boolean) {
    const setBlocked = useContext(NavigationGuard);
    useIsomorphicLayoutEffect(() => {
        setBlocked(blocked);
        return () => setBlocked(false);
    }, [blocked, setBlocked]);
}
