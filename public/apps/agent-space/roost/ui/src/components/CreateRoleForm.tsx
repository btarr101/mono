import { Button, Group, Stack, Text, Textarea, TextInput } from '@mantine/core'
import { useState, type FormEvent } from 'react'

import type { CreateAgentInput } from '../api'
import type { Status } from '../hooks/useTower'
import { Panel } from './Panel'

export type CreateRoleFormProps = {
  creating: boolean
  status: Status | null
  onCreate: (input: CreateAgentInput) => Promise<boolean>
}

export const CreateRoleForm = ({ creating, status, onCreate }: CreateRoleFormProps) => {

  const [displayName, setDisplayName] = useState('')
  const [role, setRole] = useState('')
  const [instructions, setInstructions] = useState('')
  const [workspace, setWorkspace] = useState('.')

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const created = await onCreate({
      id: role.trim(),
      display_name: displayName.trim() || undefined,
      role: role.trim(),
      instructions: instructions.trim() || undefined,
      workspace: workspace.trim() || undefined,
    })
    if (created) {

      setDisplayName('')
      setRole('')
      setInstructions('')
      setWorkspace('.')
    }
  }

  return (
    <Panel title="Create role">
      <form onSubmit={handleSubmit}>
        <Stack gap="sm">
          <Group grow align="flex-end">
            <TextInput
              label="Role"
              description="Also used as the agent ID; letters, numbers, hyphens, or underscores"
              required
              maxLength={64}
              value={role}
              onChange={event => setRole(event.currentTarget.value)}
            />
            <TextInput
              label="Display name"
              value={displayName}
              onChange={event => setDisplayName(event.currentTarget.value)}
            />
          </Group>
          <Textarea
            label="Role instructions"
            placeholder="Instructions used when this agent's Zed thread is created"
            required
            minRows={3}
            autosize
            value={instructions}
            onChange={event => setInstructions(event.currentTarget.value)}
          />
          <TextInput
            label="Workspace"
            description="Filesystem path for the agent; defaults to the current directory"
            value={workspace}
            onChange={event => setWorkspace(event.currentTarget.value)}
          />
          <Group justify="space-between">
            <Button type="submit" loading={creating}>
              Create role
            </Button>
            {status && (
              <Text size="sm" c={status.ok ? 'green' : 'red'}>
                {status.text}
              </Text>
            )}
          </Group>
        </Stack>
      </form>
    </Panel>
  )
}
