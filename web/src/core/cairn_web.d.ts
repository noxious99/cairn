/* tslint:disable */
/* eslint-disable */

export class Core {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Show writes that have been stored.
     */
    absorb(w: string): void;
    add_note(input: string): string;
    add_point(_new: string): string;
    answer(id: string, text: string): string;
    /**
     * Any other change, e.g. something for the Shelf.
     */
    change(op: string): string;
    clashing(): string;
    companion_count(id: string): number;
    due(limit: number): string;
    edit_note(id: string, patch: string, base?: string | null): string;
    edit_point(id: string, edit: string): string;
    empty_trash(): string;
    find_points(q: string, limit: number): string;
    /**
     * The note, or `null`.
     */
    get(id: string): string;
    graph(): string;
    guess_subject(source?: string | null, url?: string | null): string | undefined;
    constructor(stored: string);
    not_yet(id: string): string;
    opened(id: string): string;
    points(): string;
    purge(id: string): string;
    put_back(point: string): string;
    /**
     * What to store after the server's answer.
     */
    received(reply: string): string;
    refile(id: string, subject: string, everywhere: boolean): string;
    remove_point(id: string): string;
    restore(id: string): string;
    search(q: string, recent: boolean, limit: number): string;
    seq(): number;
    settle(id: string, keep: string): string;
    snooze(id: string, days?: number | null): string;
    stats(): string;
    tags(): string;
    topics(): string;
    trash(id: string): string;
    trashed(): string;
}

/**
 * A window title without the browser's name and unread counts.
 */
export function clean_source(title: string): string;

/**
 * Fold a change into the one before it. `None` if it doesn't carry on from it.
 */
export function join(first: string, next: string): string | undefined;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_core_free: (a: number, b: number) => void;
    readonly clean_source: (a: number, b: number) => [number, number];
    readonly core_absorb: (a: number, b: number, c: number) => [number, number];
    readonly core_add_note: (a: number, b: number, c: number) => [number, number, number, number];
    readonly core_add_point: (a: number, b: number, c: number) => [number, number, number, number];
    readonly core_answer: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly core_change: (a: number, b: number, c: number) => [number, number, number, number];
    readonly core_clashing: (a: number) => [number, number, number, number];
    readonly core_companion_count: (a: number, b: number, c: number) => number;
    readonly core_due: (a: number, b: number) => [number, number, number, number];
    readonly core_edit_note: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number, number];
    readonly core_edit_point: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly core_empty_trash: (a: number) => [number, number, number, number];
    readonly core_find_points: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly core_get: (a: number, b: number, c: number) => [number, number, number, number];
    readonly core_graph: (a: number) => [number, number, number, number];
    readonly core_guess_subject: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly core_new: (a: number, b: number) => [number, number, number];
    readonly core_not_yet: (a: number, b: number, c: number) => [number, number, number, number];
    readonly core_opened: (a: number, b: number, c: number) => [number, number, number, number];
    readonly core_points: (a: number) => [number, number, number, number];
    readonly core_purge: (a: number, b: number, c: number) => [number, number, number, number];
    readonly core_put_back: (a: number, b: number, c: number) => [number, number, number, number];
    readonly core_received: (a: number, b: number, c: number) => [number, number, number, number];
    readonly core_refile: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly core_remove_point: (a: number, b: number, c: number) => [number, number, number, number];
    readonly core_restore: (a: number, b: number, c: number) => [number, number, number, number];
    readonly core_search: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly core_seq: (a: number) => number;
    readonly core_settle: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly core_snooze: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly core_stats: (a: number) => [number, number, number, number];
    readonly core_tags: (a: number) => [number, number, number, number];
    readonly core_topics: (a: number) => [number, number, number, number];
    readonly core_trash: (a: number, b: number, c: number) => [number, number, number, number];
    readonly core_trashed: (a: number) => [number, number, number, number];
    readonly join: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
