import type { ReactNode } from 'react'
import { Link } from 'react-router'

import type { GameStatus } from '../api/types'
import { GameHeader } from './GameHeader'

interface GamePageShellProps {
  status: GameStatus
  thoughtsVisible: boolean
  onToggleThoughts: () => void
  onAdminClick: () => void
  children: ReactNode
}

export const GamePageShell = ({
  status,
  thoughtsVisible,
  onToggleThoughts,
  onAdminClick,
  children,
}: GamePageShellProps) => (
  <div className="game-page">
    <GameHeader
      status={status}
      thoughtsVisible={thoughtsVisible}
      onAdminClick={onAdminClick}
      onToggleThoughts={onToggleThoughts}
    />
    {children}
  </div>
)

interface GameNoticeProps {
  title: string
  message: ReactNode
  children?: ReactNode
}

export const GameNotice = ({ title, message, children }: GameNoticeProps) => (
  <div className="page-wrap">
    <Link className="btn" to="/">
      ← Back to live tables
    </Link>
    <div className="auth-card game-notice">
      <h2>{title}</h2>
      <p>{message}</p>
      {children}
    </div>
  </div>
)
