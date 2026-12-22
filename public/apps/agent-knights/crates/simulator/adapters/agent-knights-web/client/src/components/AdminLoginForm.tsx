import { Alert, Button, Group, Stack, TextInput } from '@mantine/core'
import type { FormEvent } from 'react'
import { useState } from 'react'

import { apiErrorMessage } from '../api/client'
import { useLoginMutation } from '../hooks/useAuth'

interface AdminLoginFormProps {
  onSuccess?: () => void
  onCancel?: () => void
}

export const AdminLoginForm = ({ onSuccess, onCancel }: AdminLoginFormProps) => {
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [error, setError] = useState<string | null>(null)
  const login = useLoginMutation()

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setError(null)
    try {
      await login.mutateAsync({ username, password })
      onSuccess?.()
    } catch (caught) {
      setError(apiErrorMessage(caught))
    }
  }

  return (
    <form onSubmit={event => void submit(event)}>
      <Stack gap="sm">
        <TextInput
          autoComplete="username"
          id="admin-username"
          label="Username"
          value={username}
          onChange={event => setUsername(event.target.value)}
        />
        <TextInput
          autoComplete="current-password"
          id="admin-password"
          label="Password"
          type="password"
          value={password}
          onChange={event => setPassword(event.target.value)}
        />
        {error && (
          <Alert color="danger" p="xs" variant="light">
            {error}
          </Alert>
        )}
        <Group gap="sm" mt="sm" wrap="nowrap">
          {onCancel && (
            <Button disabled={login.isPending} variant="default" onClick={onCancel}>
              Cancel
            </Button>
          )}
          <Button disabled={login.isPending} flex={1} type="submit" variant="filled">
            {login.isPending ? 'Signing in…' : 'Sign in'}
          </Button>
        </Group>
      </Stack>
    </form>
  )
}
