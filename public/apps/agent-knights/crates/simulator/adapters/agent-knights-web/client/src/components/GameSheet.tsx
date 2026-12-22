import { Modal } from '@mantine/core'
import type { ReactNode } from 'react'

interface GameSheetProps {
  opened: boolean
  onClose: () => void
  title: string
  children: ReactNode
  headerExtra?: ReactNode
  centered?: boolean
}

export const GameSheet = ({
  opened,
  onClose,
  title,
  children,
  headerExtra,
  centered = false,
}: GameSheetProps) => (
  <Modal.Root
    centered={centered}
    className={`sheet-root${centered ? ' sheet-centered' : ''}`}
    classNames={{
      overlay: 'sheet-overlay',
      inner: 'sheet-inner',
      content: 'sheet-content',
      header: 'sheet-head',
      title: 'sheet-title',
      body: 'sheet-body',
      close: 'sheet-close',
    }}
    opened={opened}
    padding={0}
    zIndex={80}
    onClose={onClose}
  >
    <Modal.Overlay backgroundOpacity={0.8} />
    <Modal.Content>
      <Modal.Header>
        <Modal.Title>{title}</Modal.Title>
        {headerExtra}
        <Modal.CloseButton aria-label="Close" />
      </Modal.Header>
      <Modal.Body>{children}</Modal.Body>
    </Modal.Content>
  </Modal.Root>
)
