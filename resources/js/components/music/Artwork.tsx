import { Music2 } from 'lucide-react';
import { useState } from 'react';
export default function Artwork({ source, className = '' }: { source?: string; className?: string }) {
    const [failed, setFailed] = useState(false);
    return (
        <span
            aria-hidden="true"
            className={
                'flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-md bg-muted text-muted-foreground ' +
                className
            }
        >
            {source && !failed ? (
                <img
                    src={source}
                    alt=""
                    className="size-full object-cover"
                    loading="lazy"
                    onError={() => setFailed(true)}
                />
            ) : (
                <Music2 className="size-4" />
            )}
        </span>
    );
}
