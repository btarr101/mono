import { Button, Checkbox, Group, Stack, Text, Textarea, TextInput } from '@mantine/core'
import { useState, type FormEvent } from 'react'

import type { CreateAgentInput } from '../api'
import type { Status } from '../hooks/useTower'
import { Panel } from './Panel'

export type CreateAgentFormProps = {
  creating: boolean
  status: Status | null
  onCreate: (input: CreateAgentInput) => Promise<boolean>
}

export const CreateAgentForm = ({ creating, status, onCreate }: CreateAgentFormProps) => {
  const [role, setRole] = useState('')
  const [id, setId] = useState('')
  const [displayName, setDisplayName] = useState('')
  const [workspace, setWorkspace] = useState('')
  const [instructions, setInstructions] = useState('')
  const [autostart, setAutostart] = useState(false)

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const trimmedRole = role.trim()
    const created = await onCreate({
      id: id.trim() || trimmedRole,
      role: trimmedRole,
      display_name: displayName.trim() || undefined,
      workspace: workspace.trim() || undefined,
      instructions: instructions.trim() || undefined,
      autostart,
    })
    if (created) {
      setRole('')
      setId('')
      setDisplayName('')
      setWorkspace('')
      setInstructions('')
      setAutostart(false)
    }
  }

  return (
    <Panel title="Create role / agent">
      <form onSubmit={handleSubmit}>
        <Stack gap="sm">
          <Text c="dimmed" size="xs">
            Each role is one managed agent with its own Zed thread.
          </Text>
          <Group grow align="flex-end">
            <TextInput
              label="Role"
              placeholder="dev-agent"
              required
              value={role}
              onChange={event => setRole(event.currentTarget.value)}
            />
            <TextInput
              label="Agent id"
              placeholder="defaults to role"
              value={id}
              onChange={event => setId(event.currentTarget.value)}
            />
            <TextInput
              label="Display name"
              placeholder="optional"
              value={displayName}
              onChange={event => setDisplayName(event.currentTarget.value)}
            />
          </Group>
          <Group grow align="flex-end">
            <TextInput
              label="Workspace"
              placeholder="optional"
              value={workspace}
              onChange={event => setWorkspace(event.currentTarget.value)}
            />
          </Group>
          <Textarea
            label="Instructions"
            placeholder="charter text (optional; otherwise .roost/roles/<role>.md is used)"
            minRows={3}
            autosize
            value={instructions}
            onChange={event => setInstructions(event.currentTarget.value)}
          />
          <Group justify="space-between">
            <Checkbox
              label="Create thread now"
              checked={autostart}
              onChange={event => setAutostart(event.currentTarget.checked)}
            />
            <Group gap="sm">
              {status && (
                <Text size="sm" c={status.ok ? 'green' : 'red'}>
                  {status.text}
                </Text>
              )}
              <Button type="submit" loading={creating}>
                Create
              </Button>
            </Group>
          </Group>
        </Stack>
      </form>
    </Panel>
  )
}
