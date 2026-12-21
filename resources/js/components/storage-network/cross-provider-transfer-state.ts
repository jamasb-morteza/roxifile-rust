export type TransferRoute =
    | 'telegram_to_s3'
    | 's3_to_telegram'
    | 'telegram_to_mesh'
    | 'mesh_to_telegram'
    | 'telegram_migrate';
export type TransferOperation = 'copy' | 'move' | 'migrate';

export function operationForRoute(route: TransferRoute, selected: TransferOperation): TransferOperation {
    if (route === 'telegram_migrate') return 'migrate';
    if (route === 'telegram_to_mesh' || route === 'mesh_to_telegram') return 'copy';
    return selected === 'migrate' ? 'copy' : selected;
}

export type TransferRouteState = {
    status: string;
    source_kind: string;
    destination_kind: string;
    bytes_total?: string;
    bytes_transferred?: string;
};

export function waitingMessage(
    transfer: TransferRouteState,
): 'mesh_destination' | 'mesh_source' | 'telegram_destination' | 'generic' | null {
    if (transfer.status !== 'in_progress') return null;
    if (transfer.destination_kind === 'mesh') return 'mesh_destination';
    if (
        transfer.source_kind === 'mesh' &&
        (!transfer.bytes_total || transfer.bytes_total === '0' || transfer.bytes_total !== transfer.bytes_transferred)
    )
        return 'mesh_source';
    if (transfer.destination_kind === 'telegram') return 'telegram_destination';
    return 'generic';
}
