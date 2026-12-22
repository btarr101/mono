import { Button, Code, Container, Paper, Stack, Text, Title } from '@mantine/core'
import { Link, useRouteError } from 'react-router'

import { apiErrorMessage } from '../api/client'

export const ErrorPage = () => {
  const error = useRouteError()

  return (
    <Container pb={64} pt={24} px={16} size={860}>
      <Paper withBorder maw={520} p="lg" radius="lg">
        <Stack gap="sm">
          <Title order={1} size="h4">
            Something went wrong
          </Title>
          <Text c="dimmed" size="sm">
            The requested screen failed to load.
          </Text>
          <Code block fz="xs">
            {apiErrorMessage(error)}
          </Code>
          <Button component={Link} mt="xs" to="/" variant="default">
            ← Live tables
          </Button>
        </Stack>
      </Paper>
    </Container>
  )
}
