import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { GameMessage } from '../api/types'
import { TalkBubbleStore } from './useTalkBubbles'

const message = (message_id: number, seat: number) => ({ message_id, seat }) as GameMessage

describe('TalkBubbleStore', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.stubGlobal('window', globalThis)
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  it('keeps the previous seat bubble lingering without speaking when the next seat starts', () => {
    const store = new TalkBubbleStore()
    const first = message(1, 0)
    const second = message(2, 1)

    store.sync({ messages: [first], enabled: true, speakingMessageId: 1 })
    expect(store.getSnapshot()[0]).toMatchObject({ visible: true, speaking: true })

    store.sync({ messages: [first, second], enabled: true, speakingMessageId: 2 })
    expect(store.getSnapshot()[0]).toMatchObject({ visible: true, speaking: false })
    expect(store.getSnapshot()[1]).toMatchObject({ visible: true, speaking: true })

    vi.advanceTimersByTime(1_499)
    expect(store.getSnapshot()[0]?.visible).toBe(true)
    vi.advanceTimersByTime(1)
    expect(store.getSnapshot()[0]?.visible).toBe(false)
    vi.advanceTimersByTime(400)
    expect(store.getSnapshot()[0]).toBeUndefined()
    expect(store.getSnapshot()[1]).toMatchObject({ visible: true, speaking: true })
  })
})
