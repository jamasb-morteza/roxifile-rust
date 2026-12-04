import assert from "node:assert/strict";
import { test } from "node:test";
import {
    checkedRangeEnd,
    formatByteCount,
    MAX_BYTE_COUNT,
    parseByteCount,
} from "../../resources/js/lib/byte-units.ts";

test("decimal strings preserve full signed BIGINT range", () => {
    for (const n of [0n, 9007199254740993n, MAX_BYTE_COUNT]) {
        assert.equal(parseByteCount(formatByteCount(n)), n);
    }
});

test("rejects unsafe and noncanonical wire values", () => {
    for (const value of [
        1, null, "", "-1", "+1", "01", "1.0", "1e3", " 1", "1\n",
        "9223372036854775808", "۱",
    ]) {
        assert.throws(() => parseByteCount(value), RangeError);
    }
    assert.throws(() => formatByteCount(-1n), RangeError);
    assert.throws(() => formatByteCount(MAX_BYTE_COUNT + 1n), RangeError);
});

test("half-open byte ranges cannot exceed file size", () => {
    assert.equal(checkedRangeEnd(8n, 4n, 12n), 12n);
    assert.equal(checkedRangeEnd(12n, 0n, 12n), 12n);
    assert.throws(() => checkedRangeEnd(12n, 1n, 12n), RangeError);
    assert.throws(() => checkedRangeEnd(MAX_BYTE_COUNT, 1n, MAX_BYTE_COUNT), RangeError);
    assert.throws(() => checkedRangeEnd(0n, -1n, 12n), RangeError);
});
