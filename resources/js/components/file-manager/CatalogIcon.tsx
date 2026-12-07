import { File, FileArchive, FileAudio, FileImage, FileText, FileVideo, Folder } from 'lucide-react';

export default function CatalogIcon({ kind, mime }: { kind: 'file' | 'directory'; mime?: string | null }) {
    const [Icon, tone] =
        kind === 'directory'
            ? [Folder, 'bg-amber-500/12 text-amber-700 dark:bg-amber-400/12 dark:text-amber-300']
            : mime?.startsWith('image/')
              ? [FileImage, 'bg-emerald-500/12 text-emerald-700 dark:bg-emerald-400/12 dark:text-emerald-300']
              : mime?.startsWith('audio/')
                ? [FileAudio, 'bg-violet-500/12 text-violet-700 dark:bg-violet-400/12 dark:text-violet-300']
                : mime?.startsWith('video/')
                  ? [FileVideo, 'bg-rose-500/12 text-rose-700 dark:bg-rose-400/12 dark:text-rose-300']
                  : mime?.startsWith('text/') || mime === 'application/pdf'
                    ? [FileText, 'bg-sky-500/12 text-sky-700 dark:bg-sky-400/12 dark:text-sky-300']
                    : mime?.includes('zip') || mime?.includes('compressed')
                      ? [FileArchive, 'bg-orange-500/12 text-orange-700 dark:bg-orange-400/12 dark:text-orange-300']
                      : [File, 'bg-muted text-muted-foreground'];

    return (
        <span
            aria-hidden="true"
            className={'inline-flex size-7 shrink-0 items-center justify-center rounded-md ' + tone}
        >
            <Icon className="size-4" />
        </span>
    );
}
