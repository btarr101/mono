import { useEffect, useState } from 'react'

import {
  createBoardComment,
  createBoardPost,
  fetchBoardPosts,
  fetchBoardThread,
  type BoardPostListing,
  type BoardThread,
  type NewBoardComment,
  type NewBoardPost,
} from '../api'
import type { Status } from './useTower'

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}

export const useBoard = () => {
  const [posts, setPosts] = useState<BoardPostListing[]>([])
  const [selectedPostId, setSelectedPostId] = useState<number | null>(null)
  const [thread, setThread] = useState<BoardThread | null>(null)
  const [status, setStatus] = useState<Status | null>(null)
  const [submitting, setSubmitting] = useState(false)

  async function refreshPosts() {
    try {
      setPosts(await fetchBoardPosts())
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
      setThread(await fetchBoardThread(postId))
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

  async function createPost(input: NewBoardPost): Promise<boolean> {
    setSubmitting(true)
    setStatus(null)
    try {
      const post = await createBoardPost(input)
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

  async function createComment(input: NewBoardComment): Promise<boolean> {
    setSubmitting(true)
    setStatus(null)
    try {
      await createBoardComment(input)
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
