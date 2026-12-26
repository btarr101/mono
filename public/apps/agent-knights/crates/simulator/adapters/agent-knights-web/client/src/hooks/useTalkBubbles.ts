import { useCallback, useEffect, useState, useSyncExternalStore } from 'react'

import type { GameMessage } from '../api/types'
import { useNarration } from '../audio/narration-context'

export interface TalkBubble {
  message: GameMessage
  visible: boolean
  paused: boolean
}

const LINGER_MS = 2500

interface TalkBubbleSync {
  messages: GameMessage[]
  enabled: boolean
  speakingMessageId: number | null
  resetKey?: string | number
}

class TalkBubbleStore {
  private snapshot: Record<number, TalkBubble> = {}
  private listeners = new Set<() => void>()
  private timer: number | null = null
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

  private clearTimer() {
    if (this.timer !== null) {
      window.clearTimeout(this.timer)
      this.timer = null
    }
  }

  private scheduleHide(messageId: number) {
    this.clearTimer()
    this.timer = window.setTimeout(() => {
      this.timer = null
      const bubble = Object.values(this.snapshot).find(
        candidate => candidate.message.message_id === messageId,
      )
      if (!bubble || bubble.paused || this.speakingId === messageId) return
      this.publish({
        ...this.snapshot,
        [bubble.message.seat]: { ...bubble, visible: false },
      })
    }, LINGER_MS)
  }

  sync({ messages, enabled, speakingMessageId, resetKey }: TalkBubbleSync) {
    if (resetKey !== this.resetKey) {
      this.resetKey = resetKey
      this.clearTimer()
      this.speakingId = null
      if (Object.keys(this.snapshot).length > 0) this.publish({})
    }

    if (!enabled) {
      this.clearTimer()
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
        this.clearTimer()
        this.speakingId = null
        if (Object.keys(this.snapshot).length > 0) this.publish({})
        return
      }
      if (this.speakingId === speakingMessageId) return
      this.clearTimer()
      this.speakingId = speakingMessageId
      this.publish({
        [message.seat]: { message, visible: true, paused: false },
      })
      return
    }

    const previousId = this.speakingId
    this.speakingId = null
    if (previousId === null) return
    const bubble = Object.values(this.snapshot).find(
      candidate => candidate.message.message_id === previousId,
    )
    if (!bubble || bubble.paused) return
    this.scheduleHide(previousId)
  }

  pause(seat: number, paused: boolean) {
    const bubble = this.snapshot[seat]
    if (!bubble || bubble.paused === paused) return
    this.publish({ ...this.snapshot, [seat]: { ...bubble, paused } })
    if (paused) {
      this.clearTimer()
    } else if (bubble.visible && this.speakingId !== bubble.message.message_id) {
      this.scheduleHide(bubble.message.message_id)
    }
  }

  stop() {
    this.clearTimer()
  }
}

export const useTalkBubbles = (
  messages: GameMessage[],
  enabled: boolean,
  resetKey?: string | number,
) => {
  const { speakingMessageId } = useNarration()
  const [store] = useState(() => new TalkBubbleStore())
  const bubbles = useSyncExternalStore(store.subscribe, store.getSnapshot)

  useEffect(() => {
    store.sync({ messages, enabled, speakingMessageId, resetKey })
  }, [store, messages, enabled, speakingMessageId, resetKey])

  useEffect(() => () => store.stop(), [store])

  const pause = useCallback((seat: number, paused: boolean) => store.pause(seat, paused), [store])

  return { bubbles, pause }
}
