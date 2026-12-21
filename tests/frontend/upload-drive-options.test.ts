import assert from 'node:assert/strict';
import test from 'node:test';
import {
    automaticUploadDrive,
    formatUploadDriveCards,
} from '../../resources/js/components/transfers/upload-drive-options.ts';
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

void test('private and bot drives are never automatic, even when they are the only options', () => {
    const chat = {
        id: '17',
        session_id: '9',
        account_label: 'Work',
        label: 'Example',
        destination_title: 'Jane',
        destination_kind: 'private_chat',
        recipient_id: '9007199254740993',
        is_default: true,
    };
    const bot = {
        ...chat,
        id: '18',
        destination_kind: 'bot_chat',
        destination_title: 'Chat robot',
        recipient_id: '9007199254740994',
    };
    const saved = { ...chat, id: '19', destination_kind: 'saved_messages', recipient_id: undefined, is_default: false };
    assert.equal(automaticUploadDrive([chat, bot]), undefined);
    assert.equal(automaticUploadDrive([chat, bot, saved], bot.id)?.id, saved.id);
    const cards = formatUploadDriveCards([chat, bot], 'en');
    assert.deepEqual(
        cards.map((c) => c.kind),
        ['private_chat', 'bot_chat'],
    );
    assert.equal(cards[0].title, 'Jane');
    assert.match(cards[0].description, /9007199254740993/);
    assert.ok(cards.every((c) => !c.isDefault && c.badge === 'Manual only'));
});
