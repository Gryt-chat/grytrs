package chat.gryt.core

import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.flow

internal class EventInbox<T : Any>(private val capacity: Int, private val overflow: T) {
    private class Entry<T>(val key: String?, var value: T)
    private val pending = ArrayDeque<Entry<T>>()
    private val signals = Channel<Unit>(capacity + 1)
    private var stopped = false

    @Synchronized
    fun offer(value: T, key: String? = null) {
        if (stopped) return
        if (key != null) {
            for (i in pending.lastIndex downTo 0) {
                val previous = pending[i]
                if (previous.key == null) break
                if (previous.key == key) {
                    pending.removeAt(i)
                    pending.addLast(Entry(key, value))
                    return
                }
            }
        }
        if (pending.size == capacity) {
            pending.addLast(Entry(null, overflow))
            signals.trySend(Unit)
            close()
        } else {
            pending.addLast(Entry(key, value))
            signals.trySend(Unit)
        }
    }

    @Synchronized
    fun close() {
        stopped = true
        signals.close()
    }

    val events = flow {
        for (signal in signals) {
            emit(synchronized(this@EventInbox) { pending.removeFirst().value })
        }
    }
}
