import { useCallback, useEffect, useSyncExternalStore } from 'react'

import type { GameMessage } from '../api/types'
import { useNarration } from '../audio/narration-context'

export interface TalkBubble {
  message: GameMessage
  visible: boolean
  paused: boolean
  speaking: boolean
}

const LINGER_MS = 1500
const FADE_MS = 400

interface TalkBubbleSync {
  messages: GameMessage[]
  enabled: boolean
  speakingMessageId: number | null
  resetKey?: string | number
}

export class TalkBubbleStore {
  private snapshot: Record<number, TalkBubble> = {}
  private listeners = new Set<() => void>()
  private timers = new Map<number, number>()
  private speakingId: number | null = null
  private resetKey: string | number | undefined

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

  private clearTimer(seat: number) {
    const timer = this.timers.get(seat)
    if (timer === undefined) return
    window.clearTimeout(timer)
    this.timers.delete(seat)
  }

  private clearTimers() {
    for (const timer of this.timers.values()) window.clearTimeout(timer)
    this.timers.clear()
  }

  private scheduleHide(seat: number, messageId: number) {
    this.clearTimer(seat)
    const timer = window.setTimeout(() => {
      this.timers.delete(seat)
      const bubble = this.snapshot[seat]
      if (!bubble || bubble.message.message_id !== messageId || bubble.paused) return
      if (this.speakingId === messageId) return
      this.publish({
        ...this.snapshot,
        [seat]: { ...bubble, visible: false, speaking: false },
      })
      const remove = window.setTimeout(() => {
        this.timers.delete(seat)
        const current = this.snapshot[seat]
        if (!current || current.message.message_id !== messageId || current.visible) return
        const next = { ...this.snapshot }
        delete next[seat]
        this.publish(next)
      }, FADE_MS)
      this.timers.set(seat, remove)
    }, LINGER_MS)
    this.timers.set(seat, timer)
  }

  private bubbleForMessage(messageId: number): TalkBubble | undefined {
    return Object.values(this.snapshot).find(bubble => bubble.message.message_id === messageId)
  }

  private markStopped(messageId: number) {
    const bubble = this.bubbleForMessage(messageId)
    if (!bubble) return
    if (bubble.speaking) {
      this.publish({
        ...this.snapshot,
        [bubble.message.seat]: { ...bubble, speaking: false },
      })
    }
    if (!bubble.paused) this.scheduleHide(bubble.message.seat, messageId)
  }

  sync({ messages, enabled, speakingMessageId, resetKey }: TalkBubbleSync) {
    if (resetKey !== this.resetKey) {
      this.resetKey = resetKey
      this.clearTimers()
      this.speakingId = null
      if (Object.keys(this.snapshot).length > 0) this.publish({})
    }

    if (!enabled) {
      this.clearTimers()
      this.speakingId = null
      if (Object.keys(this.snapshot).length === 0) return
      this.publish({})
      return
    }

    // Speech bubbles are tied to the clip actually playing: pop when the seat
    // starts talking, then linger briefly after the clip finishes.
    if (speakingMessageId !== null) {
      const message = messages.find(candidate => candidate.message_id === speakingMessageId)
      if (!message) {
        if (this.speakingId !== null) {
          const previousId = this.speakingId
          this.speakingId = null
          this.markStopped(previousId)
        }
        return
      }
      if (this.speakingId === speakingMessageId) return
      const previousId = this.speakingId
      this.speakingId = speakingMessageId
      const next = { ...this.snapshot }
      if (previousId !== null) {
        const previous = this.bubbleForMessage(previousId)
        if (previous && previous.message.seat !== message.seat) {
          next[previous.message.seat] = { ...previous, speaking: false }
        }
      }
      next[message.seat] = { message, visible: true, paused: false, speaking: true }
      this.clearTimer(message.seat)
      this.publish(next)
      if (previousId !== null) {
        const previous = this.bubbleForMessage(previousId)
        if (previous && previous.message.seat !== message.seat && !previous.paused) {
          this.scheduleHide(previous.message.seat, previousId)
        }
      }
      return
    }

    const previousId = this.speakingId
    this.speakingId = null
    if (previousId === null) return
    this.markStopped(previousId)
  }

  pause(seat: number, paused: boolean) {
    const bubble = this.snapshot[seat]
    if (!bubble || bubble.paused === paused) return
    this.publish({ ...this.snapshot, [seat]: { ...bubble, paused } })
    if (paused) {
      this.clearTimer(seat)
    } else if (bubble.visible && this.speakingId !== bubble.message.message_id) {
      this.scheduleHide(seat, bubble.message.message_id)
    }
  }

  dismiss(seat: number) {
    this.clearTimer(seat)
    if (!this.snapshot[seat]) return
    const next = { ...this.snapshot }
    delete next[seat]
    this.publish(next)
  }

  stop() {
    this.clearTimers()
  }

  reset() {
    this.clearTimers()
    this.speakingId = null
    if (Object.keys(this.snapshot).length > 0) this.publish({})
  }
}

const store = new TalkBubbleStore()

export const useTalkBubbles = (
  messages: GameMessage[],
  enabled: boolean,
  resetKey?: string | number,
) => {
  const { speakingMessageId } = useNarration()
  const bubbles = useSyncExternalStore(store.subscribe, store.getSnapshot)

  useEffect(() => {
    store.sync({ messages, enabled, speakingMessageId, resetKey })
  }, [messages, enabled, speakingMessageId, resetKey])

  useEffect(() => () => store.reset(), [])

  const pause = useCallback((seat: number, paused: boolean) => store.pause(seat, paused), [])
  const dismiss = useCallback((seat: number) => store.dismiss(seat), [])

  return { bubbles, pause, dismiss }
}
