import { useEffect, useState, useSyncExternalStore } from 'react'

import type { GameMessage } from '../api/types'

const TALK_BUBBLE_DURATION_MS = 10_000

export interface TalkBubble {
  message: GameMessage
  visible: boolean
  paused: boolean
}

class TalkBubbleStore {
  private snapshot: Record<number, TalkBubble> = {}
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

  private publish(next: Record<number, TalkBubble>) {
    this.snapshot = next
    for (const listener of this.listeners) listener()
  }

  private clearTimers() {
    for (const timer of this.timers.values()) window.clearTimeout(timer)
    this.timers.clear()
  }

  private scheduleHide(seat: number, messageId: number) {
    const existing = this.timers.get(seat)
    if (existing !== undefined) window.clearTimeout(existing)
    const timer = window.setTimeout(() => {
      this.timers.delete(seat)
      const bubble = this.snapshot[seat]
      if (!bubble || bubble.message.message_id !== messageId || bubble.paused) return
      this.publish({ ...this.snapshot, [seat]: { ...bubble, visible: false } })
    }, TALK_BUBBLE_DURATION_MS)
    this.timers.set(seat, timer)
  }

  sync(messages: GameMessage[], enabled: boolean) {
    if (!enabled) {
      if (!this.enabled && Object.keys(this.snapshot).length === 0) return
      this.enabled = false
      this.seen.clear()
      this.clearTimers()
      this.publish({})
      return
    }
    this.enabled = true
    const latestBySeat = new Map<number, GameMessage>()
    for (const message of messages) {
      const existing = latestBySeat.get(message.seat)
      if (!existing || message.message_id > existing.message_id) {
        latestBySeat.set(message.seat, message)
      }
    }
    let changed = false
    const next = { ...this.snapshot }
    for (const [seat, message] of latestBySeat) {
      if (this.seen.get(seat) === message.message_id) continue
      this.seen.set(seat, message.message_id)
      next[seat] = { message, visible: true, paused: false }
      this.scheduleHide(seat, message.message_id)
      changed = true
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
      this.scheduleHide(seat, bubble.message.message_id)
    }
    if (bubble.paused === paused) return
    this.publish({ ...this.snapshot, [seat]: { ...bubble, paused } })
  }

  stop() {
    this.clearTimers()
  }
}

export const useTalkBubbles = (messages: GameMessage[], enabled: boolean) => {
  const [store] = useState(() => new TalkBubbleStore())
  const bubbles = useSyncExternalStore(store.subscribe, store.getSnapshot)

  useEffect(() => {
    store.sync(messages, enabled)
  }, [store, messages, enabled])

  useEffect(() => () => store.stop(), [store])

  return {
    bubbles,
    pause: store.pause.bind(store),
  }
}
