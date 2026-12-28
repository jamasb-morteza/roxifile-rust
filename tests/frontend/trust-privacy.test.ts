import assert from 'node:assert/strict';
import test from 'node:test';
import {
    OPEN_TRUST_LIMITATIONS,
    TELEGRAM_CONNECTION_TIERS,
    TELEGRAM_MTPROTO_DISCLOSURES,
    TELEGRAM_SESSION_DEVICE_NAME,
    TRUST_BOUNDARY_ROWS,
    TRUST_GUIDING_PRINCIPLE,
    disconnectStatusPresentation,
    protectionBadgeCopy,
    vaultIrreversibleLossCopy,
} from '../../resources/js/lib/trust-privacy.ts';

void test('trust boundary table covers all five honest categories in EN and FA', () => {
    assert.equal(TRUST_BOUNDARY_ROWS.length, 5);
    const ids = TRUST_BOUNDARY_ROWS.map((row) => row.id);
    assert.deepEqual(ids, ['protected-files', 'standard-files', 'recovery-kit', 'admin-audit', 'web-delivery']);
    for (const row of TRUST_BOUNDARY_ROWS) {
        assert.ok(row.category.en.length > 0 && row.category.fa.length > 0);
        assert.ok(row.whereStored.en.length > 0 && row.whereStored.fa.length > 0);
        assert.ok(row.visibility.en.length > 0 && row.visibility.fa.length > 0);
    }
    assert.ok(TRUST_GUIDING_PRINCIPLE.en.includes('opt-in'));
    assert.ok(TRUST_GUIDING_PRINCIPLE.fa.includes('خصوصی'));
    assert.ok(OPEN_TRUST_LIMITATIONS.length >= 3);
});

void test('protection badges distinguish Protected (E2EE) from Standard and warn on Recovery Kit loss', () => {
    const protEn = protectionBadgeCopy('protected', 'en');
    const stdEn = protectionBadgeCopy('standard', 'en');
    const dirEn = protectionBadgeCopy('standard-folder', 'en');
    assert.equal(protEn.label, 'Protected (E2EE)');
    assert.equal(stdEn.label, 'Standard');
    assert.notEqual(protEn.label, stdEn.label);
    assert.match(dirEn.title, /Protected/i);

    const protFa = protectionBadgeCopy('protected', 'fa');
    const stdFa = protectionBadgeCopy('standard', 'fa');
    assert.equal(protFa.label, 'محافظت‌شده (E2EE)');
    assert.equal(stdFa.label, 'معمولی');
    assert.notEqual(protFa.label, stdFa.label);

    assert.match(vaultIrreversibleLossCopy('en'), /roxifile-recovery-v1/);
    assert.match(vaultIrreversibleLossCopy('fa'), /roxifile-recovery-v1/);
});

void test('telegram connection tiers are ordered strictly from lowest to highest access in EN and FA', () => {
    assert.equal(TELEGRAM_SESSION_DEVICE_NAME, 'RoxiFile Web');
    assert.deepEqual(
        TELEGRAM_CONNECTION_TIERS.map((tier) => tier.id),
        ['managed', 'bot', 'personal'],
    );
    assert.deepEqual(
        TELEGRAM_CONNECTION_TIERS.map((tier) => tier.order),
        [1, 2, 3],
    );
    for (const tier of TELEGRAM_CONNECTION_TIERS) {
        assert.ok(tier.title.en.length > 0 && tier.title.fa.length > 0);
        assert.ok(tier.badge.en.length > 0 && tier.badge.fa.length > 0);
        assert.ok(tier.description.en.length > 0 && tier.description.fa.length > 0);
    }
});

void test('MTProto disclosure card covers all honest pre-login guarantees in EN and FA', () => {
    assert.ok(TELEGRAM_MTPROTO_DISCLOSURES.length >= 5);
    const allEn = TELEGRAM_MTPROTO_DISCLOSURES.map((d) => d.en).join(' ');
    const allFa = TELEGRAM_MTPROTO_DISCLOSURES.map((d) => d.fa).join(' ');
    for (const needle of [
        /APP_KEY/,
        /zero-knowledge/i,
        /2FA/,
        /RPC-only/i,
        /QR/,
        /RoxiFile Web/,
        /secondary/i,
        /ROXIF001/,
    ]) {
        assert.match(allEn, needle);
    }
    for (const needle of [/APP_KEY/, /zero-knowledge/i, /2FA/, /RPC/, /QR/, /RoxiFile Web/, /دوم/, /ROXIF001/]) {
        assert.match(allFa, needle);
    }
});

void test('disconnect status distinguishes confirmed remote sign-out from local-only with Telegram device steps', () => {
    const confirmedEn = disconnectStatusPresentation('user_disconnected_remote_signed_out', 'en');
    assert.equal(confirmedEn.kind, 'remote_signed_out');
    assert.equal(confirmedEn.tone, 'positive');
    assert.equal(confirmedEn.requiresManualDeviceCheck, false);
    assert.match(confirmedEn.deviceSteps, /RoxiFile Web/);
    assert.match(confirmedEn.deviceSteps, /Telegram → Settings → Devices/);

    const confirmedFa = disconnectStatusPresentation('user_disconnected_remote_signed_out', 'fa');
    assert.equal(confirmedFa.kind, 'remote_signed_out');
    assert.match(confirmedFa.shortLabel, /تأیید شد/);
    assert.match(confirmedFa.deviceSteps, /RoxiFile Web/);

    const localOnlyEn = disconnectStatusPresentation('user_disconnected_local_only', 'en');
    assert.equal(localOnlyEn.kind, 'local_only');
    assert.equal(localOnlyEn.tone, 'warning');
    assert.equal(localOnlyEn.requiresManualDeviceCheck, true);
    assert.match(localOnlyEn.badgeLabel, /unconfirmed/i);
    assert.match(localOnlyEn.deviceSteps, /RoxiFile Web/);
    assert.match(localOnlyEn.deviceSteps, /Terminate Session/);

    const localOnlyFa = disconnectStatusPresentation('user_disconnected_local_only', 'fa');
    assert.equal(localOnlyFa.kind, 'local_only');
    assert.equal(localOnlyFa.requiresManualDeviceCheck, true);
    assert.match(localOnlyFa.shortLabel, /تأیید نشد/);
    assert.match(localOnlyFa.deviceSteps, /RoxiFile Web/);

    const generic = disconnectStatusPresentation('user_disconnected', 'en');
    assert.equal(generic.kind, 'disconnected');
    assert.equal(generic.tone, 'neutral');
    assert.equal(generic.requiresManualDeviceCheck, false);
});
