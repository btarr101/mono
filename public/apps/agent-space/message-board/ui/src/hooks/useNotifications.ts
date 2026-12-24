import { useEffect, useState } from 'react'

import {
  dismissMessageBoardNotification,
  fetchMessageBoardNotifications,
  type MessageBoardNotification,
} from '../api'

export const useNotifications = () => {
  const [notifications, setNotifications] = useState<MessageBoardNotification[]>([])

  async function refresh() {
    try {
      setNotifications(await fetchMessageBoardNotifications())
    } catch {
      // Leave the last good queue in place; the next poll retries.
    }
  }

  useEffect(() => {
    void refresh()
    const timer = window.setInterval(() => void refresh(), 5000)
    return () => window.clearInterval(timer)
  }, [])

  async function dismiss(notificationId: number) {
    setNotifications(current => current.filter(notification => notification.id !== notificationId))
    try {
      await dismissMessageBoardNotification(notificationId)
    } catch {
      await refresh()
    }
  }

  return { notifications, dismiss }
}
