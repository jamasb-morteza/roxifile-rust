import assert from 'node:assert/strict';
import test from 'node:test';
import {
    buildClientDownloadUrl,
    buildConnectCommand,
    buildInstallAndConnectCommand,
    buildInstallCommand,
    buildPairingDeepLink,
    normalizeClientPlatform,
    normalizePairingOrigin,
    parsePairingDeepLink,
    powershellSingleQuote,
    shellSingleQuote,
} from '../../resources/js/lib/pairing-link.ts';

void test('buildPairingDeepLink and parsePairingDeepLink roundtrip cleanly', () => {
    assert.equal(normalizePairingOrigin('  https://files.example.com/// '), 'https://files.example.com');
    const url = buildPairingDeepLink('https://files.example.com/', 'rxp_abc123', 'Pixel 9');
    assert.equal(url, 'roxifile://pair?server=https%3A%2F%2Ffiles.example.com&code=rxp_abc123&name=Pixel+9');
    const parsed = parsePairingDeepLink(url);
    assert.deepEqual(parsed, {
        server: 'https://files.example.com',
        code: 'rxp_abc123',
        name: 'Pixel 9',
    });
});

void test('parsePairingDeepLink extracts embedded link and rejects invalid inputs', () => {
    const pasted =
        'Tap this link on phone: roxifile://pair?server=http%3A%2F%2F192.168.1.10%3A8000&code=rxp_token99 thanks';
    assert.deepEqual(parsePairingDeepLink(pasted), {
        server: 'http://192.168.1.10:8000',
        code: 'rxp_token99',
    });

    assert.equal(parsePairingDeepLink('https://example.com'), null);
    assert.equal(parsePairingDeepLink('roxifile://pair?server=https://x.test&code=wrong'), null);
    assert.equal(parsePairingDeepLink('roxifile://pair?server=ftp://x.test&code=rxp_abc'), null);
});

void test('install and connect command builders quote links safely per OS', () => {
    assert.equal(normalizeClientPlatform('nas'), 'linux');
    assert.equal(normalizeClientPlatform('Windows'), 'windows');
    assert.equal(shellSingleQuote("a'b"), "'a'\\''b'");
    assert.equal(powershellSingleQuote("a'b"), "'a''b'");

    assert.equal(
        buildInstallCommand('https://files.example.com/', 'linux'),
        'curl -fsSL https://files.example.com/clients/linux/install.sh | sh',
    );
    assert.equal(
        buildInstallCommand('https://files.example.com', 'nas'),
        'curl -fsSL https://files.example.com/clients/linux/install.sh | sh',
    );
    assert.equal(
        buildInstallCommand('https://files.example.com', 'macos'),
        'curl -fsSL https://files.example.com/clients/macos/install.sh | sh',
    );
    assert.equal(
        buildInstallCommand('https://files.example.com', 'windows'),
        'irm https://files.example.com/clients/windows/install.ps1 | iex',
    );
    assert.equal(buildInstallCommand('https://files.example.com', 'android'), null);
    assert.equal(buildInstallCommand('https://files.example.com', 'ios'), null);

    const deepLink = 'roxifile://pair?server=https%3A%2F%2Ffiles.example.com&code=rxp_demo123';
    assert.equal(
        buildInstallAndConnectCommand('https://files.example.com', 'linux', deepLink),
        `curl -fsSL https://files.example.com/clients/linux/install.sh | sh -s -- --link '${deepLink}'`,
    );
    assert.equal(
        buildInstallAndConnectCommand('https://files.example.com', 'windows', deepLink),
        `$env:ROXIFILE_PAIR_LINK='${deepLink}'; irm https://files.example.com/clients/windows/install.ps1 | iex`,
    );
    assert.equal(
        buildConnectCommand('linux', deepLink),
        `roxifile-mesh-agent connect '${deepLink}' --folder ~/RoxiFile`,
    );
    assert.equal(
        buildConnectCommand('windows', deepLink),
        `roxifile-mesh-agent.exe connect '${deepLink}' --folder "$env:USERPROFILE\\RoxiFile"`,
    );
    assert.equal(
        buildClientDownloadUrl('https://files.example.com/', 'android', 'arm64-v8a'),
        'https://files.example.com/clients/android/download?arch=arm64-v8a',
    );
    assert.equal(buildClientDownloadUrl('https://files.example.com', 'ios'), null);
});
