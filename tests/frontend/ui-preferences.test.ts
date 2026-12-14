import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';
import { COLOR_THEMES, parseColorTheme } from '../../resources/js/lib/color-themes.ts';

function parseCssBlock(css: string, selector: string): Record<string, string> {
    const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const match = css.match(new RegExp(`${escaped}\\s*\\{([^}]*)\\}`));
    assert.ok(match, `Missing CSS block for ${selector}`);
    const vars: Record<string, string> = {};
    for (const entry of match[1].matchAll(/(--[a-z0-9-]+)\s*:\s*([^;]+);/gi)) {
        vars[entry[1]] = entry[2].trim();
    }
    return vars;
}

function oklchRelativeLuminance(value: string): number {
    const match = value.match(/^oklch\(\s*([0-9.]+)\s+([0-9.]+)\s+([0-9.]+)\s*\)$/i);
    assert.ok(match, `Expected OKLCH color, received: ${value}`);
    const L = Number(match[1]);
    const C = Number(match[2]);
    const hRad = (Number(match[3]) * Math.PI) / 180;
    const a = C * Math.cos(hRad);
    const b = C * Math.sin(hRad);

    const l_ = L + 0.3963377774 * a + 0.2158037573 * b;
    const m_ = L - 0.1055613458 * a - 0.0638541728 * b;
    const s_ = L - 0.0894841775 * a - 1.291485548 * b;

    const l = l_ * l_ * l_;
    const m = m_ * m_ * m_;
    const s = s_ * s_ * s_;

    const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
    const toGamma = (c: number) => (c <= 0.0031308 ? 12.92 * c : 1.055 * Math.pow(c, 1 / 2.4) - 0.055);
    const quantizeSrgb = (c: number) => Math.round(clamp01(toGamma(clamp01(c))) * 255) / 255;
    const toLinear = (n: number) => (n <= 0.04045 ? n / 12.92 : Math.pow((n + 0.055) / 1.055, 2.4));

    const r = toLinear(quantizeSrgb(+4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s));
    const g = toLinear(quantizeSrgb(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s));
    const bl = toLinear(quantizeSrgb(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s));

    return 0.2126 * r + 0.7152 * g + 0.0722 * bl;
}

function contrastRatio(a: string, b: string): number {
    const la = oklchRelativeLuminance(a);
    const lb = oklchRelativeLuminance(b);
    return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

void test('color themes expose three curated palettes with EN/FA labels and swatches', () => {
    assert.deepEqual(
        COLOR_THEMES.map((item) => item.id),
        ['ocean', 'emerald', 'violet'],
    );
    for (const item of COLOR_THEMES) {
        assert.ok(item.label[0].trim().length > 0);
        assert.ok(item.label[1].trim().length > 0);
        assert.ok(item.description[0].trim().length > 0);
        assert.ok(item.description[1].trim().length > 0);
        assert.equal(item.swatches.length, 3);
        for (const hex of item.swatches) {
            assert.match(hex, /^#[0-9a-f]{6}$/i);
        }
    }
});

void test('parseColorTheme validates known palettes and falls back to ocean', () => {
    assert.equal(parseColorTheme('ocean'), 'ocean');
    assert.equal(parseColorTheme('emerald'), 'emerald');
    assert.equal(parseColorTheme('violet'), 'violet');
    assert.equal(parseColorTheme(null), 'ocean');
    assert.equal(parseColorTheme(undefined), 'ocean');
    assert.equal(parseColorTheme(''), 'ocean');
    assert.equal(parseColorTheme('neon'), 'ocean');
});

void test('all curated color palettes satisfy WCAG contrast requirements in light and dark modes', async () => {
    const css = await readFile(new URL('../../resources/css/app.css', import.meta.url), 'utf8');
    const selectors = [
        ':root',
        '.dark',
        ":root[data-color-theme='emerald']",
        ".dark[data-color-theme='emerald']",
        ":root[data-color-theme='violet']",
        ".dark[data-color-theme='violet']",
    ];

    const textPairs: readonly [string, string][] = [
        ['--foreground', '--background'],
        ['--card-foreground', '--card'],
        ['--popover-foreground', '--popover'],
        ['--primary-foreground', '--primary'],
        ['--secondary-foreground', '--secondary'],
        ['--muted-foreground', '--background'],
        ['--muted-foreground', '--muted'],
        ['--accent-foreground', '--accent'],
        ['--destructive-foreground', '--background'],
        ['--sidebar-foreground', '--sidebar'],
        ['--sidebar-accent-foreground', '--sidebar-accent'],
    ];

    for (const selector of selectors) {
        const vars = parseCssBlock(css, selector);
        for (const [fg, bg] of textPairs) {
            const ratio = contrastRatio(vars[fg], vars[bg]);
            assert.ok(ratio >= 4.5, `${selector} contrast for ${fg} on ${bg} was ${ratio.toFixed(2)}`);
        }
        for (const uiToken of ['--ring', '--input']) {
            const ratio = contrastRatio(vars[uiToken], vars['--background']);
            assert.ok(ratio >= 3.0, `${selector} UI contrast for ${uiToken} on --background was ${ratio.toFixed(2)}`);
        }
    }
});
