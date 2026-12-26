import type { CSSProperties, ReactNode } from 'react'
import { useCallback, useEffect, useRef, useState } from 'react'

interface ScrollFadeProps {
  className: string
  frameClassName?: string
  label: string
  style?: CSSProperties
  children: ReactNode
}

const ScrollChevron = ({ direction }: { direction: 'left' | 'right' }) => (
  <svg
    aria-hidden
    fill="none"
    height="11"
    stroke="currentColor"
    strokeLinecap="round"
    strokeLinejoin="round"
    strokeWidth="2"
    viewBox="0 0 24 24"
    width="11"
  >
    {direction === 'left' ? <path d="m14 6-6 6 6 6" /> : <path d="m10 6 6 6-6 6" />}
  </svg>
)

export const ScrollFade = ({
  className,
  frameClassName,
  label,
  style,
  children,
}: ScrollFadeProps) => {
  const ref = useRef<HTMLDivElement>(null)
  const [edges, setEdges] = useState({ left: false, right: false })

  const update = useCallback(() => {
    const element = ref.current
    if (!element) return
    const remaining = element.scrollWidth - element.clientWidth - element.scrollLeft
    const left = element.scrollLeft > 1
    const right = remaining > 1
    setEdges(previous =>
      previous.left === left && previous.right === right ? previous : { left, right },
    )
  }, [])

  useEffect(() => {
    const element = ref.current
    if (!element) return
    update()
    const resizeObserver = new ResizeObserver(update)
    resizeObserver.observe(element)
    const mutationObserver = new MutationObserver(update)
    mutationObserver.observe(element, { childList: true })
    element.addEventListener('scroll', update, { passive: true })
    return () => {
      resizeObserver.disconnect()
      mutationObserver.disconnect()
      element.removeEventListener('scroll', update)
    }
  }, [update])

  const scroll = (direction: 'left' | 'right') => {
    const element = ref.current
    if (!element) return
    const amount = Math.max(element.clientWidth * 0.8, 120)
    element.scrollBy({
      left: direction === 'left' ? -amount : amount,
      behavior: 'smooth',
    })
  }

  const fadeClasses = `${edges.left ? ' fade-left' : ''}${edges.right ? ' fade-right' : ''}`
  const frameClasses = frameClassName ? `scroll-frame ${frameClassName}` : 'scroll-frame'

  return (
    <div className={frameClasses}>
      {edges.left && (
        <button
          aria-label={`Scroll ${label} left`}
          className="scroll-arrow left"
          title={`Scroll ${label} left`}
          type="button"
          onClick={() => scroll('left')}
        >
          <ScrollChevron direction="left" />
        </button>
      )}
      <div className={`${className} scroll-fade${fadeClasses}`} ref={ref} style={style}>
        {children}
      </div>
      {edges.right && (
        <button
          aria-label={`Scroll ${label} right`}
          className="scroll-arrow right"
          title={`Scroll ${label} right`}
          type="button"
          onClick={() => scroll('right')}
        >
          <ScrollChevron direction="right" />
        </button>
      )}
    </div>
  )
}
