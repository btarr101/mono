import { useEffect, useState, useSyncExternalStore } from 'react'

import type { HistoryEvent, ThoughtRecord } from '../api/types'

const BUBBLE_DURATION_MS = 9000

export interface ThoughtBubble {
  thought: ThoughtRecord
  count: number
  visible: boolean
  paused: boolean
}

export const thoughtsFromHistory = (events: HistoryEvent[]): ThoughtRecord[] =>
  events.flatMap(event =>
    event.payload.type === 'thought_recorded'
      ? [
          {
            thought_id: event.payload.thought_id,
            seat: event.payload.seat,
            text: event.payload.text,
            created_at: event.payload.created_at,
            seq: event.seq,
          },
        ]
      : [],
  )

class ThoughtBubbleStore {
  private snapshot: Record<number, ThoughtBubble> = {}
  private listeners = new Set<() => void>()
  private seen = new Map<number, number>()
  private timers = new Map<number, number>()
  private enabled = false

  subscribe = (listener: () => void) => {
    this.listeners.add(listener)
    return () => {
      this.listeners.delete(listener)
    }
  }

  getSnapshot = () => this.snapshot

  private publish(next: Record<number, ThoughtBubble>) {
    this.snapshot = next
    for (const listener of this.listeners) listener()
  }

  private clearTimers() {
    for (const timer of this.timers.values()) window.clearTimeout(timer)
    this.timers.clear()
  }

  private scheduleHide(seat: number, thoughtId: number) {
    const existing = this.timers.get(seat)
    if (existing !== undefined) window.clearTimeout(existing)
    const timer = window.setTimeout(() => {
      this.timers.delete(seat)
      const bubble = this.snapshot[seat]
      if (!bubble || bubble.thought.thought_id !== thoughtId || bubble.paused) return
      this.publish({ ...this.snapshot, [seat]: { ...bubble, visible: false } })
    }, BUBBLE_DURATION_MS)
    this.timers.set(seat, timer)
  }

  sync(thoughts: ThoughtRecord[], enabled: boolean) {
    if (!enabled) {
      if (!this.enabled && Object.keys(this.snapshot).length === 0) return
      this.enabled = false
      this.clearTimers()
      this.publish({})
      return
    }
    this.enabled = true
    const latestBySeat = new Map<number, ThoughtRecord>()
    for (const thought of thoughts) {
      const existing = latestBySeat.get(thought.seat)
      if (!existing || thought.thought_id > existing.thought_id) {
        latestBySeat.set(thought.seat, thought)
      }
    }
    let changed = false
    const next = { ...this.snapshot }
    for (const [seat, thought] of latestBySeat) {
      const existing = this.snapshot[seat]
      const isNew = this.seen.get(seat) !== thought.thought_id
      if (isNew) {
        this.seen.set(seat, thought.thought_id)
        next[seat] = {
          thought,
          count: existing?.visible ? existing.count + 1 : 1,
          visible: true,
          paused: false,
        }
        this.scheduleHide(seat, thought.thought_id)
        changed = true
      } else if (!existing || !existing.visible) {
        next[seat] = { thought, count: 1, visible: true, paused: false }
        this.scheduleHide(seat, thought.thought_id)
        changed = true
      }
    }
    for (const seat of Object.keys(next).map(Number)) {
      if (!latestBySeat.has(seat)) {
        delete next[seat]
        changed = true
      }
    }
    if (changed) this.publish(next)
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
      this.scheduleHide(seat, bubble.thought.thought_id)
    }
    if (bubble.paused === paused) return
    this.publish({ ...this.snapshot, [seat]: { ...bubble, paused } })
  }

  stop() {
    this.clearTimers()
  }
}

export const useThoughtBubbles = (thoughts: ThoughtRecord[], enabled: boolean) => {
  const [store] = useState(() => new ThoughtBubbleStore())
  const bubbles = useSyncExternalStore(store.subscribe, store.getSnapshot)

  useEffect(() => {
    store.sync(thoughts, enabled)
  }, [store, thoughts, enabled])

  useEffect(() => () => store.stop(), [store])

  return {
    bubbles,
    pause: store.pause.bind(store),
  }
}
