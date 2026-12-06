export const roles = ['viewer', 'downloader', 'uploader', 'editor', 'manager', 'owner'] as const;
export type Role = (typeof roles)[number];
export type Member = { id: string; name: string; email?: string; role: Role };
export type Invitation = {
    id: string;
    email: string;
    role: Exclude<Role, 'owner'>;
    expires: string;
    state: 'pending' | 'revoked' | 'accepted';
};
export type Workspace = {
    id: string;
    name: string;
    description: string;
    actorId: string;
    role: Role;
    members: readonly Member[];
    invitations: readonly Invitation[];
    files: readonly { id: string; name: string; role: Role }[];
    activity: readonly { id: string; label: string; at: string }[];
};
export type Resource = { id: string; name: string; encrypted: boolean };
export type Share = {
    id: string;
    resource: Resource;
    audience: 'link' | 'recipient';
    recipient?: string;
    expires: string | null;
    limit: number | null;
    used: number;
    protected: boolean;
    revoked: boolean;
};
export type FileRequest = {
    id: string;
    name: string;
    destination: string;
    expires: string | null;
    maxSubmissions: number | null;
    submissions: number;
    protected: boolean;
    revoked: boolean;
};
export type GrantStatus = 'active' | 'expired' | 'exhausted' | 'revoked';

export function permits(role: Role, minimum: Role) {
    return roles.includes(role) && roles.includes(minimum) && roles.indexOf(role) >= roles.indexOf(minimum);
}
export function assignableRoles(actor: Role): Exclude<Role, 'owner'>[] {
    return actor === 'owner'
        ? ['viewer', 'downloader', 'uploader', 'editor', 'manager']
        : actor === 'manager'
          ? ['viewer', 'downloader', 'uploader', 'editor']
          : [];
}
export function canManageMember(workspace: Workspace, target: Member) {
    return (
        target.id !== workspace.actorId &&
        target.role !== 'owner' &&
        assignableRoles(workspace.role).includes(target.role as Exclude<Role, 'owner'>)
    );
}
export function grantStatus(
    grant: { revoked: boolean; expires: string | null; limit: number | null; used: number },
    now: number,
): GrantStatus {
    if (grant.revoked) return 'revoked';
    if (grant.expires !== null && (!Number.isFinite(Date.parse(grant.expires)) || Date.parse(grant.expires) <= now))
        return 'expired';
    if (grant.limit !== null && grant.used >= grant.limit) return 'exhausted';
    return 'active';
}
export function parseLimit(value: string): number | null {
    if (value === '') return null;
    if (!/^[1-9][0-9]{0,5}$/.test(value) || Number(value) > 100000) throw new RangeError('Invalid limit');
    return Number(value);
}
export function parseExpiry(value: string, now: number): string | null {
    if (!value) return null;
    const time = new Date(value);
    if (!Number.isFinite(time.getTime()) || time.getTime() <= now) throw new RangeError('Invalid expiration');
    return time.toISOString();
}
