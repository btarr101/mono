import { useEffect, useState } from 'react'

import { fetchPlugins, type RuntimePlugin } from '../api'

export const usePlugins = () => {
  const [plugins, setPlugins] = useState<RuntimePlugin[]>([])
  const [error, setError] = useState<string | null>(null)

  async function refresh() {
    try {
      setPlugins(await fetchPlugins())
      setError(null)
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    }
  }

  useEffect(() => {
    void refresh()
    const timer = window.setInterval(() => void refresh(), 5000)
    return () => window.clearInterval(timer)
  }, [])

  return { plugins, error }
}
