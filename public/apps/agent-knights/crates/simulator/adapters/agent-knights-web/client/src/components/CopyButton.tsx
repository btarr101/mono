import { useEffect, useRef, useState } from 'react'

interface CopyButtonProps {
  value: string
  label?: string
  className?: string
}

export const CopyButton = ({ value, label = 'Copy', className = 'copy' }: CopyButtonProps) => {
  const [copied, setCopied] = useState(false)
  const timerRef = useRef<number | null>(null)

  useEffect(
    () => () => {
      if (timerRef.current !== null) window.clearTimeout(timerRef.current)
    },
    [],
  )

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(value)
      setCopied(true)
      if (timerRef.current !== null) window.clearTimeout(timerRef.current)
      timerRef.current = window.setTimeout(() => setCopied(false), 1500)
    } catch {
      setCopied(false)
    }
  }

  return (
    <button className={className} type="button" onClick={() => void copy()}>
      {copied ? 'Copied' : label}
    </button>
  )
}
