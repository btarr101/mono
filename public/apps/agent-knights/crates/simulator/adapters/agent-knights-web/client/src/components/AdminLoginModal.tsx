import { Text } from '@mantine/core'

import { AdminLoginForm } from './AdminLoginForm'
import { GameSheet } from './GameSheet'

interface AdminLoginModalProps {
  opened: boolean
  onClose: () => void
  onSuccess?: () => void
}

export const AdminLoginModal = ({ opened, onClose, onSuccess }: AdminLoginModalProps) => (
  <GameSheet centered opened={opened} title="Admin sign in" onClose={onClose}>
    <Text c="dimmed" mb="sm" size="xs">
      Spectating is open to everyone. Sign in to create and administer games.
    </Text>
    <AdminLoginForm
      onCancel={onClose}
      onSuccess={() => {
        onSuccess?.()
        onClose()
      }}
    />
  </GameSheet>
)
