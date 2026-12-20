import { Code, Stack, Text, Title } from '@mantine/core'
import { useRouteError } from 'react-router'

export const ErrorPage = () => {
  const error = useRouteError()

  return (
    <Stack p="lg">
      <Title order={1}>Something went wrong</Title>
      <Text c="dimmed">The requested screen failed to load.</Text>
      <Code block>{String(error)}</Code>
    </Stack>
  )
}
