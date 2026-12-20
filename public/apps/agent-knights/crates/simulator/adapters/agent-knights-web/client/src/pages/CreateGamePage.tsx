import { Container, Paper, Stack, Text, Title } from '@mantine/core'

export const CreateGamePage = () => (
  <Container py="xl" size="md">
    <Stack gap="md">
      <Title order={1}>Create game</Title>
      <Paper withBorder p="md">
        <Text c="dimmed" size="sm">
          The admin game-creation form will live here.
        </Text>
      </Paper>
    </Stack>
  </Container>
)
