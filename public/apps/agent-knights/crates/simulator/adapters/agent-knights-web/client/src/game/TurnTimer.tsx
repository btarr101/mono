import { Text } from '@mantine/core'

import { useNow } from '../hooks/useCountdown'

const formatElapsed = (startedAt: number, now: number) => {
  const totalSeconds = Math.max(0, Math.floor((now - startedAt) / 1000))
  const hours = Math.floor(totalSeconds / 3600)
  const minutes = Math.floor((totalSeconds % 3600) / 60)
  const seconds = totalSeconds % 60
  const clock = `${minutes}:${String(seconds).padStart(2, '0')}`
  return hours > 0
    ? `${hours}:${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`
    : clock
}

interface TurnTimerProps {
  startedAt: number | null
  size?: string | number
  color?: string
  prefix?: string
}

export const TurnTimer = ({
  startedAt,
  size = 'xs',
  color = 'var(--mantine-color-dark-0)',
  prefix = '',
}: TurnTimerProps) => {
  const now = useNow(1000, startedAt !== null)
  if (startedAt === null) return null

  const elapsed = formatElapsed(startedAt, now)
  return (
    <Text
      c={color}
      component="span"
      fw={700}
      fz={size}
      style={{ fontVariantNumeric: 'tabular-nums' }}
      title="Elapsed time this turn"
    >
      {prefix}
      {elapsed}
    </Text>
  )
}
