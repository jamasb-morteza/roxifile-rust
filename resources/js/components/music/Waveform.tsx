import { useEffect, useRef } from 'react';
import { sampleVisualizerFrame, type VisualizerMode } from '@/lib/media-player-engine';

function paint(
    ctx: CanvasRenderingContext2D,
    mode: VisualizerMode,
    levels: Float32Array,
    width: number,
    height: number,
) {
    const gap = width / levels.length;
    const mid = height / 2;
    const ink = ctx.createLinearGradient(0, 0, width, 0);
    ink.addColorStop(0, '#0eb6b8');
    ink.addColorStop(0.36, '#348bfa');
    ink.addColorStop(0.7, '#9162f6');
    ink.addColorStop(1, '#df57aa');
    ctx.clearRect(0, 0, width, height);
    ctx.strokeStyle = ink;
    ctx.fillStyle = ink;
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    if (mode === 'off') {
        ctx.fillRect(0, mid - 1, width, 2);
        return;
    }
    if (mode === 'wave') {
        // Interpolate the contours so fast peaks do not produce jagged edges.
        const contour = (scale: number, offset: number) => {
            ctx.moveTo(0, mid);
            for (let i = 0; i < levels.length; i++) {
                const y = mid - scale * (levels[i + offset] ?? 0) * (mid - 1);
                const next = mid - scale * (levels[i + offset + 1] ?? 0) * (mid - 1);
                ctx.quadraticCurveTo((i + 0.5) * gap, y, (i + 1) * gap, (y + next) / 2);
            }
        };
        ctx.lineWidth = 1.7;
        ctx.beginPath();
        contour(1, 0);
        ctx.stroke();
        ctx.lineTo(width, mid);
        ctx.globalAlpha = 0.23;
        ctx.fill();
        ctx.beginPath();
        contour(-0.64, 2);
        ctx.lineWidth = 1.25;
        ctx.globalAlpha = 0.72;
        ctx.stroke();
        ctx.lineTo(width, mid);
        ctx.globalAlpha = 0.14;
        ctx.fill();
        ctx.globalAlpha = 1;
        return;
    }
    ctx.lineWidth = Math.min(3, gap * 0.64);
    ctx.beginPath();
    for (let i = 0; i < levels.length; i++) {
        const x = gap * (i + 0.5);
        const amplitude = Math.max(i % 5 === 0 ? 1.6 : 0.45, levels[i] * (mid - 1.8));
        if (mode === 'dots') {
            for (let j = -Math.floor(amplitude / 3); j <= Math.floor(amplitude / 3); j++) {
                ctx.moveTo(x + 1.12, mid + 3 * j);
                ctx.arc(x, mid + 3 * j, 1.12, 0, Math.PI * 2);
            }
        } else {
            ctx.moveTo(x, mode === 'bars' ? height - 1.6 : mid + amplitude);
            ctx.lineTo(x, mode === 'bars' ? height - 1.6 - amplitude * 2 : mid - amplitude);
        }
    }
    if (mode === 'dots') ctx.fill();
    else ctx.stroke();
}

export function WaveSample({ mode }: { mode: VisualizerMode }) {
    const ref = useRef<HTMLCanvasElement>(null);
    useEffect(() => {
        const ctx = ref.current?.getContext('2d');
        if (!ctx) return;
        ctx.setTransform(2, 0, 0, 2, 0, 0);
        const demo = Float32Array.from([
            0.1, 0.23, 0.6, 0.4, 0.13, 0.5, 0.88, 0.72, 0.34, 0.15, 0.5, 0.62, 0.82, 0.32, 0.43, 0.69, 0.23, 0.1,
        ]);
        if (mode === 'wave')
            demo.set([
                0, 0.35, 0.85, 0.25, -0.64, -0.9, -0.12, 0.53, 0.8, -0.25, -0.7, -0.28, 0.22, 0.42, 0.61, -0.42, -0.35,
                0,
            ]);
        if (mode === 'mirror') demo.set(demo.slice(0, 9).reverse(), 9);
        paint(ctx, mode, demo, 72, 22);
    }, [mode]);
    return <canvas ref={ref} width={144} height={44} className="h-[22px] w-[72px] max-w-full" aria-hidden="true" />;
}

// Signal from both playback decks, independent of downloads and the seek position.
export default function Waveform({
    analyser,
    playing,
    mode,
    fftSize,
    label,
}: {
    analyser: AnalyserNode;
    playing: boolean;
    mode: VisualizerMode;
    fftSize: number;
    label: string;
}) {
    const canvas = useRef<HTMLCanvasElement>(null);
    useEffect(() => {
        const el = canvas.current;
        const ctx = el?.getContext('2d');
        if (!el || !ctx || mode === 'off') return;
        const motion = window.matchMedia('(prefers-reduced-motion: reduce)');
        const signal = new Uint8Array(fftSize);
        const spectrum = new Uint8Array(fftSize / 2);
        const samples: number[] = [];
        let levels = new Float32Array(0);
        let animation = 0;
        let lastFrame = 0;
        let width = 0;
        let height = 0;
        const draw = (now: number) => {
            if (playing && !motion.matches && !document.hidden) animation = requestAnimationFrame(draw);
            if (now && now - lastFrame < 1000 / 30) return;
            if (!width || !height) return;
            lastFrame = now;
            const frequency = mode === 'bars' || mode === 'mirror';
            if (frequency) analyser.getByteFrequencyData(spectrum);
            else analyser.getByteTimeDomainData(signal);
            sampleVisualizerFrame(mode, signal, spectrum, levels.length, samples);
            const smoothing = analyser.smoothingTimeConstant;
            for (let i = 0; i < levels.length; i++) {
                const value = mode === 'wave' ? 2 * samples[i] - 1 : samples[i];
                const previous = levels[i];
                const response =
                    mode === 'wave' ? 1 - 0.25 * smoothing : value > previous ? 1 - 0.5 * smoothing : 1 - smoothing;
                levels[i] = now === 0 ? value : previous + (value - previous) * response;
            }
            paint(ctx, mode, levels, width, height);
        };
        const redraw = () => {
            cancelAnimationFrame(animation);
            if (document.hidden) return;
            draw(0);
        };
        const resize = () => {
            width = el.clientWidth;
            height = el.clientHeight;
            if (!width || !height) return;
            const ratio = Math.min(window.devicePixelRatio || 1, 2);
            el.width = Math.round(width * ratio);
            el.height = Math.round(height * ratio);
            ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
            levels = new Float32Array(Math.min(256, Math.max(1, Math.floor(width / (mode === 'wave' ? 3 : 4)))));
            redraw();
        };
        const observer = new ResizeObserver(resize);
        observer.observe(el);
        resize();
        motion.addEventListener('change', redraw);
        document.addEventListener('visibilitychange', redraw);
        return () => {
            observer.disconnect();
            cancelAnimationFrame(animation);
            motion.removeEventListener('change', redraw);
            document.removeEventListener('visibilitychange', redraw);
        };
    }, [analyser, playing, mode, fftSize]);
    return <canvas ref={canvas} role="img" aria-label={label} className="absolute inset-0 size-full" />;
}
