import { Container, Paper, Stack, Text, Title } from '@mantine/core'

export const AdminLoginPage = () => (
  <Container py="xl" size="md">
    <Stack gap="md">
      <Title order={1}>Admin</Title>
      <Paper withBorder p="md">
        <Text c="dimmed" size="sm">
          Admin authentication and game controls will live here.
        </Text>
      </Paper>
    </Stack>
  </Container>
)
