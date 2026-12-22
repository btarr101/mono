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
import type { ReactNode } from 'react'
import { Link } from 'react-router'

import { useAuthStatus } from '../hooks/useAuth'

interface AdminGateProps {
  children: ReactNode
  loadingText?: string
}

export const AdminGate = ({
  children,
  loadingText = 'Checking admin session…',
}: AdminGateProps) => {
  const auth = useAuthStatus()

  if (auth.state === 'loading') {
    return (
      <Container px={16} py={24} size={860}>
        <Center py="xl">
          <Stack align="center" gap="sm">
            <Loader color="accent" />
            <Text c="dimmed" size="sm">
              {loadingText}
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

  if (auth.state === 'anonymous') {
    return (
      <Container mt={40} px="md" size={420}>
        <Paper withBorder p="lg" radius="lg">
          <Stack gap="sm">
            <Title order={1} size="h4">
              Admin sign in required
            </Title>
            <Text c="dimmed" size="sm">
              Only the admin can create games. Spectating is open to everyone.
            </Text>
            <Group gap="sm" mt="xs">
              <Button component={Link} to="/admin/login" variant="filled">
                Sign in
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

  return <>{children}</>
}
