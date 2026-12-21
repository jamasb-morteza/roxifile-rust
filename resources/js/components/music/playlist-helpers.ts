export type PlaylistFolderSummary = {
    id: string;
    parent_id: string | null;
    name: string;
};

export type SmartPlaylistRules = {
    favorite?: boolean | null;
    min_rating?: number | null;
    genre?: string | null;
    artist?: string | null;
    tag?: string | null;
    source_kind?: string | null;
};

export type PlaylistCollaboratorSummary = {
    user_id: string;
    name: string;
    email: string;
    role: string;
};

export type PlaylistSnapshotSummary = {
    id: string;
    label: string;
    track_ids: string[];
    created_at_unix: string;
};

export type PlaylistTrackMeta = {
    track_id: string;
    added_by_user_id: string;
    copy_authorized: boolean;
};

export type PlaylistSummary = {
    id: string;
    owner_id: string;
    folder_id: string | null;
    name: string;
    description: string;
    kind: string;
    cover_file_id: string | null;
    visibility: string;
    collaborative: boolean;
    allow_guest_playback: boolean;
    allow_contributor_copy: boolean;
    encrypted: boolean;
    follower_count: number;
    like_count: number;
    track_count: number;
    tags: string[];
};

export type PlaylistRoleHolder = {
    role: string | null;
    playlist: Pick<PlaylistSummary, 'kind' | 'collaborative' | 'allow_contributor_copy' | 'encrypted'>;
    track_meta?: PlaylistTrackMeta[];
};

const SAFE_IMAGE_EXTENSIONS = new Set(['png', 'jpg', 'jpeg', 'webp', 'gif', 'avif']);

export function moveTrackId(ids: string[], trackId: string, direction: 'up' | 'down'): string[] {
    const idx = ids.indexOf(trackId);
    if (idx === -1) return ids;
    const target = direction === 'up' ? idx - 1 : idx + 1;
    if (target < 0 || target >= ids.length) return ids;
    const next = [...ids];
    const [moved] = next.splice(idx, 1);
    next.splice(target, 0, moved);
    return next;
}

export function canEditPlaylistMeta(detail: Pick<PlaylistRoleHolder, 'role'> | null): boolean {
    return detail?.role === 'owner' || detail?.role === 'editor';
}

export function canManagePlaylistMembers(detail: Pick<PlaylistRoleHolder, 'role'> | null): boolean {
    return detail?.role === 'owner';
}

export function canAddPlaylistTracks(detail: Pick<PlaylistRoleHolder, 'role' | 'playlist'> | null): boolean {
    if (!detail || detail.playlist.kind !== 'manual') return false;
    return (
        detail.role === 'owner' ||
        detail.role === 'editor' ||
        (detail.role === 'contributor' && detail.playlist.collaborative)
    );
}

export function canRemovePlaylistTrack(
    detail: PlaylistRoleHolder | null,
    actorId: string | null,
    trackId: string,
): boolean {
    if (!detail || detail.playlist.kind !== 'manual') return false;
    if (detail.role === 'owner' || detail.role === 'editor') return true;
    if (detail.role === 'contributor' && actorId) {
        const meta = detail.track_meta?.find((m) => m.track_id === trackId);
        return meta?.added_by_user_id === actorId;
    }
    return false;
}

export function canCopyPlaylistTrack(
    detail: PlaylistRoleHolder | null,
    actorId: string | null,
    trackId: string,
): boolean {
    if (!detail || !detail.role || detail.playlist.encrypted || !detail.playlist.allow_contributor_copy) {
        return false;
    }
    const meta = detail.track_meta?.find((m) => m.track_id === trackId);
    if (!meta || !meta.copy_authorized) return false;
    return !actorId || meta.added_by_user_id !== actorId;
}

export function isSafeImageFile(file: {
    trashed?: boolean;
    mime_type?: string | null;
    extension?: string | null;
}): boolean {
    if (file.trashed) return false;
    const mime = (file.mime_type ?? '').trim().toLowerCase();
    if (mime) {
        if (mime === 'image/svg+xml') return false;
        if (mime.startsWith('image/')) return true;
    }
    const ext = (file.extension ?? '').trim().replace(/^\./, '').toLowerCase();
    return SAFE_IMAGE_EXTENSIONS.has(ext);
}

export function buildPlaylistQueryString(filters: {
    q?: string;
    folderId?: string | null;
    kind?: string;
    tag?: string;
}): string {
    const params = new URLSearchParams();
    const q = filters.q?.trim();
    if (q) params.set('q', q);
    if (filters.folderId) params.set('folder_id', filters.folderId);
    if (filters.kind === 'manual' || filters.kind === 'smart') params.set('kind', filters.kind);
    const tag = filters.tag?.trim();
    if (tag) params.set('tag', tag);
    const str = params.toString();
    return str ? `?${str}` : '';
}
