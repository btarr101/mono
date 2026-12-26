import type { CSSProperties, ReactNode } from 'react'
import { useCallback, useEffect, useRef, useState } from 'react'

interface ScrollFadeProps {
  className: string
  style?: CSSProperties
  children: ReactNode
}

export const ScrollFade = ({ className, style, children }: ScrollFadeProps) => {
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

  const fadeClasses = `${edges.left ? ' fade-left' : ''}${edges.right ? ' fade-right' : ''}`
  return (
    <div className={`${className} scroll-fade${fadeClasses}`} ref={ref} style={style}>
      {children}
    </div>
  )
}
