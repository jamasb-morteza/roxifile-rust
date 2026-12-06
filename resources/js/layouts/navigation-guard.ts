import { createContext, useContext, useEffect } from 'react';

export const NavigationGuard = createContext<(blocked: boolean) => void>(() => {});

// Retain page-local operation guards when navigation is owned by the persistent shell.
export function useNavigationGuard(blocked: boolean) {
    const setBlocked = useContext(NavigationGuard);
    useEffect(() => {
        setBlocked(blocked);
        return () => setBlocked(false);
    }, [blocked, setBlocked]);
}
