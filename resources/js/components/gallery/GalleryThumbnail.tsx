import { useState } from 'react';
import { ImageOff, Play } from 'lucide-react';
import type { GalleryAsset } from './gallery-state';
import { timeLabel } from '../music/player-state';

export default function GalleryThumbnail({ asset, locale }: { asset: GalleryAsset; locale: 'en' | 'fa' }) {
    const [failed, setFailed] = useState(false);
    return (
        <span className="relative block aspect-[4/3] w-full overflow-hidden rounded-md bg-muted">
            {asset.thumbnail && !failed ? (
                <img
                    src={asset.thumbnail}
                    alt=""
                    loading="lazy"
                    decoding="async"
                    className="size-full object-cover"
                    onError={() => setFailed(true)}
                />
            ) : (
                <span className="flex size-full flex-col items-center justify-center gap-1 p-2 text-center text-xs text-muted-foreground">
                    <ImageOff className="size-5" />
                    {locale === 'fa' ? 'پیش‌نمایش موجود نیست' : 'No thumbnail'}
                </span>
            )}
            {asset.kind === 'video' && (
                <span className="absolute end-1.5 bottom-1.5 flex items-center gap-1 rounded bg-black/70 px-1.5 py-0.5 text-xs text-white">
                    <Play className="size-3" aria-hidden="true" />
                    <bdi>{timeLabel(asset.duration ?? null)}</bdi>
                </span>
            )}
        </span>
    );
}
