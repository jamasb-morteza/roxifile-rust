export const OPEN_ONBOARDING_EVENT = 'roxifile:open-onboarding';

export type OnboardingStep = 'telegram' | 'drive' | 'upload' | 'music' | 'done';

export type OnboardingProgress = {
    hasTelegramAccount: boolean;
    hasDrive: boolean;
    hasUploadedFile: boolean;
    hasMusicChannel: boolean;
    authorizedConnectionId: string | null;
    authorizedConnectionLabel: string | null;
    defaultDriveLabel: string | null;
    pendingPersonalId: string | null;
    directLoginAllowed: boolean;
    hasEnabledProxy: boolean;
    firstEnabledProxyId: string | null;
    liveAuthEnabled: boolean;
};

export function emptyOnboardingProgress(): OnboardingProgress {
    return {
        hasTelegramAccount: false,
        hasDrive: false,
        hasUploadedFile: false,
        hasMusicChannel: false,
        authorizedConnectionId: null,
        authorizedConnectionLabel: null,
        defaultDriveLabel: null,
        pendingPersonalId: null,
        directLoginAllowed: false,
        hasEnabledProxy: false,
        firstEnabledProxyId: null,
        liveAuthEnabled: false,
    };
}

export function resolveInitialOnboardingStep(progress: OnboardingProgress): OnboardingStep {
    if (!progress.hasTelegramAccount) return 'telegram';
    if (!progress.hasDrive) return 'drive';
    if (!progress.hasUploadedFile) return 'upload';
    if (!progress.hasMusicChannel) return 'music';
    return 'done';
}

export function completedOnboardingCount(progress: OnboardingProgress): number {
    return (
        Number(progress.hasTelegramAccount) +
        Number(progress.hasDrive) +
        Number(progress.hasUploadedFile) +
        Number(progress.hasMusicChannel)
    );
}

export function shouldAutoOpenOnboarding(params: {
    owner: string | null;
    isFilesRoot: boolean;
    dismissed: boolean;
    progress: OnboardingProgress;
}): boolean {
    return (
        Boolean(params.owner) &&
        params.isFilesRoot &&
        !params.dismissed &&
        !params.progress.hasTelegramAccount &&
        !params.progress.hasUploadedFile
    );
}

function dismissKey(owner: string): string {
    return `roxifile.onboarding.dismissed.v1:${owner}`;
}

export function isOnboardingDismissed(owner: string | null): boolean {
    if (!owner) return true;
    try {
        return localStorage.getItem(dismissKey(owner)) === '1';
    } catch {
        return false;
    }
}

export function setOnboardingDismissed(owner: string | null, dismissed: boolean): void {
    if (!owner) return;
    try {
        if (dismissed) localStorage.setItem(dismissKey(owner), '1');
        else localStorage.removeItem(dismissKey(owner));
    } catch {
        /* Storage is optional. */
    }
}
