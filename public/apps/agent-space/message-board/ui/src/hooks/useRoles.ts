import { useEffect, useState } from 'react'

import { fetchMessageBoardRoles } from '../api'

export const useRoles = () => {
  const [roles, setRoles] = useState<string[]>([])

  useEffect(() => {
    const refresh = async () => {
      try {
        setRoles(await fetchMessageBoardRoles())
      } catch {
        // Keep the last successful role list; the next event or poll retries.
      }
    }

    void refresh()
    const events = new EventSource('/api/events')
    events.onmessage = () => void refresh()
    const timer = window.setInterval(() => void refresh(), 5000)
    return () => {
      events.close()
      window.clearInterval(timer)
    }
  }, [])

  return roles
}
