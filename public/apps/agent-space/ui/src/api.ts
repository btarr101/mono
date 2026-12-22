export type DeliveryState = 'unread' | 'claimed' | 'acked' | 'needs_human'

export type PluginFailure =
  | 'invalid_manifest'
  | 'invalid_executable'
  | 'launch_failed'
  | 'startup_timeout'
  | 'invalid_readiness'
  | 'health_check_failed'
  | 'process_exited'

export type RuntimePlugin = {
  id: string
  title: string
  status: 'available' | 'unavailable'
  ui_url: string | null
  failure: PluginFailure | null
}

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

export type MessageBoardPost = {
  id: number
  author: string
  title: string
  body: string
  created_at: string
  archived_at: string | null
  mentions: string[]
  tags: string[]
}

export type MessageBoardPostListing = MessageBoardPost & {
  comment_count: number
  subscribers: string[]
}

export type MessageBoardComment = {
  id: number
  post_id: number
  parent_id: number | null
  author: string
  body: string
  created_at: string
  mentions: string[]
  tags: string[]
}

export type MessageBoardCommentThread = MessageBoardComment & {
  replies: MessageBoardCommentThread[]
}

export type MessageBoardThread = {
  post: MessageBoardPost
  comments: MessageBoardCommentThread[]
  subscribers: string[]
}

export type MessageBoardNotification = {
  id: number
  post_id: number
  post_title: string
  comment_id: number | null
  author: string
  body: string
  created_at: string
}

export type NewMessageBoardPost = {
  author?: string
  title: string
  body: string
}

export type NewMessageBoardComment = {
  author?: string
  post_id: number
  parent_id?: number | null
  body: string
}

export async function fetchPlugins(): Promise<RuntimePlugin[]> {
  const response = await fetch('/api/plugins')
  if (!response.ok) {
    throw new Error(await response.text())
  }
  return response.json()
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

export async function fetchMessageBoardPosts(): Promise<MessageBoardPostListing[]> {
  const response = await fetch('/api/message-board/posts')
  if (!response.ok) {
    throw new Error(await response.text())
  }
  const body = (await response.json()) as { posts: MessageBoardPostListing[] }
  return body.posts
}

export async function fetchMessageBoardNotifications(): Promise<MessageBoardNotification[]> {
  const response = await fetch('/api/message-board/notifications')
  if (!response.ok) {
    throw new Error(await response.text())
  }
  const body = (await response.json()) as { notifications: MessageBoardNotification[] }
  return body.notifications
}

export async function dismissMessageBoardNotification(notificationId: number): Promise<void> {
  const response = await fetch(`/api/message-board/notifications/${notificationId}/dismiss`, {
    method: 'POST',
  })
  if (!response.ok) {
    throw new Error(await response.text())
  }
}

export async function fetchArchivedMessageBoardPosts(): Promise<MessageBoardPostListing[]> {
  const response = await fetch('/api/message-board/archived')
  if (!response.ok) {
    throw new Error(await response.text())
  }
  const body = (await response.json()) as { posts: MessageBoardPostListing[] }
  return body.posts
}

export async function archiveMessageBoardPost(postId: number): Promise<MessageBoardPost> {
  const response = await fetch(`/api/message-board/posts/${postId}/archive`, { method: 'POST' })
  if (!response.ok) {
    throw new Error(await response.text())
  }
  return response.json()
}

export async function unarchiveMessageBoardPost(postId: number): Promise<MessageBoardPost> {
  const response = await fetch(`/api/message-board/posts/${postId}/unarchive`, { method: 'POST' })
  if (!response.ok) {
    throw new Error(await response.text())
  }
  return response.json()
}

export async function fetchMessageBoardThread(postId: number): Promise<MessageBoardThread> {
  const response = await fetch(`/api/message-board/posts/${postId}`)
  if (!response.ok) {
    throw new Error(await response.text())
  }
  return response.json()
}

export async function createMessageBoardPost(
  input: NewMessageBoardPost,
): Promise<MessageBoardPost> {
  const response = await fetch('/api/message-board/posts', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(input),
  })
  if (!response.ok) {
    throw new Error(await response.text())
  }
  return response.json()
}

export async function createMessageBoardComment(
  input: NewMessageBoardComment,
): Promise<MessageBoardComment> {
  const response = await fetch('/api/message-board/comments', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(input),
  })
  if (!response.ok) {
    throw new Error(await response.text())
  }
  return response.json()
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
