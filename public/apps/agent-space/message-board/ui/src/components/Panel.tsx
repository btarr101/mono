import { Paper, Stack, Title } from '@mantine/core'
import type { ReactNode } from 'react'

export type PanelProps = {
  title: string
  children: ReactNode
}

export const Panel = ({ title, children }: PanelProps) => (
  <Paper withBorder radius="md" p="md">
    <Stack gap="sm">
      <Title order={4}>{title}</Title>
      {children}
    </Stack>
  </Paper>
)
