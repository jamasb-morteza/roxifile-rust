import { Folder, Images, Music, type LucideIcon } from 'lucide-react';

export type WorkspaceId = 'files' | 'music' | 'gallery';

export type Workspace = {
    id: WorkspaceId;
    label: readonly [english: string, persian: string];
    href: string;
    icon: LucideIcon;
    owns: (component: string) => boolean;
};

// Register new workspaces only when their authenticated routes and capabilities exist.
export const workspaces: readonly Workspace[] = [
    {
        id: 'files',
        label: ['Files', 'فایل‌ها'],
        href: '/files',
        icon: Folder,
        owns: (component) =>
            component.startsWith('Files/') ||
            component.startsWith('Offline/') ||
            component.startsWith('Search/') ||
            component.startsWith('Tags/') ||
            component.startsWith('Sharing/') ||
            component.startsWith('Workspaces/') ||
            component.startsWith('StorageNetwork/'),
    },
    {
        id: 'music',
        label: ['Music', 'موسیقی'],
        href: '/music',
        icon: Music,
        owns: (component) => component.startsWith('Music/'),
    },
    {
        id: 'gallery',
        label: ['Gallery', 'گالری'],
        href: '/gallery',
        icon: Images,
        owns: (component) => component.startsWith('Gallery/'),
    },
];

export function workspaceFor(component: string) {
    return workspaces.find((workspace) => workspace.owns(component));
}

export function usesAppShell(component: string) {
    return (
        !!workspaceFor(component) ||
        component === 'Auth/AccountSettings' ||
        component === 'Help/Index' ||
        component.startsWith('Admin/')
    );
}
