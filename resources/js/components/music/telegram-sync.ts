import { mutationResponse, RequestError } from '../../lib/catalog-ui.ts';

export type SyncStage =
    | { stage: 'preparing' | 'connecting' | 'fetching' }
    | { stage: 'indexing'; scanned: number }
    | { stage: 'saving'; tracks: number }
    | { stage: 'page_saved'; pages: number; scanned: number; inserted: number; total_tracks: number };

export const MAX_AUTO_LOAD_DIALOGS = 2000;

export function shouldAutoLoadMoreDialogs(params: {
    open: boolean;
    overviewLoaded: boolean;
    activeTab: string;
    hasAccount: boolean;
    syncingBatch: boolean;
    loadingDialogs: boolean;
    autoLoadPaused: boolean;
    serverQuery: string;
    hasMore: boolean;
    loadedCount: number;
}): boolean {
    return (
        params.open &&
        params.overviewLoaded &&
        params.activeTab === 'browse' &&
        params.hasAccount &&
        !params.syncingBatch &&
        !params.loadingDialogs &&
        !params.autoLoadPaused &&
        params.serverQuery === '' &&
        params.hasMore &&
        params.loadedCount > 0 &&
        params.loadedCount < MAX_AUTO_LOAD_DIALOGS
    );
}

export function mergeUniqueDialogs<T extends { peer_kind: string; external_chat_id: string }>(
    existing: T[],
    incoming: T[],
): T[] {
    const key = (item: { peer_kind: string; external_chat_id: string }) => `${item.peer_kind}:${item.external_chat_id}`;
    const seen = new Set(existing.map(key));
    return [...existing, ...incoming.filter((item) => !seen.has(key(item)))];
}

export function parseTrackCount(value: string): number | undefined {
    const digits = value.trim().replace(/[۰-۹٠-٩]/g, (digit) => String(digit.charCodeAt(0) % 16));
    if (!/^[0-9]+$/.test(digits)) return undefined;
    const count = Number(digits);
    return count > 0 && count <= 2147483647 ? count : undefined;
}

export function resolveSyncSessionId(params: {
    sourceSessionId: string | null | undefined;
    selectedConnectionId: string;
    authorizedConnectionIds: ReadonlySet<string>;
    preferSelected?: boolean;
}): { sessionId: string | null; switched: boolean } {
    const selectedOk = Boolean(
        params.selectedConnectionId && params.authorizedConnectionIds.has(params.selectedConnectionId),
    );
    const sourceOk = Boolean(params.sourceSessionId && params.authorizedConnectionIds.has(params.sourceSessionId));
    if (params.preferSelected) {
        if (selectedOk) {
            return {
                sessionId: params.selectedConnectionId,
                switched: Boolean(params.sourceSessionId && params.sourceSessionId !== params.selectedConnectionId),
            };
        }
        return { sessionId: null, switched: false };
    }
    if (sourceOk) {
        return { sessionId: params.sourceSessionId!, switched: false };
    }
    if (selectedOk) {
        return {
            sessionId: params.selectedConnectionId,
            switched: Boolean(params.sourceSessionId),
        };
    }
    return { sessionId: null, switched: false };
}

type SyncResult = {
    inserted: number;
    relinked?: number;
    duplicates_skipped: number;
    skipped_before_cursor: number;
    playlist_added?: number;
};
type SyncFrame =
    | SyncStage
    | { stage: 'complete'; result: SyncResult }
    | { stage: 'error'; status: number; message: string };

export async function syncTelegramChat(
    id: string,
    sessionId: string,
    limit: number | null,
    signal: AbortSignal,
    onStage: (stage: SyncStage) => void,
    playlistId?: string | null,
): Promise<SyncResult> {
    const response = await mutationResponse(
        `/media/chats/${id}/sync-live`,
        'POST',
        {
            session_id: Number(sessionId),
            progress: true,
            ...(limit === null ? { all_history: true } : { limit }),
            ...(playlistId ? { playlist_id: Number(playlistId) } : {}),
        },
        signal,
    );
    if (response.headers.get('content-type')?.includes('application/json')) return response.json();
    return readSyncStream(response, onStage);
}

export async function readSyncStream(response: Response, onStage: (stage: SyncStage) => void): Promise<SyncResult> {
    const interrupted = () => new RequestError(503, 'Sync response interrupted. Check the source before retrying.');
    if (!response.body) throw interrupted();
    const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
    let pending = '';
    try {
        while (true) {
            const { done, value } = await reader.read();
            if (done) throw interrupted();
            pending += value;
            const lines = pending.split('\n');
            pending = lines.pop() ?? '';
            if (pending.length > 65536) throw interrupted();
            for (const line of lines) {
                if (!line.trim()) continue;
                const frame: SyncFrame = JSON.parse(line);
                if (frame.stage === 'error') throw new RequestError(frame.status, frame.message);
                if (frame.stage === 'complete') {
                    if (!Number.isSafeInteger(frame.result?.inserted)) throw interrupted();
                    return frame.result;
                }
                onStage(frame);
            }
        }
    } catch (error) {
        if (error instanceof RequestError || error instanceof DOMException) throw error;
        throw interrupted();
    } finally {
        await reader.cancel().catch(() => {});
    }
}
