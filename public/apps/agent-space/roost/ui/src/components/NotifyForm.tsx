import { Autocomplete, Button, Group, Stack, Text, Textarea, TextInput } from '@mantine/core'
import { useState, type FormEvent } from 'react'

import type { NotifyInput } from '../api'
import type { Status } from '../hooks/useTower'
import { Panel } from './Panel'

export type NotifyFormProps = {
  sending: boolean
  status: Status | null
  targets: string[]
  to: string
  onToChange: (to: string) => void
  onSend: (input: NotifyInput) => Promise<boolean>
}

export const NotifyForm = ({ sending, status, targets, to, onToChange, onSend }: NotifyFormProps) => {
  const [from, setFrom] = useState('human')
  const [subject, setSubject] = useState('')
  const [body, setBody] = useState('')

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const sent = await onSend({ from, to, subject: subject.trim() || undefined, body })
    if (sent) {
      setSubject('')
      setBody('')
    }
  }

  return (
    <Panel title="Send notification">
      <form onSubmit={handleSubmit}>
        <Stack gap="sm">
          <Group grow align="flex-end">
            <TextInput label="From" value={from} onChange={event => setFrom(event.currentTarget.value)} />
            <Autocomplete
              label="To"
              placeholder="agent id or role"
              required
              data={targets}
              value={to}
              onChange={onToChange}
            />
            <TextInput
              label="Subject"
              placeholder="short topic (optional)"
              value={subject}
              onChange={event => setSubject(event.currentTarget.value)}
            />
          </Group>
          <Textarea
            label="Body"
            placeholder="message"
            minRows={3}
            autosize
            value={body}
            onChange={event => setBody(event.currentTarget.value)}
          />
          <Group justify="space-between">
            <Button type="submit" loading={sending}>
              Send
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
