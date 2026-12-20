import { Container, Paper, Stack, Text, Title } from '@mantine/core'
import { useParams } from 'react-router'

export const GamePage = () => {
  const { gameId } = useParams()

  return (
    <Container py="xl" size="md">
      <Stack gap="md">
        <Title order={1}>Game</Title>
        <Paper withBorder p="md">
          <Stack gap="xs">
            <Text fw={600}>{gameId ?? 'Unknown game'}</Text>
            <Text c="dimmed" size="sm">
              The spectator table, board, history, messages, and thoughts views will live here.
            </Text>
          </Stack>
        </Paper>
      </Stack>
    </Container>
  )
}
