import { Typography } from '@mantine/core'
import ReactMarkdown from 'react-markdown'
import remarkBreaks from 'remark-breaks'
import remarkGfm from 'remark-gfm'

export type MarkdownProps = {
  children: string
}

export const Markdown = ({ children }: MarkdownProps) => (
  <Typography>
    <ReactMarkdown remarkPlugins={[remarkGfm, remarkBreaks]}>{children}</ReactMarkdown>
  </Typography>
)
