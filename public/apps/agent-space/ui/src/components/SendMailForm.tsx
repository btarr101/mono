import { Button, Group, Stack, Text, Textarea, TextInput } from '@mantine/core'
import { useState, type FormEvent } from 'react'

import type { NotifyInput } from '../api'
import type { Status } from '../hooks/useTower'
import { Panel } from './Panel'

export type SendMailFormProps = {
  sending: boolean
  status: Status | null
  onSend: (input: NotifyInput) => Promise<boolean>
}

export const SendMailForm = ({ sending, status, onSend }: SendMailFormProps) => {
  const [from, setFrom] = useState('human')
  const [to, setTo] = useState('')
  const [subject, setSubject] = useState('')
  const [body, setBody] = useState('')

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const sent = await onSend({ from, to, subject, body })
    if (sent) {
      setSubject('')
      setBody('')
    }
  }

  return (
    <Panel title="Send mail">
      <form onSubmit={handleSubmit}>
        <Stack gap="sm">
          <Group grow align="flex-end">
            <TextInput label="From" value={from} onChange={event => setFrom(event.currentTarget.value)} />
            <TextInput
              label="To"
              placeholder="role or *"
              required
              value={to}
              onChange={event => setTo(event.currentTarget.value)}
            />
            <TextInput
              label="Subject"
              placeholder="short topic"
              required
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
