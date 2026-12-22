import {
  Alert,
  Button,
  Center,
  Container,
  Group,
  Loader,
  Paper,
  Stack,
  Text,
  Title,
} from '@mantine/core'
import { Link, useNavigate } from 'react-router'

import { AdminLoginForm } from '../components/AdminLoginForm'
import { useAuthStatus } from '../hooks/useAuth'

export const AdminLoginPage = () => {
  const navigate = useNavigate()
  const auth = useAuthStatus()

  if (auth.state === 'loading') {
    return (
      <Container pb={64} pt={24} px={16} size={860}>
        <Center py="xl">
          <Stack align="center" gap="sm">
            <Loader color="accent" />
            <Text c="dimmed" size="sm">
              Checking admin session…
            </Text>
          </Stack>
        </Center>
      </Container>
    )
  }

  if (auth.state === 'error') {
    return (
      <Container mt={40} px="md" size={420}>
        <Paper withBorder p="lg" radius="lg">
          <Stack gap="sm">
            <Title order={1} size="h4">
              Could not check admin session
            </Title>
            <Alert color="danger" p="xs" variant="light">
              {auth.message}
            </Alert>
            <Group gap="sm" mt="xs">
              <Button variant="filled" onClick={auth.retry}>
                Retry
              </Button>
              <Button component={Link} to="/" variant="default">
                ← Live tables
              </Button>
            </Group>
          </Stack>
        </Paper>
      </Container>
    )
  }

  if (auth.state === 'admin') {
    return (
      <Container mt={40} px="md" size={420}>
        <Paper withBorder p="lg" radius="lg">
          <Stack gap="sm">
            <Title order={1} size="h4">
              Signed in
            </Title>
            <Text c="dimmed" size="sm">
              You are signed in as {auth.username ?? 'admin'}.
            </Text>
            <Group gap="sm" mt="xs">
              <Button component={Link} to="/" variant="filled">
                Live tables
              </Button>
              <Button component={Link} to="/create" variant="default">
                Create game
              </Button>
            </Group>
          </Stack>
        </Paper>
      </Container>
    )
  }

  return (
    <Container mt={40} px="md" size={420}>
      <Paper withBorder p="lg" radius="lg">
        <Stack gap="sm">
          <Title order={1} size="h4">
            Admin sign in
          </Title>
          <Text c="dimmed" size="sm">
            Spectating is open to everyone. Sign in to create and administer games.
          </Text>
          <AdminLoginForm onSuccess={() => navigate('/')} />
          <Group gap="sm" mt="xs">
            <Button component={Link} to="/" variant="default">
              ← Live tables
            </Button>
          </Group>
        </Stack>
      </Paper>
    </Container>
  )
}
