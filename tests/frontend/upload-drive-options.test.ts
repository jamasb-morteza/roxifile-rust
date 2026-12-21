import assert from 'node:assert/strict';
import test from 'node:test';
import { formatUploadDriveCards } from '../../resources/js/components/transfers/upload-drive-options.ts';
import {
    EMPTY_SELECT_VALUE,
    decodeSelectValue,
    encodeSelectValue,
} from '../../resources/js/components/ui/select-value.ts';

void test('select sentinel encodes and decodes empty string cleanly', () => {
    assert.equal(encodeSelectValue(''), EMPTY_SELECT_VALUE);
    assert.equal(decodeSelectValue(EMPTY_SELECT_VALUE), '');
    assert.equal(decodeSelectValue(null), '');
    assert.equal(decodeSelectValue(undefined), '');
    assert.equal(encodeSelectValue('channel'), 'channel');
    assert.equal(decodeSelectValue('channel'), 'channel');
});

void test('formatUploadDriveCards adds default badges and disambiguates duplicate labels', () => {
    const cards = formatUploadDriveCards(
        [
            {
                id: '10',
                session_id: '1',
                label: 'RoxiFile Drive',
                account_label: 'My Telegram',
                destination_kind: 'channel',
                destination_title: 'RoxiFile Drive',
                is_default: true,
            },
            {
                id: '11',
                session_id: '1',
                label: 'RoxiFile Drive',
                account_label: 'My Telegram',
                destination_kind: 'channel',
                destination_title: 'RoxiFile Drive',
                is_default: false,
            },
            {
                id: '12',
                session_id: '1',
                label: 'Saved',
                account_label: 'My Telegram',
                destination_kind: 'saved_messages',
                destination_title: null,
                is_default: false,
            },
        ],
        'fa',
    );

    assert.equal(cards.length, 3);
    assert.equal(cards[0].badge, 'پیش‌فرض ★');
    assert.equal(cards[0].kind, 'channel');
    assert.match(cards[0].description, /#10/);
    assert.match(cards[1].description, /#11/);
    assert.equal(cards[1].badge, undefined);
    assert.equal(cards[2].kind, 'saved_messages');
    assert.doesNotMatch(cards[2].description, /#12/);
});
