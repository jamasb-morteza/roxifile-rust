import assert from 'node:assert/strict';
import test from 'node:test';
import {
    buildWrappedShareText,
    type ListeningWrappedSummary,
    svgToDataImageUrl,
    wrappedDownloadFilename,
} from '../../resources/js/lib/wrapped-helpers.ts';

const SAMPLE: ListeningWrappedSummary = {
    period_kind: 'monthly',
    year: 2026,
    month: 4,
    period_label: 'April 2026',
    total_plays: 18,
    total_listened_seconds: 3600,
    total_listened_minutes: 60,
    unique_tracks: 7,
    completion_rate_pct: 83,
    peak_hour_utc: 20,
    excluded_protected_count: 2,
    top_artists: [{ label: 'Kiasmos', sublabel: null, plays: 6 }],
    top_genres: [{ label: 'Electronic', sublabel: null, plays: 10 }],
    top_tracks: [{ label: 'Looped', sublabel: 'Kiasmos', plays: 6 }],
    card_svg: '<svg xmlns="http://www.w3.org/2000/svg"></svg>',
};

void test('buildWrappedShareText localizes EN and FA with top artist', () => {
    assert.match(buildWrappedShareText(SAMPLE, 'en'), /18 plays.*60 min.*Kiasmos/);
    assert.match(buildWrappedShareText(SAMPLE, 'fa'), /18 پخش.*60 دقیقه.*Kiasmos/);
});

void test('svgToDataImageUrl safely encodes SVG for img src and filenames zero-pad months', () => {
    const uri = svgToDataImageUrl('<svg><text>A & B</text></svg>');
    assert.ok(uri.startsWith('data:image/svg+xml;charset=utf-8,'));
    assert.ok(!uri.includes('<svg>'));
    assert.equal(wrappedDownloadFilename(SAMPLE), 'roxifile-wrapped-2026-04.svg');
    assert.equal(
        wrappedDownloadFilename({ ...SAMPLE, period_kind: 'yearly', month: null }),
        'roxifile-wrapped-2026.svg',
    );
});
