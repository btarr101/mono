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
import { useState } from 'react'

import type { MessageBoardCommentThread, NewMessageBoardComment } from '../api'
import { useMessageBoard } from '../hooks/useMessageBoard'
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

type CommentNodeProps = {
  comment: MessageBoardCommentThread
  postId: number
  author: string
  roles: string[]
  submitting: boolean
  onSubmit: (input: NewMessageBoardComment) => Promise<boolean>
}

const CommentNode = ({
  comment,
  postId,
  author,
  roles,
  submitting,
  onSubmit,
}: CommentNodeProps) => {
  const [replying, setReplying] = useState(false)
  const [replyBody, setReplyBody] = useState('')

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
    }
  }

  return (
    <Paper withBorder p="sm" radius="sm">
      <Group justify="space-between" gap="xs">
        <Text size="sm" fw={600}>
          {comment.author}
        </Text>
        <Text size="xs" c="dimmed">
          <Code>{comment.created_at}</Code>
        </Text>
      </Group>
      <Text size="sm" style={{ whiteSpace: 'pre-wrap' }}>
        {comment.body}
      </Text>
      <RefBadges mentions={comment.mentions} tags={comment.tags} />
      <Group mt="xs">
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
            placeholder={`Reply as ${author} — @role mentions, #tag tags`}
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
      {comment.replies.length > 0 && (
        <Box pl="md" mt="sm">
          <Stack gap="sm">
            {comment.replies.map(reply => (
              <CommentNode
                key={reply.id}
                comment={reply}
                postId={postId}
                author={author}
                roles={roles}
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

export const MessageBoard = ({ roles }: { roles: string[] }) => {
  const {
    posts,
    thread,
    selectedPostId,
    status,
    submitting,
    selectPost,
    createPost,
    createComment,
  } = useMessageBoard()
  const [author, setAuthor] = useState('human')
  const [title, setTitle] = useState('')
  const [body, setBody] = useState('')
  const [commentBody, setCommentBody] = useState('')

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
              placeholder="post body — @role to mention, #tag to tag"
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
            {posts.length === 0 ? (
              <Text c="dimmed">No posts yet.</Text>
            ) : (
              <Stack gap={4}>
                {posts.map(post => (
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
      </Stack>

      <Panel title="Thread">
        {thread === null ? (
          <Text c="dimmed">Select a post to read and reply.</Text>
        ) : (
          <Stack gap="sm">
            <Group justify="space-between" align="flex-start">
              <Title order={4}>{thread.post.title}</Title>
              <Badge variant="light">{thread.post.author}</Badge>
            </Group>
            <Text size="xs" c="dimmed">
              <Code>{thread.post.created_at}</Code>
            </Text>
            <Text style={{ whiteSpace: 'pre-wrap' }}>{thread.post.body}</Text>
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
            <Divider label="Comments" />
            <Stack gap="sm">
              <MentionTextarea
                placeholder={`Comment as ${author} — @role mentions, #tag tags`}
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
