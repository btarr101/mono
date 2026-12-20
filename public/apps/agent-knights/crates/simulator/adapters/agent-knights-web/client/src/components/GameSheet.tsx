import type { ReactNode } from 'react'
import { useEffect, useRef } from 'react'
import { createPortal } from 'react-dom'

interface GameSheetProps {
  opened: boolean
  onClose: () => void
  title: string
  children: ReactNode
  className?: string
  headerExtra?: ReactNode
  centered?: boolean
}

export const GameSheet = ({
  opened,
  onClose,
  title,
  children,
  className,
  headerExtra,
  centered = false,
}: GameSheetProps) => {
  const closeRef = useRef<HTMLButtonElement>(null)
  const onCloseRef = useRef(onClose)

  useEffect(() => {
    onCloseRef.current = onClose
  }, [onClose])

  useEffect(() => {
    if (!opened) return
    const previousFocus =
      document.activeElement instanceof HTMLElement ? document.activeElement : null
    const previousOverflow = document.body.style.overflow
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onCloseRef.current()
    }
    document.addEventListener('keydown', handleKeyDown)
    document.body.style.overflow = 'hidden'
    closeRef.current?.focus()
    return () => {
      document.removeEventListener('keydown', handleKeyDown)
      document.body.style.overflow = previousOverflow
      previousFocus?.focus?.()
    }
  }, [opened])

  if (!opened) return null

  return createPortal(
    <div
      className={`overlay ${centered ? 'centered' : ''}`.trim()}
      onMouseDown={event => {
        if (event.target === event.currentTarget) onClose()
      }}
    >
      <div
        aria-label={title}
        aria-modal="true"
        className={`sheet ${className ?? ''}`.trim()}
        role="dialog"
      >
        <div className="sheet-head">
          <h2>{title}</h2>
          {headerExtra}
          <button
            aria-label="Close"
            className="close"
            ref={closeRef}
            type="button"
            onClick={onClose}
          >
            ✕
          </button>
        </div>
        {children}
      </div>
    </div>,
    document.body,
  )
}
