import type { SeatVoiceProfile } from './voices'

export const MAX_PENDING = 6
export const MAX_SPEAK_CHARS = 600

export interface NarrationItem {
  messageId: number
  seat: number
  playerName: string
  text: string
  profile: SeatVoiceProfile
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
