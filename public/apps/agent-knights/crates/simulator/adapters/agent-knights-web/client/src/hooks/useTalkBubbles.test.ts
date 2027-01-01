import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { GameMessage } from '../api/types'
import { TalkBubbleStore } from './useTalkBubbles'

const message = (messageId: number, seat = 0): GameMessage =>
  ({
    message_id: messageId,
    game_id: 'g',
    seat,
    player_name: `P${seat}`,
    text: `line ${messageId}`,
    round: 1,
    turn: 1,
    phase: null,
    created_at: '2026-01-01T00:00:00Z',
  }) as GameMessage

beforeEach(() => {
  vi.useFakeTimers()
  ;(globalThis as unknown as { window: unknown }).window = {
    setTimeout: (handler: TimerHandler, timeout?: number) => setTimeout(handler, timeout),
    clearTimeout: (id?: number) => clearTimeout(id),
  }
})

afterEach(() => {
  vi.useRealTimers()
  delete (globalThis as { window?: unknown }).window
})

describe('TalkBubbleStore', () => {
  it('bubbles new arrivals even when nothing is speaking, lingering longer', () => {
    const store = new TalkBubbleStore()
    store.sync({ messages: [message(1)], enabled: true, speakingMessageId: null })
    expect(store.getSnapshot()).toEqual({})

    store.sync({ messages: [message(1), message(2, 1)], enabled: true, speakingMessageId: null })
    const bubble = store.getSnapshot()[1]
    expect(bubble?.message.message_id).toBe(2)
    expect(bubble?.visible).toBe(true)
    expect(bubble?.speaking).toBe(false)

    vi.advanceTimersByTime(9_000)
    expect(store.getSnapshot()[1]?.visible).toBe(true)
    vi.advanceTimersByTime(1_100)
    expect(store.getSnapshot()[1]?.visible).toBe(false)
    vi.advanceTimersByTime(500)
    expect(store.getSnapshot()[1]).toBeUndefined()
  })

  it('keeps a spoken bubble up while its clip plays and lingers briefly after', () => {
    const store = new TalkBubbleStore()
    store.sync({ messages: [message(1)], enabled: true, speakingMessageId: null })
    store.sync({ messages: [message(1), message(2, 1)], enabled: true, speakingMessageId: 2 })
    expect(store.getSnapshot()[1]?.speaking).toBe(true)

    vi.advanceTimersByTime(30_000)
    expect(store.getSnapshot()[1]?.visible).toBe(true)

    store.sync({ messages: [message(1), message(2, 1)], enabled: true, speakingMessageId: null })
    expect(store.getSnapshot()[1]?.speaking).toBe(false)
    vi.advanceTimersByTime(1_500 + 400 + 50)
    expect(store.getSnapshot()[1]).toBeUndefined()
  })
})
