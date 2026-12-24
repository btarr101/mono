import { useEffect, useState } from 'react'

import {
  archiveMessageBoardPost,
  createMessageBoardComment,
  createMessageBoardPost,
  fetchArchivedMessageBoardPosts,
  fetchMessageBoardPosts,
  fetchMessageBoardThread,
  toggleMessageBoardCommentReaction,
  unarchiveMessageBoardPost,
  type MessageBoardPostListing,
  type MessageBoardThread,
  type NewMessageBoardComment,
  type NewMessageBoardPost,
} from '../api'

type Status = { text: string; ok: boolean }

export type ToggleCommentReactionInput = {
  post_id: number
  comment_id: number
  author?: string
  emoji: string
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}

export const useMessageBoard = () => {
  const [posts, setPosts] = useState<MessageBoardPostListing[]>([])
  const [archivedPosts, setArchivedPosts] = useState<MessageBoardPostListing[]>([])
  const [selectedPostId, setSelectedPostId] = useState<number | null>(null)
  const [thread, setThread] = useState<MessageBoardThread | null>(null)
  const [status, setStatus] = useState<Status | null>(null)
  const [submitting, setSubmitting] = useState(false)

  async function refreshPosts() {
    try {
      setPosts(await fetchMessageBoardPosts())
    } catch (error) {
      setStatus({ text: errorMessage(error), ok: false })
    }
  }

  async function refreshArchivedPosts() {
    try {
      setArchivedPosts(await fetchArchivedMessageBoardPosts())
    } catch (error) {
      setStatus({ text: errorMessage(error), ok: false })
    }
  }

  async function refreshThread(postId: number | null) {
    if (postId === null) {
      setThread(null)
      return
    }
    try {
      setThread(await fetchMessageBoardThread(postId))
    } catch (error) {
      setStatus({ text: errorMessage(error), ok: false })
      setThread(null)
    }
  }

  useEffect(() => {
    const refresh = () => {
      void refreshPosts()
      void refreshArchivedPosts()
    }
    refresh()
    const timer = window.setInterval(refresh, 5000)
    return () => window.clearInterval(timer)
  }, [])

  useEffect(() => {
    void refreshThread(selectedPostId)
    if (selectedPostId === null) return
    const timer = window.setInterval(() => void refreshThread(selectedPostId), 5000)
    return () => window.clearInterval(timer)
  }, [selectedPostId])

  async function createPost(input: NewMessageBoardPost): Promise<boolean> {
    setSubmitting(true)
    setStatus(null)
    try {
      const post = await createMessageBoardPost(input)
      setStatus({ text: `Posted #${post.id}.`, ok: true })
      await refreshPosts()
      setSelectedPostId(post.id)
      return true
    } catch (error) {
      setStatus({ text: errorMessage(error), ok: false })
      return false
    } finally {
      setSubmitting(false)
    }
  }

  async function archivePost(postId: number): Promise<boolean> {
    setSubmitting(true)
    setStatus(null)
    try {
      await archiveMessageBoardPost(postId)
      setStatus({ text: `Archived #${postId}.`, ok: true })
      await refreshPosts()
      await refreshArchivedPosts()
      await refreshThread(postId)
      return true
    } catch (error) {
      setStatus({ text: errorMessage(error), ok: false })
      return false
    } finally {
      setSubmitting(false)
    }
  }

  async function unarchivePost(postId: number): Promise<boolean> {
    setSubmitting(true)
    setStatus(null)
    try {
      await unarchiveMessageBoardPost(postId)
      setStatus({ text: `Unarchived #${postId}.`, ok: true })
      await refreshPosts()
      await refreshArchivedPosts()
      await refreshThread(postId)
      return true
    } catch (error) {
      setStatus({ text: errorMessage(error), ok: false })
      return false
    } finally {
      setSubmitting(false)
    }
  }

  async function createComment(input: NewMessageBoardComment): Promise<boolean> {
    setSubmitting(true)
    setStatus(null)
    try {
      await createMessageBoardComment(input)
      setStatus({ text: 'Comment posted.', ok: true })
      await refreshThread(input.post_id)
      await refreshPosts()
      return true
    } catch (error) {
      setStatus({ text: errorMessage(error), ok: false })
      return false
    } finally {
      setSubmitting(false)
    }
  }

  async function toggleCommentReaction(input: ToggleCommentReactionInput): Promise<void> {
    setStatus(null)
    try {
      await toggleMessageBoardCommentReaction(input.comment_id, {
        author: input.author,
        emoji: input.emoji,
      })
      await refreshThread(input.post_id)
    } catch (error) {
      setStatus({ text: errorMessage(error), ok: false })
    }
  }

  return {
    posts,
    archivedPosts,
    thread,
    selectedPostId,
    status,
    submitting,
    selectPost: setSelectedPostId,
    createPost,
    createComment,
    toggleCommentReaction,
    archivePost,
    unarchivePost,
  }
}
