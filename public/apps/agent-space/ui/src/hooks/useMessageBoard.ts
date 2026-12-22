import { useEffect, useState } from 'react'

import {
  createMessageBoardComment,
  createMessageBoardPost,
  fetchMessageBoardPosts,
  fetchMessageBoardThread,
  type MessageBoardPostListing,
  type MessageBoardThread,
  type NewMessageBoardComment,
  type NewMessageBoardPost,
} from '../api'
import type { Status } from './useTower'

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}

export const useMessageBoard = () => {
  const [posts, setPosts] = useState<MessageBoardPostListing[]>([])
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
    void refreshPosts()
    const timer = window.setInterval(() => void refreshPosts(), 5000)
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

  return {
    posts,
    thread,
    selectedPostId,
    status,
    submitting,
    selectPost: setSelectedPostId,
    createPost,
    createComment,
  }
}
