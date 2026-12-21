import { Badge, Group, Progress, Stack } from '@mantine/core'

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
    <Stack gap={6} my="xs">
      <Progress
        aria-label="Progress"
        color="accent"
        size="sm"
        transitionDuration={300}
        value={progressPercent}
      />
      <Group gap="xs">
        {phases.map((step, index) => (
          <Badge
            color={!failed && index === currentIndex ? 'accent' : 'gray'}
            key={step.phase}
            radius="xl"
            size="sm"
            tt="none"
            variant={!failed && index === currentIndex ? 'light' : 'default'}
          >
            {step.label}
          </Badge>
        ))}
        {failed && (
          <Badge color="danger" radius="xl" size="sm" tt="none" variant="light">
            Failed
          </Badge>
        )}
      </Group>
    </Stack>
  )
}
