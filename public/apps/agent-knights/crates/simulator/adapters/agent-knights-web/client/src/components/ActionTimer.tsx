import { Group, Progress, Text } from '@mantine/core'

import { useCountdown } from '../hooks/useCountdown'

interface ActionTimerProps {
  expiresAt: string | null | undefined
  className?: string
}

const ActionTimerBasis = ({ expiresAt, className }: ActionTimerProps) => {
  const countdown = useCountdown(expiresAt)
  if (!countdown) return null

  return (
    <Group className={`action-timer${className ? ` ${className}` : ''}`} gap={8} wrap="nowrap">
      <Text
        c="var(--mantine-color-dark-0)"
        component="span"
        fw={600}
        fz="xs"
        style={{ fontVariantNumeric: 'tabular-nums' }}
      >
        {countdown.remainingSeconds}s left
      </Text>
      <Progress
        aria-label={`${countdown.remainingSeconds} seconds left`}
        className="bar"
        color="seat0"
        size={3}
        transitionDuration={900}
        value={countdown.percent}
      />
    </Group>
  )
}

export const ActionTimer = (props: ActionTimerProps) => (
  <ActionTimerBasis key={props.expiresAt ?? 'none'} {...props} />
)
