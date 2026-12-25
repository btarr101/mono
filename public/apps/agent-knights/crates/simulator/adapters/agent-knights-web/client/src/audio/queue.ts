import type { SeatVoiceProfile } from './voices'

export const MAX_PENDING = 6
export const MAX_SPEAK_CHARS = 600

export interface NarrationItem {
  messageId: number
  seat: number
  playerName: string
  text: string
  profile: SeatVoiceProfile | null
  /** Server-synthesized clip; when set, playback uses the audio element instead of Web Speech. */
  clipUrl?: string | null
}

/**
 * Advance the autoplay watermark over a message snapshot. The first snapshot
 * only establishes the baseline (including an empty one), so history and seeded
 * greetings are never spoken on load while the first message posted afterwards
 * is still announced.
 */
export const advanceWatermark = <T extends { message_id: number }>(
  messages: readonly T[],
  previous: number | null,
): { watermark: number; fresh: T[] } => {
  const maxId = messages.reduce((max, message) => Math.max(max, message.message_id), 0)
  if (previous === null) return { watermark: maxId, fresh: [] }
  if (maxId <= previous) return { watermark: previous, fresh: [] }
  return {
    watermark: maxId,
    fresh: messages
      .filter(message => message.message_id > previous)
      .sort((left, right) => left.message_id - right.message_id),
  }
}

/** Plain text for speech: collapse whitespace and cut long messages at a word boundary. */
export const normalizeSpeechText = (text: string, maxChars = MAX_SPEAK_CHARS): string => {
  const collapsed = text.replace(/\s+/g, ' ').trim()
  if (collapsed.length <= maxChars) return collapsed
  const slice = collapsed.slice(0, maxChars)
  const lastSpace = slice.lastIndexOf(' ')
  const cut = lastSpace > maxChars * 0.6 ? slice.slice(0, lastSpace) : slice
  return cut.trimEnd()
}

/**
 * Pending narration queue: ascending message order, deduped by message id, with
 * a bounded backlog that drops the oldest unspoken items when full.
 */
export class NarrationQueue {
  private pending: NarrationItem[] = []

  get length() {
    return this.pending.length
  }

  enqueue(item: NarrationItem): boolean {
    if (this.pending.some(existing => existing.messageId === item.messageId)) return false
    this.pending.push(item)
    this.pending.sort((left, right) => left.messageId - right.messageId)
    if (this.pending.length > MAX_PENDING) this.pending.splice(0, this.pending.length - MAX_PENDING)
    return true
  }

  next(): NarrationItem | undefined {
    return this.pending.shift()
  }

  clear() {
    this.pending = []
  }
}
