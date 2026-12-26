import { useMemo } from 'react'

import type { HistoryEvent, ThoughtRecord } from '../api/types'
import { playThoughtPop } from '../audio/thought-pop'
import { useTimedBubbles } from './useTimedBubbles'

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

const thoughtSeat = (thought: ThoughtRecord) => thought.seat
const thoughtId = (thought: ThoughtRecord) => thought.thought_id

export const useThoughtBubbles = (
  thoughts: ThoughtRecord[],
  enabled: boolean,
  resetKey?: string | number,
) => {
  const { entries, pause, dismiss } = useTimedBubbles({
    items: thoughts,
    enabled,
    seat: thoughtSeat,
    id: thoughtId,
    resetKey,
    onReveal: playThoughtPop,
  })

  const bubbles = useMemo(() => {
    const next: Record<number, ThoughtBubble> = {}
    for (const [seat, entry] of Object.entries(entries)) {
      next[Number(seat)] = {
        thought: entry.item,
        count: entry.count,
        visible: entry.visible,
        paused: entry.paused,
      }
    }
    return next
  }, [entries])

  return { bubbles, pause, dismiss }
}
