import { useCallback, useEffect, useState, useSyncExternalStore } from 'react'

const DEFAULT_DURATION_MS = 10_000

export interface TimedBubbleEntry<T> {
  item: T
  itemId: number
  count: number
  visible: boolean
  paused: boolean
}

export interface TimedBubblesOptions<T> {
  items: T[]
  enabled: boolean
  seat: (item: T) => number
  id: (item: T) => number
  resetKey?: string | number
  onReveal?: () => void
}

class TimedBubbleStore<T> {
  private snapshot: Record<number, TimedBubbleEntry<T>> = {}
  private listeners = new Set<() => void>()
  private seen = new Map<number, number>()
  private timers = new Map<number, number>()
  private enabled = false
  private primed = false
  private resetKey: string | number | undefined

  subscribe = (listener: () => void) => {
    this.listeners.add(listener)
    return () => {
      this.listeners.delete(listener)
    }
  }

  getSnapshot = () => this.snapshot

  private publish(next: Record<number, TimedBubbleEntry<T>>) {
    this.snapshot = next
    for (const listener of this.listeners) listener()
  }

  private clearTimers() {
    for (const timer of this.timers.values()) window.clearTimeout(timer)
    this.timers.clear()
  }

  private scheduleHide(seat: number, itemId: number) {
    const existing = this.timers.get(seat)
    if (existing !== undefined) window.clearTimeout(existing)
    const timer = window.setTimeout(() => {
      this.timers.delete(seat)
      const bubble = this.snapshot[seat]
      if (!bubble || bubble.itemId !== itemId || bubble.paused) return
      this.publish({ ...this.snapshot, [seat]: { ...bubble, visible: false } })
    }, DEFAULT_DURATION_MS)
    this.timers.set(seat, timer)
  }

  sync({ items, enabled, seat, id, resetKey, onReveal }: TimedBubblesOptions<T>) {
    if (resetKey !== this.resetKey) {
      const hadSnapshot = Object.keys(this.snapshot).length > 0
      this.resetKey = resetKey
      this.seen.clear()
      this.clearTimers()
      this.enabled = false
      this.primed = false
      this.snapshot = {}
      if (hadSnapshot) this.publish({})
    }

    if (!enabled) {
      this.primed = false
      if (!this.enabled && Object.keys(this.snapshot).length === 0) return
      this.enabled = false
      this.clearTimers()
      this.publish({})
      return
    }

    this.enabled = true
    const latestBySeat = new Map<number, T>()
    for (const item of items) {
      const seatId = seat(item)
      const existing = latestBySeat.get(seatId)
      if (!existing || id(item) > id(existing)) latestBySeat.set(seatId, item)
    }

    // Existing history at page open (or when a live feed/toggle first turns on)
    // only sets the baseline: bubbles pop for what arrives afterwards, never for
    // the most recent old thoughts/messages.
    if (!this.primed) {
      this.primed = true
      for (const [seatId, item] of latestBySeat) this.seen.set(seatId, id(item))
      if (Object.keys(this.snapshot).length > 0) {
        this.clearTimers()
        this.publish({})
      }
      return
    }

    let changed = false
    let revealed = false
    const next = { ...this.snapshot }
    for (const [seatId, item] of latestBySeat) {
      const itemId = id(item)
      const seenId = this.seen.get(seatId)
      if (seenId !== undefined && itemId <= seenId) continue
      this.seen.set(seatId, itemId)
      const existing = this.snapshot[seatId]
      next[seatId] = {
        item,
        itemId,
        count: existing?.visible ? existing.count + 1 : 1,
        visible: true,
        paused: false,
      }
      this.scheduleHide(seatId, itemId)
      changed = true
      revealed = true
    }

    for (const seatKey of Object.keys(next).map(Number)) {
      if (!latestBySeat.has(seatKey)) {
        delete next[seatKey]
        changed = true
      }
    }

    if (changed) this.publish(next)
    if (revealed) onReveal?.()
  }

  pause(seat: number, paused: boolean) {
    const bubble = this.snapshot[seat]
    if (!bubble) return
    if (paused) {
      const timer = this.timers.get(seat)
      if (timer !== undefined) {
        window.clearTimeout(timer)
        this.timers.delete(seat)
      }
    } else if (bubble.visible) {
      this.scheduleHide(seat, bubble.itemId)
    }
    if (bubble.paused === paused) return
    this.publish({ ...this.snapshot, [seat]: { ...bubble, paused } })
  }

  dismiss(seat: number) {
    const timer = this.timers.get(seat)
    if (timer !== undefined) {
      window.clearTimeout(timer)
      this.timers.delete(seat)
    }
    if (!this.snapshot[seat]) return
    const next = { ...this.snapshot }
    delete next[seat]
    this.publish(next)
  }

  stop() {
    this.clearTimers()
  }
}

export const useTimedBubbles = <T>({
  items,
  enabled,
  seat,
  id,
  resetKey,
  onReveal,
}: TimedBubblesOptions<T>) => {
  const [store] = useState(() => new TimedBubbleStore<T>())
  const entries = useSyncExternalStore(store.subscribe, store.getSnapshot)

  useEffect(() => {
    store.sync({ items, enabled, seat, id, resetKey, onReveal })
  }, [store, items, enabled, seat, id, resetKey, onReveal])

  useEffect(() => () => store.stop(), [store])

  const pause = useCallback(
    (seatId: number, paused: boolean) => store.pause(seatId, paused),
    [store],
  )
  const dismiss = useCallback((seatId: number) => store.dismiss(seatId), [store])

  return { entries, pause, dismiss }
}
