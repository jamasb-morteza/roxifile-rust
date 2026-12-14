import { cn } from '@/lib/utils';

export default function BrandMark({ className = 'size-5' }: { className?: string }) {
    return (
        <img
            src="/icon-192.png"
            alt=""
            aria-hidden="true"
            decoding="async"
            className={cn('rounded-[22%] object-contain select-none', className)}
        />
    );
}
