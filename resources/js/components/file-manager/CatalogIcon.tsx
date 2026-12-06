import { File, FileArchive, FileAudio, FileImage, FileText, FileVideo, Folder } from 'lucide-react';

export default function CatalogIcon({ kind, mime }: { kind: 'file' | 'directory'; mime?: string | null }) {
    const Icon =
        kind === 'directory'
            ? Folder
            : mime?.startsWith('image/')
              ? FileImage
              : mime?.startsWith('audio/')
                ? FileAudio
                : mime?.startsWith('video/')
                  ? FileVideo
                  : mime?.startsWith('text/') || mime === 'application/pdf'
                    ? FileText
                    : mime?.includes('zip') || mime?.includes('compressed')
                      ? FileArchive
                      : File;
    return <Icon className="size-5 shrink-0 text-muted-foreground" aria-hidden="true" />;
}
