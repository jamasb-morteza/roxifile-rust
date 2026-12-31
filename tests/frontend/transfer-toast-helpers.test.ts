import assert from 'node:assert/strict';
import test from 'node:test';
import {
    clampToastPosition,
    computeTransferToastSummary,
    formatPlayfulToastHeadline,
    nudgeToastPosition,
} from '../../resources/js/components/transfers/transfer-toast-helpers.ts';

void test('clamps dragged toast positions cleanly inside the viewport with margins', () => {
    const clampedLow = clampToastPosition(
        { x: -80, y: -40 },
        { width: 320, height: 120 },
        { width: 1280, height: 720 },
        12,
    );
    assert.deepEqual(clampedLow, { x: 12, y: 12 });

    const clampedHigh = clampToastPosition(
        { x: 5000, y: 4000 },
        { width: 320, height: 120 },
        { width: 1280, height: 720 },
        12,
    );
    assert.deepEqual(clampedHigh, { x: 948, y: 588 });

    const narrow = clampToastPosition({ x: 200, y: 900 }, { width: 344, height: 140 }, { width: 390, height: 844 }, 12);
    assert.deepEqual(narrow, { x: 34, y: 692 });
});

void test('nudges toast position via keyboard arrow keys and ignores unrelated keys', () => {
    const start = { x: 100, y: 200 };
    assert.deepEqual(
        nudgeToastPosition(start, 'ArrowLeft', 16, { width: 300, height: 100 }, { width: 800, height: 600 }),
        {
            x: 84,
            y: 200,
        },
    );
    assert.deepEqual(
        nudgeToastPosition(start, 'ArrowUp', 40, { width: 300, height: 100 }, { width: 800, height: 600 }),
        {
            x: 100,
            y: 160,
        },
    );
    assert.equal(
        nudgeToastPosition(start, 'Enter', 16, { width: 300, height: 100 }, { width: 800, height: 600 }),
        null,
    );
});

void test('summarizes a single uploading file honestly without claiming 100% before verification', () => {
    const summary = computeTransferToastSummary({
        uploads: [
            {
                id: 'u1',
                name: 'demo.mp4',
                state: 'transferring',
                total_bytes: '1000',
                ingress_bytes: '1000',
                confirmed_bytes: '500',
                verified: false,
                expired: false,
            },
        ],
        downloads: [],
        queue: [],
        browserRecords: [],
        rates: { u1: { ingress: 100n, telegram: 250n, samples: 2 } },
        activeQueueKey: null,
    });
    assert.equal(summary.tone, 'uploading');
    assert.equal(summary.isSingleFile, true);
    assert.equal(summary.confirmedPercent, 50);
    assert.equal(summary.ingressPercent, 100);
    assert.equal(summary.aggregateRate, 250n);
    assert.equal(summary.primaryName, 'demo.mp4');
    assert.match(formatPlayfulToastHeadline(summary, 'fa'), /ابرها/);
});

void test('computes overall progress and queued counts across multi-file batches', () => {
    const summary = computeTransferToastSummary({
        uploads: [
            {
                id: 'u1',
                name: 'a.bin',
                state: 'completed',
                total_bytes: '500',
                ingress_bytes: '500',
                confirmed_bytes: '500',
                verified: true,
                expired: false,
            },
            {
                id: 'u2',
                name: 'b.bin',
                state: 'transferring',
                total_bytes: '500',
                ingress_bytes: '400',
                confirmed_bytes: '100',
                verified: false,
                expired: false,
            },
        ],
        downloads: [],
        queue: [
            { key: 'q1', name: 'c.bin', size: '1000', path: null, state: 'queued' },
            { key: 'q2', name: 'd.bin', size: '1000', path: null, state: 'queued' },
        ],
        browserRecords: [],
        rates: {},
        activeQueueKey: null,
    });
    assert.equal(summary.tone, 'uploading');
    assert.equal(summary.isSingleFile, false);
    assert.equal(summary.activeUploadCount, 3);
    assert.equal(summary.queuedCount, 2);
    assert.equal(summary.completedCount, 1);
    assert.equal(summary.totalBatchFiles, 4);
    assert.equal(summary.confirmedPercent, 20);
    assert.equal(summary.ingressPercent, 30);
    assert.match(formatPlayfulToastHeadline(summary, 'fa'), /3 فایل.*2 در صف/);
    assert.match(formatPlayfulToastHeadline(summary, 'en'), /3 files.*2 queued/);
});

void test('reports complete only when every eligible upload is verified complete', () => {
    const summary = computeTransferToastSummary({
        uploads: [
            {
                id: 'u1',
                name: 'song.mp3',
                state: 'completed',
                total_bytes: '2048',
                ingress_bytes: '2048',
                confirmed_bytes: '2048',
                verified: true,
                expired: false,
            },
        ],
        downloads: [],
        queue: [],
        browserRecords: [],
        rates: {},
        activeQueueKey: null,
    });
    assert.equal(summary.tone, 'complete');
    assert.equal(summary.confirmedPercent, 100);
    assert.equal(summary.completionSignature, 'u1');
});

void test('flags attention when nothing is in flight and items need review or failed', () => {
    const summary = computeTransferToastSummary({
        uploads: [
            {
                id: 'u9',
                name: 'broken.zip',
                state: 'failed',
                total_bytes: '100',
                ingress_bytes: '50',
                confirmed_bytes: '0',
                verified: false,
                expired: false,
            },
        ],
        downloads: [],
        queue: [],
        browserRecords: [],
        rates: {},
        activeQueueKey: null,
    });
    assert.equal(summary.tone, 'attention');
    assert.equal(summary.attentionCount, 1);
    assert.equal(summary.hasActivity, true);
});
