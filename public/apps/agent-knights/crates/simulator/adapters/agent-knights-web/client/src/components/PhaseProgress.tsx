export interface ProgressPhase<T extends string> {
  phase: T
  label: string
}

interface PhaseProgressProps<T extends string> {
  phases: ReadonlyArray<ProgressPhase<T>>
  currentPhase: T | null
  progressPercent: number
  failed: boolean
}

export const PhaseProgress = <T extends string>({
  phases,
  currentPhase,
  progressPercent,
  failed,
}: PhaseProgressProps<T>) => {
  const currentIndex =
    currentPhase === null ? -1 : phases.findIndex(candidate => candidate.phase === currentPhase)

  return (
    <>
      <div className="progress">
        <i style={{ width: `${progressPercent}%` }} />
      </div>
      <div className="admin-row">
        {phases.map((step, index) => (
          <span
            className={`pill${!failed && index === currentIndex ? ' active' : ''}`}
            key={step.phase}
          >
            {step.label}
          </span>
        ))}
        {failed && <span className="pill danger">Failed</span>}
      </div>
    </>
  )
}
