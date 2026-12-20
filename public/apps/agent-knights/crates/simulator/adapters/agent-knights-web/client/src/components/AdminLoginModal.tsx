import { AdminLoginForm } from './AdminLoginForm'
import { GameSheet } from './GameSheet'

interface AdminLoginModalProps {
  opened: boolean
  onClose: () => void
  onSuccess?: () => void
}

export const AdminLoginModal = ({ opened, onClose, onSuccess }: AdminLoginModalProps) => (
  <GameSheet
    centered
    className="login-sheet"
    opened={opened}
    title="Admin sign in"
    onClose={onClose}
  >
    <p className="sheet-sub">
      Spectating is open to everyone. Sign in to create and administer games.
    </p>
    <AdminLoginForm
      onCancel={onClose}
      onSuccess={() => {
        onSuccess?.()
        onClose()
      }}
    />
  </GameSheet>
)
