import { describe, expect, it } from 'vitest'

import {
  advanceWatermark,
  MAX_PENDING,
  MAX_SPEAK_CHARS,
  NarrationQueue,
  normalizeSpeechText,
} from './queue'
import type { SeatVoiceProfile } from './voices'

const profile: SeatVoiceProfile = { voiceURI: 'v0', lang: 'en-US', pitch: 0.85, rate: 1 }

const item = (messageId: number) => ({
  messageId,
  seat: 0,
  playerName: 'Alice',
  text: `message ${messageId}`,
  profile,
})

describe('NarrationQueue', () => {
  it('returns items in ascending message order even when enqueued out of order', () => {
    const queue = new NarrationQueue()
    expect(queue.enqueue(item(3))).toBe(true)
    expect(queue.enqueue(item(1))).toBe(true)
    expect(queue.enqueue(item(2))).toBe(true)
    expect([queue.next()?.messageId, queue.next()?.messageId, queue.next()?.messageId]).toEqual([
      1, 2, 3,
    ])
    expect(queue.next()).toBeUndefined()
  })

  it('dedupes by message id', () => {
    const queue = new NarrationQueue()
    expect(queue.enqueue(item(1))).toBe(true)
    expect(queue.enqueue(item(1))).toBe(false)
    expect(queue.length).toBe(1)
  })

  it('drops the oldest unspoken items when the backlog is full', () => {
    const queue = new NarrationQueue()
    for (let id = 1; id <= MAX_PENDING + 2; id += 1) queue.enqueue(item(id))
    expect(queue.length).toBe(MAX_PENDING)
    expect(queue.next()?.messageId).toBe(3)
  })

  it('clears pending items', () => {
    const queue = new NarrationQueue()
    queue.enqueue(item(1))
    queue.enqueue(item(2))
    queue.clear()
    expect(queue.length).toBe(0)
    expect(queue.next()).toBeUndefined()
  })
})

describe('advanceWatermark', () => {
  it('sets the baseline on the first snapshot, including an empty one', () => {
    expect(advanceWatermark([], null)).toEqual({ watermark: 0, fresh: [] })
    expect(advanceWatermark([{ message_id: 5 }], null)).toEqual({ watermark: 5, fresh: [] })
    expect(advanceWatermark([{ message_id: 1 }], 0)).toEqual({
      watermark: 1,
      fresh: [{ message_id: 1 }],
    })
  })

  it('returns only messages newer than the watermark in ascending order', () => {
    const result = advanceWatermark([{ message_id: 4 }, { message_id: 2 }, { message_id: 5 }], 2)
    expect(result.watermark).toBe(5)
    expect(result.fresh.map(message => message.message_id)).toEqual([4, 5])
  })

  it('keeps the watermark when nothing is newer', () => {
    expect(advanceWatermark([{ message_id: 2 }], 2)).toEqual({ watermark: 2, fresh: [] })
  })
})

describe('normalizeSpeechText', () => {
  it('collapses whitespace', () => {
    expect(normalizeSpeechText('  hello\n\n  world  ')).toBe('hello world')
  })

  it('does not truncate short text', () => {
    expect(normalizeSpeechText('short message')).toBe('short message')
  })

  it('truncates long text at a word boundary without exceeding the bound', () => {
    const text = 'word '.repeat(300).trim()
    const normalized = normalizeSpeechText(text)
    expect(normalized.length).toBeLessThanOrEqual(MAX_SPEAK_CHARS)
    expect(text.startsWith(normalized)).toBe(true)
    expect(normalized.endsWith('word')).toBe(true)
  })
})
