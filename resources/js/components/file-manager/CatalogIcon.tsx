import { File, FileArchive, FileAudio, FileImage, FileText, FileVideo, Folder } from 'lucide-react';

export default function CatalogIcon({ kind, mime }: { kind: 'file' | 'directory'; mime?: string | null }) {
    const [Icon, tone] =
        kind === 'directory'
            ? [
                  Folder,
                  'bg-amber-500/14 text-amber-600 ring-amber-500/20 dark:bg-amber-400/15 dark:text-amber-300 dark:ring-amber-400/25',
              ]
            : mime?.startsWith('image/')
              ? [
                    FileImage,
                    'bg-emerald-500/14 text-emerald-600 ring-emerald-500/20 dark:bg-emerald-400/15 dark:text-emerald-300 dark:ring-emerald-400/25',
                ]
              : mime?.startsWith('audio/')
                ? [
                      FileAudio,
                      'bg-violet-500/14 text-violet-600 ring-violet-500/20 dark:bg-violet-400/15 dark:text-violet-300 dark:ring-violet-400/25',
                  ]
                : mime?.startsWith('video/')
                  ? [
                        FileVideo,
                        'bg-rose-500/14 text-rose-600 ring-rose-500/20 dark:bg-rose-400/15 dark:text-rose-300 dark:ring-rose-400/25',
                    ]
                  : mime?.startsWith('text/') || mime === 'application/pdf'
                    ? [
                          FileText,
                          'bg-sky-500/14 text-sky-600 ring-sky-500/20 dark:bg-sky-400/15 dark:text-sky-300 dark:ring-sky-400/25',
                      ]
                    : mime?.includes('zip') || mime?.includes('compressed')
                      ? [
                            FileArchive,
                            'bg-orange-500/14 text-orange-600 ring-orange-500/20 dark:bg-orange-400/15 dark:text-orange-300 dark:ring-orange-400/25',
                        ]
                      : [
                            File,
                            'bg-slate-500/12 text-slate-600 ring-slate-500/20 dark:bg-slate-400/15 dark:text-slate-300 dark:ring-slate-400/25',
                        ];

    return (
        <span
            aria-hidden="true"
            className={'inline-flex size-8 shrink-0 items-center justify-center rounded-lg ring-1 ring-inset ' + tone}
        >
            <Icon className="size-4" />
        </span>
    );
}
