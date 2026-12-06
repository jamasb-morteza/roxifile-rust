import { useEffect, useRef } from 'react';
export default function Waveform({
    analyser,
    playing,
    label,
}: {
    analyser: AnalyserNode;
    playing: boolean;
    label: string;
}) {
    const canvas = useRef<HTMLCanvasElement>(null);
    useEffect(() => {
        const el = canvas.current;
        if (!el) return;
        const ctx = el.getContext('2d');
        if (!ctx) return;
        const motion = window.matchMedia('(prefers-reduced-motion: reduce)');
        const values = new Uint8Array(analyser.fftSize);
        let frame = 0;
        function draw() {
            if (!el || !ctx) return;
            analyser.getByteTimeDomainData(values);
            ctx.clearRect(0, 0, el.width, el.height);
            ctx.strokeStyle = getComputedStyle(el).color;
            ctx.lineWidth = 1.5;
            ctx.beginPath();
            for (let i = 0; i < values.length; i++) {
                const x = (i / (values.length - 1)) * el.width;
                const y = (values[i] / 255) * el.height;
                if (i === 0) ctx.moveTo(x, y);
                else ctx.lineTo(x, y);
            }
            ctx.stroke();
            if (playing && !motion.matches) frame = requestAnimationFrame(draw);
        }
        function update() {
            cancelAnimationFrame(frame);
            draw();
        }
        update();
        motion.addEventListener('change', update);
        return () => {
            cancelAnimationFrame(frame);
            motion.removeEventListener('change', update);
        };
    }, [analyser, playing]);
    return (
        <canvas
            ref={canvas}
            width={600}
            height={72}
            role="img"
            aria-label={label}
            className="h-12 w-full rounded-md bg-muted/40 text-muted-foreground"
        />
    );
}
