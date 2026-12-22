import { Button, Container, Paper, Stack, Text, Title } from '@mantine/core'
import type { ReactNode } from 'react'
import { Link } from 'react-router'

import type { GameStatus } from '../api/types'
import { GameHeader } from './GameHeader'

interface GamePageShellProps {
  status: GameStatus
  thoughtsVisible: boolean
  onToggleThoughts: () => void
  onAdminClick: () => void
  children: ReactNode
}

export const GamePageShell = ({
  status,
  thoughtsVisible,
  onToggleThoughts,
  onAdminClick,
  children,
}: GamePageShellProps) => (
  <div className="game-page">
    <GameHeader
      status={status}
      thoughtsVisible={thoughtsVisible}
      onAdminClick={onAdminClick}
      onToggleThoughts={onToggleThoughts}
    />
    {children}
  </div>
)

interface GameNoticeProps {
  title: string
  message: ReactNode
  children?: ReactNode
}

export const GameNotice = ({ title, message, children }: GameNoticeProps) => (
  <Container pb={64} pt={24} px={16} size={860}>
    <Button component={Link} mb="md" size="compact-sm" to="/" variant="default">
      ← Back to live tables
    </Button>
    <Paper withBorder maw={520} p="lg" radius="lg">
      <Stack gap="sm">
        <Title order={2} size="h4">
          {title}
        </Title>
        <Text c="dimmed" size="sm">
          {message}
        </Text>
        {children}
      </Stack>
    </Paper>
  </Container>
)
