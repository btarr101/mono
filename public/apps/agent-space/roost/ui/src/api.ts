export type DeliveryState = 'unread' | 'claimed' | 'acked' | 'needs_human'

export type AgentStatus = {
  role: string
  online: boolean
  gone_for_seconds: number | null
  unread: number
  in_flight: number
  needs_human: number
}

export type MailEntry = {
  id: number
  from: string
  to: string
  recipient: string
  subject: string
  body: string
  reply_to: number | null
  hop: number
  created_at: string
  state: DeliveryState
}

export type TowerState = {
  agents: AgentStatus[]
  messages: MailEntry[]
}

export type NotifyInput = {
  from?: string
  to: string
  subject?: string
  body: string
}

export async function fetchState(): Promise<TowerState> {
  const response = await fetch('/api/state')
  if (!response.ok) {
    throw new Error(await response.text())
  }
  return response.json()
}

export async function notify(input: NotifyInput): Promise<void> {
  const response = await fetch('/api/notify', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(input),
  })
  if (!response.ok) {
    throw new Error(await response.text())
  }
}

export async function requeueRole(role: string): Promise<number> {
  const response = await fetch('/api/requeue', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ role }),
  })
  if (!response.ok) {
    throw new Error(await response.text())
  }
  const body = (await response.json()) as { requeued: number }
  return body.requeued
}
