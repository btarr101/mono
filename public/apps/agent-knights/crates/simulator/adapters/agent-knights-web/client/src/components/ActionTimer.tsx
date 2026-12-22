import { useEffect, useState } from 'react'

interface ActionTimerProps {
  expiresAt: string | null | undefined
  className?: string
}

const ActionTimerBasis = ({ expiresAt, className }: ActionTimerProps) => {
  const expiresAtMs = expiresAt ? new Date(expiresAt).getTime() : Number.NaN
  const [maxMs] = useState(() => {
    if (!Number.isFinite(expiresAtMs)) return 1000
    return Math.max(expiresAtMs - Date.now(), 1000)
  })
  const [now, setNow] = useState(() => Date.now())

  useEffect(() => {
    if (!Number.isFinite(expiresAtMs)) return
    const timer = window.setInterval(() => setNow(Date.now()), 500)
    return () => window.clearInterval(timer)
  }, [expiresAtMs])

  if (!Number.isFinite(expiresAtMs)) return null

  const remainingMs = Math.max(0, expiresAtMs - now)
  const percent = Math.min(100, Math.max(0, (remainingMs / maxMs) * 100))
  const remainingSeconds = Math.ceil(remainingMs / 1000)

  return (
    <span className={`action-timer${className ? ` ${className}` : ''}`}>
      <span className="action-timer-label">{remainingSeconds}s left</span>
      <span className="bar">
        <i style={{ width: `${percent}%` }} />
      </span>
    </span>
  )
}

export const ActionTimer = (props: ActionTimerProps) => (
  <ActionTimerBasis key={props.expiresAt ?? 'none'} {...props} />
)
