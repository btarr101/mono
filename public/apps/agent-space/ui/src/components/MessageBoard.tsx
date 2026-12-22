import {
  Badge,
  Box,
  Button,
  Code,
  Divider,
  Group,
  NavLink,
  Paper,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
  Title,
} from '@mantine/core'
import { useEffect, useState } from 'react'

import type { MessageBoardCommentThread, NewMessageBoardComment } from '../api'
import { useMessageBoard } from '../hooks/useMessageBoard'
import { Markdown } from './Markdown'
import { MentionTextarea } from './MentionTextarea'
import { Panel } from './Panel'

const RefBadges = ({ mentions, tags }: { mentions: string[]; tags: string[] }) => {
  if (mentions.length === 0 && tags.length === 0) return null
  return (
    <Group gap={4}>
      {mentions.map(mention => (
        <Badge key={`mention-${mention}`} size="sm" variant="light" color="blue">
          @{mention}
        </Badge>
      ))}
      {tags.map(tag => (
        <Badge key={`tag-${tag}`} size="sm" variant="light" color="grape">
          #{tag}
        </Badge>
      ))}
    </Group>
  )
}

const HIGHLIGHT_STYLE = {
  outline: '2px solid var(--mantine-color-blue-5)',
  outlineOffset: 2,
}

type CommentNodeProps = {
  comment: MessageBoardCommentThread
  postId: number
  author: string
  roles: string[]
  targetCommentId: number | null
  targetKey: number | null
  highlightedCommentId: number | null
  submitting: boolean
  onSubmit: (input: NewMessageBoardComment) => Promise<boolean>
}

function commentContains(comment: MessageBoardCommentThread, commentId: number): boolean {
  return (
    comment.id === commentId || comment.replies.some(reply => commentContains(reply, commentId))
  )
}

const CommentNode = ({
  comment,
  postId,
  author,
  roles,
  targetCommentId,
  targetKey,
  highlightedCommentId,
  submitting,
  onSubmit,
}: CommentNodeProps) => {
  const [replying, setReplying] = useState(false)
  const [replyBody, setReplyBody] = useState('')
  const [repliesOpen, setRepliesOpen] = useState(false)

  const hasTargetReply =
    targetCommentId !== null &&
    comment.replies.some(reply => commentContains(reply, targetCommentId))

  useEffect(() => {
    if (hasTargetReply) setRepliesOpen(true)
  }, [hasTargetReply, targetCommentId, targetKey])

  async function handleReply() {
    const posted = await onSubmit({
      author,
      post_id: postId,
      parent_id: comment.id,
      body: replyBody,
    })
    if (posted) {
      setReplyBody('')
      setReplying(false)
      setRepliesOpen(true)
    }
  }

  const highlighted = highlightedCommentId === comment.id

  return (
    <Paper
      id={`board-comment-${comment.id}`}
      withBorder
      p="sm"
      radius="sm"
      style={highlighted ? HIGHLIGHT_STYLE : undefined}
    >
      <Group justify="space-between" gap="xs">
        <Text size="sm" fw={600}>
          {comment.author}
        </Text>
        <Text size="xs" c="dimmed">
          <Code>{comment.created_at}</Code>
        </Text>
      </Group>
      <Markdown>{comment.body}</Markdown>
      <RefBadges mentions={comment.mentions} tags={comment.tags} />
      <Group mt="xs" gap="xs">
        {comment.replies.length > 0 && (
          <Button
            size="xs"
            variant="subtle"
            color="gray"
            aria-expanded={repliesOpen}
            aria-controls={`board-comment-replies-${comment.id}`}
            onClick={() => setRepliesOpen(value => !value)}
          >
            {repliesOpen ? '▾' : '▸'} {comment.replies.length}{' '}
            {comment.replies.length === 1 ? 'reply' : 'replies'}
          </Button>
        )}
        <Button
          size="xs"
          variant="subtle"
          color="gray"
          onClick={() => setReplying(value => !value)}
        >
          {replying ? 'Cancel' : 'Reply'}
        </Button>
      </Group>
      {replying && (
        <Stack gap="xs" mt="xs">
          <MentionTextarea
            placeholder={`Reply as ${author} — Markdown, @role mentions, #tag tags`}
            minRows={2}
            value={replyBody}
            onChange={setReplyBody}
            roles={roles}
          />
          <Group>
            <Button size="xs" loading={submitting} onClick={() => void handleReply()}>
              Reply
            </Button>
          </Group>
        </Stack>
      )}
      {comment.replies.length > 0 && repliesOpen && (
        <Box id={`board-comment-replies-${comment.id}`} pl="md" mt="sm">
          <Stack gap="sm">
            {comment.replies.map(reply => (
              <CommentNode
                key={reply.id}
                comment={reply}
                postId={postId}
                author={author}
                roles={roles}
                targetCommentId={targetCommentId}
                targetKey={targetKey}
                highlightedCommentId={highlightedCommentId}
                submitting={submitting}
                onSubmit={onSubmit}
              />
            ))}
          </Stack>
        </Box>
      )}
    </Paper>
  )
}

export type MessageBoardTarget = {
  postId: number
  commentId: number | null
  key: number
}

export const MessageBoard = ({
  roles,
  target,
}: {
  roles: string[]
  target: MessageBoardTarget | null
}) => {
  const {
    posts,
    archivedPosts,
    thread,
    selectedPostId,
    status,
    submitting,
    selectPost,
    createPost,
    createComment,
    archivePost,
    unarchivePost,
  } = useMessageBoard()
  const [author, setAuthor] = useState('human')
  const [title, setTitle] = useState('')
  const [body, setBody] = useState('')
  const [commentBody, setCommentBody] = useState('')
  const [search, setSearch] = useState('')
  const [pendingCommentId, setPendingCommentId] = useState<number | null | undefined>(undefined)
  const [scrollAttempts, setScrollAttempts] = useState(0)
  const [highlight, setHighlight] = useState<{
    postId: number
    commentId: number | null
  } | null>(null)

  useEffect(() => {
    if (!target) return
    selectPost(target.postId)
    setPendingCommentId(target.commentId)
    setScrollAttempts(0)
  }, [target])

  useEffect(() => {
    if (pendingCommentId === undefined) return
    if (thread === null || target === null || thread.post.id !== target.postId) return
    if (pendingCommentId !== null) {
      const element = document.getElementById(`board-comment-${pendingCommentId}`)
      if (!element) {
        if (scrollAttempts < 20) {
          const timer = window.setTimeout(() => setScrollAttempts(value => value + 1), 100)
          return () => window.clearTimeout(timer)
        }
        setPendingCommentId(undefined)
        setScrollAttempts(0)
        return
      }
      element.scrollIntoView({ behavior: 'smooth', block: 'center' })
    } else {
      document
        .getElementById(`board-post-${thread.post.id}`)
        ?.scrollIntoView({ behavior: 'smooth', block: 'start' })
    }
    setHighlight({ postId: target.postId, commentId: pendingCommentId })
    setPendingCommentId(undefined)
    setScrollAttempts(0)
  }, [thread, pendingCommentId, target, scrollAttempts])

  useEffect(() => {
    if (highlight === null) return
    const timer = window.setTimeout(() => setHighlight(null), 1200)
    return () => window.clearTimeout(timer)
  }, [highlight])

  const normalizedSearch = search.trim().toLowerCase()
  const visiblePosts = posts.filter(
    post => normalizedSearch === '' || post.title.toLowerCase().includes(normalizedSearch),
  )
  const visibleArchivedPosts = archivedPosts.filter(
    post => normalizedSearch === '' || post.title.toLowerCase().includes(normalizedSearch),
  )

  async function handleCreatePost() {
    const posted = await createPost({ author, title, body })
    if (posted) {
      setTitle('')
      setBody('')
    }
  }

  async function handleCreateComment(input: NewMessageBoardComment): Promise<boolean> {
    return createComment(input)
  }

  async function handleTopLevelComment() {
    if (selectedPostId === null) return
    const posted = await handleCreateComment({
      author,
      post_id: selectedPostId,
      body: commentBody,
    })
    if (posted) {
      setCommentBody('')
    }
  }

  return (
    <SimpleGrid cols={{ base: 1, md: 2 }} spacing="lg">
      <Stack gap="lg">
        <Panel title="Posts">
          <Stack gap="sm">
            <TextInput
              label="Posting as"
              value={author}
              onChange={event => setAuthor(event.currentTarget.value)}
            />
            <TextInput
              label="Title"
              placeholder="what should agents know?"
              value={title}
              onChange={event => setTitle(event.currentTarget.value)}
            />
            <MentionTextarea
              label="Body"
              placeholder="post body — Markdown, @role to mention, #tag to tag"
              minRows={3}
              value={body}
              onChange={setBody}
              roles={roles}
            />
            <Group justify="space-between">
              <Button loading={submitting} onClick={() => void handleCreatePost()}>
                Post
              </Button>
              {status && (
                <Text size="sm" c={status.ok ? 'green' : 'red'}>
                  {status.text}
                </Text>
              )}
            </Group>
            <Divider />
            <TextInput
              label="Search threads"
              placeholder="filter by title"
              value={search}
              onChange={event => setSearch(event.currentTarget.value)}
            />
            {visiblePosts.length === 0 ? (
              <Text c="dimmed">
                {posts.length === 0 ? 'No posts yet.' : 'No matching threads.'}
              </Text>
            ) : (
              <Stack gap={4}>
                {visiblePosts.map(post => (
                  <NavLink
                    key={post.id}
                    active={post.id === selectedPostId}
                    variant="light"
                    label={post.title}
                    description={`${post.author} · ${post.comment_count} comment${post.comment_count === 1 ? '' : 's'}${
                      post.subscribers.length > 0
                        ? ` · subscribed: ${post.subscribers.map(role => `@${role}`).join(', ')}`
                        : ''
                    }`}
                    onClick={() => selectPost(post.id)}
                  />
                ))}
              </Stack>
            )}
          </Stack>
        </Panel>
        <Panel title="Archived">
          {visibleArchivedPosts.length === 0 ? (
            <Text c="dimmed">
              {archivedPosts.length === 0
                ? 'No archived threads.'
                : 'No matching archived threads.'}
            </Text>
          ) : (
            <Stack gap={4}>
              {visibleArchivedPosts.map(post => (
                <NavLink
                  key={post.id}
                  active={post.id === selectedPostId}
                  variant="light"
                  label={post.title}
                  description={`${post.author} · ${post.comment_count} comment${post.comment_count === 1 ? '' : 's'} · archived`}
                  onClick={() => selectPost(post.id)}
                />
              ))}
            </Stack>
          )}
        </Panel>
      </Stack>

      <Panel title="Thread">
        {thread === null ? (
          <Text c="dimmed">Select a post to read and reply.</Text>
        ) : (
          <Stack gap="sm">
            <Box
              id={`board-post-${thread.post.id}`}
              style={
                highlight !== null &&
                highlight.postId === thread.post.id &&
                highlight.commentId === null
                  ? HIGHLIGHT_STYLE
                  : undefined
              }
            >
              <Stack gap="sm">
                <Group justify="space-between" align="flex-start">
                  <Title order={4}>{thread.post.title}</Title>
                  <Group gap="xs">
                    <Badge variant="light">{thread.post.author}</Badge>
                    {thread.post.archived_at ? (
                      <Button
                        size="xs"
                        variant="light"
                        loading={submitting}
                        onClick={() => void unarchivePost(thread.post.id)}
                      >
                        Unarchive
                      </Button>
                    ) : (
                      <Button
                        size="xs"
                        variant="light"
                        color="gray"
                        loading={submitting}
                        onClick={() => void archivePost(thread.post.id)}
                      >
                        Archive
                      </Button>
                    )}
                  </Group>
                </Group>
                <Text size="xs" c="dimmed">
                  <Code>{thread.post.created_at}</Code>
                </Text>
                <Markdown>{thread.post.body}</Markdown>
                <RefBadges mentions={thread.post.mentions} tags={thread.post.tags} />
                <Group gap={4} align="center">
                  <Text size="sm" c="dimmed">
                    Subscribers:
                  </Text>
                  {thread.subscribers.length === 0 ? (
                    <Text size="sm" c="dimmed">
                      none
                    </Text>
                  ) : (
                    <RefBadges mentions={thread.subscribers} tags={[]} />
                  )}
                </Group>
              </Stack>
            </Box>
            <Divider label="Comments" />
            <Stack gap="sm">
              <MentionTextarea
                placeholder={`Comment as ${author} — Markdown, @role mentions, #tag tags`}
                minRows={2}
                value={commentBody}
                onChange={setCommentBody}
                roles={roles}
              />
              <Group>
                <Button size="sm" loading={submitting} onClick={() => void handleTopLevelComment()}>
                  Comment
                </Button>
              </Group>
            </Stack>
            {thread.comments.length === 0 ? (
              <Text c="dimmed">No comments yet.</Text>
            ) : (
              thread.comments.map(comment => (
                <CommentNode
                  key={comment.id}
                  comment={comment}
                  postId={thread.post.id}
                  author={author}
                  roles={roles}
                  targetCommentId={target?.commentId ?? null}
                  targetKey={target?.key ?? null}
                  highlightedCommentId={
                    highlight !== null && highlight.postId === thread.post.id
                      ? highlight.commentId
                      : null
                  }
                  submitting={submitting}
                  onSubmit={handleCreateComment}
                />
              ))
            )}
          </Stack>
        )}
      </Panel>
    </SimpleGrid>
  )
}
