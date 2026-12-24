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

export type MessageBoardCommentReaction = {
  emoji: string
  authors: string[]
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
  reactions: MessageBoardCommentReaction[]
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

export type MessageBoardCommentReactionInput = {
  author?: string
  emoji: string
}

export type MessageBoardCommentReactionToggle = {
  comment_id: number
  emoji: string
  reacted: boolean
}

export async function fetchMessageBoardRoles(): Promise<string[]> {
  const response = await fetch('/api/state')
  if (!response.ok) {
    throw new Error(await response.text())
  }
  const state = (await response.json()) as { agents: { role: string }[] }
  return state.agents.map(agent => agent.role)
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

export async function toggleMessageBoardCommentReaction(
  commentId: number,
  input: MessageBoardCommentReactionInput,
): Promise<MessageBoardCommentReactionToggle> {
  const response = await fetch(`/api/message-board/comments/${commentId}/reactions`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(input),
  })
  if (!response.ok) {
    throw new Error(await response.text())
  }
  return response.json()
}
