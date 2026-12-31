import { createContext, useContext, useEffect, useState, type ReactNode } from 'react';

type TransferHistoryHostValue = {
    slot: HTMLElement | null;
    setSlot: (el: HTMLElement | null) => void;
    historyRouteActive: boolean;
};

const TransferHistoryHostContext = createContext<TransferHistoryHostValue>({
    slot: null,
    setSlot: () => {},
    historyRouteActive: false,
});

export function TransferHistoryHostProvider({
    children,
    historyRouteActive = false,
}: {
    children: ReactNode;
    historyRouteActive?: boolean;
}) {
    const [slot, setSlot] = useState<HTMLElement | null>(null);
    return (
        <TransferHistoryHostContext.Provider value={{ slot, setSlot, historyRouteActive }}>
            {children}
        </TransferHistoryHostContext.Provider>
    );
}

export function useTransferHistoryHost() {
    return useContext(TransferHistoryHostContext);
}

export function TransferHistoryMount() {
    const { setSlot } = useTransferHistoryHost();
    const [el, setEl] = useState<HTMLDivElement | null>(null);

    useEffect(() => {
        setSlot(el);
        return () => {
            setSlot(null);
        };
    }, [el, setSlot]);

    return <div ref={setEl} data-transfer-history-mount className="min-w-0 space-y-4" />;
}
