import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef } from 'react'

import { fetchResumeStatus, startResume } from '../api/games'
import type { ResumePhase } from '../api/types'

interface ResumePanelProps {
  gameId: string
  onReady?: () => void
  onOpenLive?: () => void
}

const phases: Array<{ phase: ResumePhase; label: string }> = [
  { phase: 'preparing_setup', label: 'Preparing setup' },
  { phase: 'loading_action_log', label: 'Loading action log' },
  { phase: 'replaying', label: 'Replaying' },
  { phase: 'ready', label: 'Ready' },
]

const phaseIndex = (phase: ResumePhase) => {
  const index = phases.findIndex(candidate => candidate.phase === phase)
  return index === -1 ? 0 : index
}

export const ResumePanel = ({ gameId, onReady, onOpenLive }: ResumePanelProps) => {
  const queryClient = useQueryClient()
  const readyNotifiedRef = useRef(false)

  const query = useQuery({
    queryKey: ['resume', gameId],
    queryFn: () => fetchResumeStatus(gameId),
    retry: false,
    refetchInterval: result => (result.state.data?.state === 'resuming' ? 500 : false),
  })

  const start = useMutation({
    mutationFn: () => startResume(gameId),
    onSuccess: status => {
      queryClient.setQueryData(['resume', gameId], status)
      void queryClient.invalidateQueries({ queryKey: ['resume', gameId] })
    },
  })

  const status = query.data

  useEffect(() => {
    if (status?.state === 'ready' && !readyNotifiedRef.current) {
      readyNotifiedRef.current = true
      onReady?.()
    }
  }, [status?.state, onReady])

  if (!status) {
    return (
      <div>
        <p>
          {query.isLoading
            ? 'Checking resume status…'
            : 'This persisted game is not live yet. Resume it to replay the action log and reopen the table.'}
        </p>
        <div className="admin-row">
          <button
            className="btn primary"
            disabled={start.isPending || query.isLoading}
            type="button"
            onClick={() => start.mutate()}
          >
            {start.isPending ? 'Starting…' : 'Resume game'}
          </button>
        </div>
        {start.error && <div className="auth-error">{String(start.error)}</div>}
      </div>
    )
  }

  const currentPhase = phaseIndex(status.phase)
  const failed = status.state === 'failed'

  return (
    <div>
      <p>
        {status.state === 'ready'
          ? 'Resume complete — the table is live.'
          : failed
            ? 'Resume failed.'
            : `Replaying persisted action log — ${status.replayed_actions} / ${status.total_actions} actions.`}
      </p>
      <div className="progress">
        <i style={{ width: `${status.progress_percent}%` }} />
      </div>
      <div className="admin-row">
        {phases.map((step, index) => (
          <span
            className="pill"
            key={step.phase}
            style={{
              color: !failed && index === currentPhase ? 'var(--accent)' : undefined,
            }}
          >
            {step.label}
          </span>
        ))}
        {failed && (
          <span className="pill" style={{ color: '#ff9a9d' }}>
            Failed
          </span>
        )}
      </div>
      {status.message && <div className="auth-error">{status.message}</div>}
      {start.error && <div className="auth-error">{String(start.error)}</div>}
      <div className="admin-row" style={{ marginTop: 10 }}>
        {failed && (
          <button
            className="btn"
            disabled={start.isPending}
            type="button"
            onClick={() => start.mutate()}
          >
            {start.isPending ? 'Retrying…' : 'Retry'}
          </button>
        )}
        {status.state === 'ready' && onOpenLive && (
          <button className="btn primary" type="button" onClick={onOpenLive}>
            Open live table
          </button>
        )}
      </div>
    </div>
  )
}
