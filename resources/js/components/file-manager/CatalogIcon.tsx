import {
    File,
    FileArchive,
    FileAudio,
    FileCode2,
    FileImage,
    FileSpreadsheet,
    FileText,
    FileVideo,
    Folder,
    LockKeyhole,
} from 'lucide-react';
import { cn } from '@/lib/utils';

type IconSize = 'sm' | 'md' | 'lg';

const SIZE_CLASSES: Record<IconSize, { box: string; icon: string }> = {
    sm: { box: 'size-8 rounded-lg', icon: 'size-4' },
    md: { box: 'size-9 rounded-xl', icon: 'size-[18px]' },
    lg: { box: 'size-12 rounded-2xl', icon: 'size-6' },
};

export default function CatalogIcon({
    kind,
    mime,
    size = 'sm',
    encrypted = false,
}: {
    kind: 'file' | 'directory';
    mime?: string | null;
    size?: IconSize;
    encrypted?: boolean;
}) {
    const m = mime?.toLowerCase() ?? '';
    const [Icon, tone] = encrypted
        ? [
              LockKeyhole,
              'bg-emerald-500/15 text-emerald-600 ring-emerald-500/30 dark:bg-emerald-400/15 dark:text-emerald-300 dark:ring-emerald-400/30',
          ]
        : kind === 'directory'
          ? [
                Folder,
                'bg-amber-500/14 text-amber-600 ring-amber-500/25 dark:bg-amber-400/15 dark:text-amber-300 dark:ring-amber-400/25',
            ]
          : m.startsWith('image/')
            ? [
                  FileImage,
                  'bg-emerald-500/14 text-emerald-600 ring-emerald-500/20 dark:bg-emerald-400/15 dark:text-emerald-300 dark:ring-emerald-400/25',
              ]
            : m.startsWith('audio/') || m === 'application/ogg'
              ? [
                    FileAudio,
                    'bg-violet-500/14 text-violet-600 ring-violet-500/25 dark:bg-violet-400/15 dark:text-violet-300 dark:ring-violet-400/25',
                ]
              : m.startsWith('video/') || m === 'application/mp4'
                ? [
                      FileVideo,
                      'bg-rose-500/14 text-rose-600 ring-rose-500/20 dark:bg-rose-400/15 dark:text-rose-300 dark:ring-rose-400/25',
                  ]
                : m === 'application/pdf'
                  ? [
                        FileText,
                        'bg-red-500/12 text-red-600 ring-red-500/20 dark:bg-red-400/15 dark:text-red-300 dark:ring-red-400/25',
                    ]
                  : m.includes('spreadsheet') || m === 'text/csv' || m.includes('excel')
                    ? [
                          FileSpreadsheet,
                          'bg-teal-500/14 text-teal-600 ring-teal-500/20 dark:bg-teal-400/15 dark:text-teal-300 dark:ring-teal-400/25',
                      ]
                    : m.includes('json') ||
                        m.includes('javascript') ||
                        m.includes('xml') ||
                        m.includes('html') ||
                        m === 'text/markdown'
                      ? [
                            FileCode2,
                            'bg-indigo-500/14 text-indigo-600 ring-indigo-500/20 dark:bg-indigo-400/15 dark:text-indigo-300 dark:ring-indigo-400/25',
                        ]
                      : m.startsWith('text/') || m.includes('wordprocessing') || m.includes('presentation')
                        ? [
                              FileText,
                              'bg-sky-500/14 text-sky-600 ring-sky-500/20 dark:bg-sky-400/15 dark:text-sky-300 dark:ring-sky-400/25',
                          ]
                        : m.includes('zip') || m.includes('compressed') || m.includes('tar')
                          ? [
                                FileArchive,
                                'bg-orange-500/14 text-orange-600 ring-orange-500/20 dark:bg-orange-400/15 dark:text-orange-300 dark:ring-orange-400/25',
                            ]
                          : [
                                File,
                                'bg-slate-500/12 text-slate-600 ring-slate-500/20 dark:bg-slate-400/15 dark:text-slate-300 dark:ring-slate-400/25',
                            ];

    const sizing = SIZE_CLASSES[size];
    return (
        <span
            aria-hidden="true"
            className={cn('inline-flex shrink-0 items-center justify-center ring-1 ring-inset', sizing.box, tone)}
        >
            <Icon className={sizing.icon} />
        </span>
    );
}
