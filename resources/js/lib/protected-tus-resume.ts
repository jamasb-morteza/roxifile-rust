import { sha256OfflineFile } from './offlineSha256.ts';
import { blobSize, browserRequest, resourcePath, uploadBytes } from './tus-client.ts';
import { parseByteCount } from './byte-units.ts';

export type ProtectedResumeReceipt = Readonly<{
    path: string;
    length: string;
    sha256: string;
}>;

const sourceHeader = 'Roxifile-Ciphertext-SHA256';
const prefixHeader = 'Roxifile-Committed-SHA256';

// The caller supplies the original, already-encrypted immutable Blob and
// the receipt from registration, never a fresh encryption of a plaintext file.
export async function resumeProtectedUpload(
    receipt: ProtectedResumeReceipt,
    source: Blob,
    signal: AbortSignal,
    onOffset: (offset: bigint) => void,
    onRetry: (ms: number) => void,
    request = browserRequest,
    sleep?: (ms: number, signal: AbortSignal) => Promise<void>,
): Promise<void> {
    const path = resourcePath(receipt.path);
    const size = blobSize(source);
    const expected = receipt.sha256;
    const check = () => signal.throwIfAborted();
    if (size < 80n || parseByteCount(receipt.length) !== size || !/^[0-9a-f]{64}$/.test(expected))
        throw new Error('Ciphertext source identity mismatch');
    check();
    const header = await source.slice(0, 64).arrayBuffer();
    check();
    if (new TextDecoder().decode(header.slice(0, 8)) !== 'ROXIF001') throw new Error('Ciphertext header mismatch');
    if ((await sha256OfflineFile(source, check)) !== expected) throw new Error('Ciphertext source identity mismatch');
    let committed = 0n;
    const prefix = async (offset: bigint) => sha256OfflineFile(source.slice(0, Number(offset)), check);

    await uploadBytes(
        path,
        source,
        signal,
        onOffset,
        onRetry,
        async (resource, init) => {
            check();
            const headers = new Headers(init.headers);
            headers.set(sourceHeader, expected);
            if (init.method === 'PATCH') {
                const offset = parseByteCount(headers.get('Upload-Offset'));
                if (offset !== committed || offset > size) throw new Error('Protected upload offset changed');
                headers.set(prefixHeader, await prefix(offset));
            }
            check();
            const response = await request(resource, { ...init, headers });
            check();
            if (init.method === 'HEAD' && response.status === 200) {
                const offset = parseByteCount(response.headers.get('Upload-Offset'));
                if (
                    parseByteCount(response.headers.get('Upload-Length')) !== size ||
                    offset < committed ||
                    offset > size
                )
                    throw new Error('Protected upload offset changed');
                if (response.headers.get(prefixHeader) !== (await prefix(offset)))
                    throw new Error('Committed ciphertext prefix mismatch');
                if (offset === size && response.headers.get('Roxifile-Protected-Integrity') !== 'sha256-verified')
                    throw new Error('Missing complete ciphertext verification');
                committed = offset;
            }
            if (init.method === 'PATCH' && response.status === 204) {
                const offset = parseByteCount(response.headers.get('Upload-Offset'));
                const body = init.body;
                if (!(body instanceof Blob) || offset !== committed + blobSize(body) || offset > size)
                    throw new Error('Unexpected protected acknowledgement');
                if (offset === size && response.headers.get('Roxifile-Protected-Integrity') !== 'sha256-verified')
                    throw new Error('Missing complete ciphertext verification');
                committed = offset;
            }
            return response;
        },
        sleep,
    );
}
