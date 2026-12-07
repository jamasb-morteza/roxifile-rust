import { useEffect, useRef } from 'react';
import { sampleVisualizerFrame, type VisualizerMode } from '../../lib/media-player-engine';

export default function Waveform({
    analyser,
    playing,
    label,
    mode = 'wave',
}: {
    analyser: AnalyserNode;
    playing: boolean;
    label: string;
    mode?: VisualizerMode;
}) {
    const canvas = useRef<HTMLCanvasElement>(null);
    useEffect(() => {
        if (mode === 'off') return;
        const el = canvas.current;
        if (!el) return;
        const ctx = el.getContext('2d');
        if (!ctx) return;
        const motion = window.matchMedia('(prefers-reduced-motion: reduce)');
        const timeDomain = new Uint8Array(analyser.fftSize);
        const frequency = new Uint8Array(analyser.frequencyBinCount);
        let frame = 0;
        function draw() {
            if (!el || !ctx) return;
            analyser.getByteTimeDomainData(timeDomain);
            analyser.getByteFrequencyData(frequency);
            ctx.clearRect(0, 0, el.width, el.height);
            const color = getComputedStyle(el).color;
            ctx.strokeStyle = color;
            ctx.fillStyle = color;
            ctx.lineWidth = 1.5;

            if (mode === 'wave') {
                ctx.beginPath();
                for (let i = 0; i < timeDomain.length; i++) {
                    const x = (i / (timeDomain.length - 1)) * el.width;
                    const y = (timeDomain[i] / 255) * el.height;
                    if (i === 0) ctx.moveTo(x, y);
                    else ctx.lineTo(x, y);
                }
                ctx.stroke();
            } else {
                const samples = sampleVisualizerFrame(mode, timeDomain, frequency, 48);
                const gap = 2;
                const barWidth = Math.max(2, (el.width - gap * samples.length) / samples.length);
                samples.forEach((value, idx) => {
                    const barHeight = Math.max(2, value * (el.height - 6));
                    const x = idx * (barWidth + gap);
                    const y = mode === 'mirror' ? (el.height - barHeight) / 2 : el.height - barHeight;
                    ctx.fillRect(x, y, barWidth, barHeight);
                });
            }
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
    }, [analyser, playing, mode]);
    if (mode === 'off') return null;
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
