/**
 * AsyncQueue (= Phase 2c 内部 util)。
 *
 * push 駆動の値を `for await` で pull できる単一消費者 queue。 channel の
 * `events()` が server push / datagram demux の payload を AsyncIterable に
 * 橋渡しするのに使う。 producer は非同期境界なしで `push` / `end` を呼べる。
 */
/** push された値を AsyncIterable として配る単一消費者 queue */
export declare class AsyncQueue<T> implements AsyncIterableIterator<T> {
    #private;
    /** 未消費のまま溜まっている値の数 (= producer 側の上限判定用) */
    get size(): number;
    /** 値を 1 件投入 (= 待機中 consumer があれば即配送) */
    push(value: T): void;
    /** queue を終端 (= 以降の `next()` は done、 待機中 consumer を解放) */
    end(): void;
    next(): Promise<IteratorResult<T>>;
    /** consumer が `break` した時の cleanup hook (= queue 終端) */
    return(): Promise<IteratorResult<T>>;
    [Symbol.asyncIterator](): AsyncIterableIterator<T>;
}
//# sourceMappingURL=async_queue.d.ts.map