import { useMemo } from 'react'

import type { GameMessage } from '../api/types'
import { useTimedBubbles } from './useTimedBubbles'

export interface TalkBubble {
  message: GameMessage
  visible: boolean
  paused: boolean
}

const messageSeat = (message: GameMessage) => message.seat
const messageId = (message: GameMessage) => message.message_id

export const useTalkBubbles = (
  messages: GameMessage[],
  enabled: boolean,
  resetKey?: string | number,
) => {
  const { entries, pause } = useTimedBubbles({
    items: messages,
    enabled,
    seat: messageSeat,
    id: messageId,
    resetKey,
  })

  const bubbles = useMemo(() => {
    const next: Record<number, TalkBubble> = {}
    for (const [seat, entry] of Object.entries(entries)) {
      next[Number(seat)] = {
        message: entry.item,
        visible: entry.visible,
        paused: entry.paused,
      }
    }
    return next
  }, [entries])

  return { bubbles, pause }
}
