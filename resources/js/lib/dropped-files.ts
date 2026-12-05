export const MAX_DROPPED_FILES = 100;
export const MAX_DROPPED_DEPTH = 32;
export const MAX_DROPPED_ENTRIES = 1000;

type Entry = { name: string; isFile: boolean; isDirectory: boolean };
type FileEntry = Entry & { file: (success: (file: File) => void, error?: (error: Error) => void) => void };
type DirectoryEntry = Entry & {
    createReader: () => {
        readEntries: (success: (entries: Entry[]) => void, error?: (error: Error) => void) => void;
    };
};

export type DroppedFile = { file: File; folders: string[] };

export type DropItem = {
    getAsFile: () => File | null;
    webkitGetAsEntry?: () => Entry | null;
};

function validName(name: string): boolean {
    return name !== '' && name !== '.' && name !== '..' && !name.includes('/') && !name.includes('\\');
}

function fileFrom(entry: FileEntry): Promise<File> {
    return new Promise((resolve, reject) => entry.file(resolve, reject));
}

function readBatch(reader: ReturnType<DirectoryEntry['createReader']>): Promise<Entry[]> {
    return new Promise((resolve, reject) => reader.readEntries(resolve, reject));
}

export async function readDroppedFiles(items: ArrayLike<DropItem>): Promise<DroppedFile[]> {
    const files: DroppedFile[] = [];
    let visited = 0;

    async function walk(entry: Entry, folders: string[]): Promise<void> {
        visited += 1;
        if (visited > MAX_DROPPED_ENTRIES) throw new Error('Drop traversal limit: 1000 entries.');
        if (!validName(entry.name)) throw new Error('Invalid dropped folder path');
        if (entry.isFile) {
            if (files.length >= MAX_DROPPED_FILES) throw new Error('Drop limit: 100 files.');
            const file = await fileFrom(entry as FileEntry);
            files.push({ file, folders });
            return;
        }
        if (!entry.isDirectory) return;

        const next = [...folders, entry.name];
        if (next.length > MAX_DROPPED_DEPTH) throw new Error('Dropped folder depth limit: 32.');
        const reader = (entry as DirectoryEntry).createReader();
        while (true) {
            const children = await readBatch(reader);
            if (!children.length) return;
            for (const child of children) await walk(child, next);
        }
    }

    for (const item of Array.from(items)) {
        const entry = item.webkitGetAsEntry?.() ?? null;
        if (entry) await walk(entry, []);
        else {
            const file = item.getAsFile();
            if (!file) throw new Error('This browser cannot read dropped folders; use the folder picker.');
            visited += 1;
            if (visited > MAX_DROPPED_ENTRIES) throw new Error('Drop traversal limit: 1000 entries.');
            if (files.length >= MAX_DROPPED_FILES) throw new Error('Drop limit: 100 files.');
            const path = (file.webkitRelativePath ?? '').split('/').filter(Boolean);
            const folders = path.length ? path.slice(0, -1) : [];
            if (folders.length > MAX_DROPPED_DEPTH || folders.some((name) => !validName(name)))
                throw new Error('Invalid dropped folder path');
            files.push({ file, folders });
        }
    }

    return files;
}
