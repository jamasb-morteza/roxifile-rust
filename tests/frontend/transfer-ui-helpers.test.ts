import assert from 'node:assert/strict';
import test from 'node:test';
import {
    inferTransferMime,
    sumBigIntRates,
    transferProgressPercent,
    transferToneForState,
} from '../../resources/js/lib/transfer-ui-helpers.ts';

void test('inferTransferMime maps common extensions and ignores extensionless names', () => {
    assert.equal(inferTransferMime('track.MP3'), 'audio/mpeg');
    assert.equal(inferTransferMime('song.flac'), 'audio/mpeg');
    assert.equal(inferTransferMime('cover.webp'), 'image/jpeg');
    assert.equal(inferTransferMime('clip.mkv'), 'video/mp4');
    assert.equal(inferTransferMime('report.pdf'), 'application/pdf');
    assert.equal(inferTransferMime('archive.tar.gz'), 'application/zip');
    assert.equal(inferTransferMime('sheet.xlsx'), 'text/csv');
    assert.equal(inferTransferMime('notes.md'), 'text/plain');
    assert.equal(inferTransferMime('config.JSON'), 'application/json');
    assert.equal(inferTransferMime('README'), null);
    assert.equal(inferTransferMime('.env'), null);
    assert.equal(inferTransferMime('file.'), null);
    assert.equal(inferTransferMime('blob.unknownext'), null);
});

void test('transferToneForState classifies transfer states and expired override', () => {
    assert.equal(transferToneForState('completed'), 'complete');
    assert.equal(transferToneForState('ready'), 'complete');
    assert.equal(transferToneForState('failed'), 'danger');
    assert.equal(transferToneForState('expired'), 'danger');
    assert.equal(transferToneForState('transferring', true), 'danger');
    assert.equal(transferToneForState('completed', true), 'complete');
    assert.equal(transferToneForState('cancelled', true), 'neutral');
    for (const waiting of ['paused', 'retry_waiting', 'needs_review', 'reselect', 'review', 'offline']) {
        assert.equal(transferToneForState(waiting), 'waiting');
    }
    for (const active of [
        'transferring',
        'publishing',
        'verifying',
        'ready_to_publish',
        'ingress',
        'encrypt',
        'create',
        'fingerprint',
    ]) {
        assert.equal(transferToneForState(active), 'active');
    }
    assert.equal(transferToneForState('queued'), 'neutral');
});

void test('transferProgressPercent handles zero, huge BigInt, clamp, and malformed inputs', () => {
    assert.equal(transferProgressPercent('0', '0', false), 0);
    assert.equal(transferProgressPercent('0', '0', true), 100);
    assert.equal(transferProgressPercent('50', '200', false), 25);
    assert.equal(transferProgressPercent('9007199254740993', '18014398509481986', false), 50);
    assert.equal(transferProgressPercent('500', '200', false), 100);
    assert.equal(transferProgressPercent('bad', '100', false), 0);
    assert.equal(transferProgressPercent('bad', '100', true), 100);
});

void test('sumBigIntRates aggregates positive rates safely', () => {
    assert.equal(sumBigIntRates([]), 0n);
    assert.equal(sumBigIntRates([1024n, 0n, 2048n, -5n, 9007199254740993n]), 9007199254744065n);
});
