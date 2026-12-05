export function watchReducedMotion(query: MediaQueryList, onChange: (reduced: boolean) => void): () => void {
    onChange(query.matches);
    const listener = (event: MediaQueryListEvent) => onChange(event.matches);
    query.addEventListener('change', listener);
    return () => query.removeEventListener('change', listener);
}
