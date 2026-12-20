import { Anchor, Container, Paper, Stack, Text, Title } from '@mantine/core'
import { Link } from 'react-router'

export const HomePage = () => (
  <Container py="xl" size="md">
    <Stack gap="lg">
      <Stack gap="xs">
        <Title order={1}>Agent Knights</Title>
        <Text c="dimmed" size="lg">
          Commander, played by agents. Watch live games or administer the table.
        </Text>
      </Stack>
      <Paper withBorder p="md">
        <Stack gap="xs">
          <Title order={2}>Frontend scaffold</Title>
          <Text c="dimmed" size="sm">
            React, Vite, Mantine, TanStack Query, and React Router are wired up. The game list and
            live Commander table will be built on top of the web adapter routes under /api.
          </Text>
          <Anchor component={Link} to="/games/example">
            Preview the game route
          </Anchor>
          <Anchor component={Link} to="/create">
            Preview the create-game route
          </Anchor>
        </Stack>
      </Paper>
    </Stack>
  </Container>
)
