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

const FOCUSABLE_SELECTOR = [
  'a[href]',
  'button:not([disabled])',
  'textarea:not([disabled])',
  'input:not([disabled])',
  'select:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(', ')

export const GameSheet = ({
  opened,
  onClose,
  title,
  children,
  className,
  headerExtra,
  centered = false,
}: GameSheetProps) => {
  const sheetRef = useRef<HTMLDivElement>(null)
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
    const root = document.getElementById('root')
    const rootWasInert = root?.hasAttribute('inert') ?? false
    root?.setAttribute('inert', '')

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        onCloseRef.current()
        return
      }
      if (event.key !== 'Tab') return
      const sheet = sheetRef.current
      if (!sheet) return
      const focusable = Array.from(sheet.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter(
        element => !element.hasAttribute('inert') && element.getClientRects().length > 0,
      )
      const first = focusable[0]
      const last = focusable[focusable.length - 1]
      if (!first || !last) {
        event.preventDefault()
        return
      }
      const active = document.activeElement
      if (event.shiftKey) {
        if (active === first || !sheet.contains(active)) {
          event.preventDefault()
          last.focus()
        }
      } else if (active === last || !sheet.contains(active)) {
        event.preventDefault()
        first.focus()
      }
    }

    document.addEventListener('keydown', handleKeyDown)
    document.body.style.overflow = 'hidden'
    closeRef.current?.focus()
    return () => {
      document.removeEventListener('keydown', handleKeyDown)
      document.body.style.overflow = previousOverflow
      if (!rootWasInert) root?.removeAttribute('inert')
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
        ref={sheetRef}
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
