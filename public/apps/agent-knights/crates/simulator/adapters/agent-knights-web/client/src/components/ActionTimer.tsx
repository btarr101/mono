import { useCountdown } from '../hooks/useCountdown'

interface ActionTimerProps {
  expiresAt: string | null | undefined
  className?: string
}

const ActionTimerBasis = ({ expiresAt, className }: ActionTimerProps) => {
  const countdown = useCountdown(expiresAt)
  if (!countdown) return null

  return (
    <span className={`action-timer${className ? ` ${className}` : ''}`}>
      <span className="action-timer-label">{countdown.remainingSeconds}s left</span>
      <span className="bar">
        <i style={{ width: `${countdown.percent}%` }} />
      </span>
    </span>
  )
}

export const ActionTimer = (props: ActionTimerProps) => (
  <ActionTimerBasis key={props.expiresAt ?? 'none'} {...props} />
)
