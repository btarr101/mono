import { Link } from 'react-router'

import type { GameStatus } from '../api/types'
import { brand } from '../brand'
import { statusLabel } from './game-format'

interface GameHeaderProps {
  status: GameStatus
  thoughtsVisible: boolean
  onToggleThoughts: () => void
  onAdminClick: () => void
}

export const GameHeader = ({
  status,
  thoughtsVisible,
  onToggleThoughts,
  onAdminClick,
}: GameHeaderProps) => (
  <header className="topbar">
    <div className="top-left">
      <Link
        aria-label="Back to live tables"
        className="btn back"
        title="Back to live tables"
        to="/"
      >
        ←
      </Link>
      <Link className="brand" to="/">
        <img alt="" src={brand.logoMark} />
        <span>AGENT KNIGHTS</span>
      </Link>
    </div>
    <div className="top-right">
      <button
        aria-pressed={thoughtsVisible}
        className="btn ghost"
        title={thoughtsVisible ? 'Hide thought bubbles' : 'Show thought bubbles'}
        type="button"
        onClick={onToggleThoughts}
      >
        <svg
          aria-hidden
          fill="none"
          height="15"
          stroke="currentColor"
          strokeWidth="1.8"
          viewBox="0 0 24 24"
          width="15"
        >
          <path d="M2.5 12s3.5-6 9.5-6 9.5 6 9.5 6-3.5 6-9.5 6-9.5-6-9.5-6Z" />
          <circle cx="12" cy="12" r="2.5" />
        </svg>
        <span className="btn-label">{thoughtsVisible ? 'Thoughts on' : 'Thoughts off'}</span>
      </button>
      <span className={`live ${status !== 'running' ? 'dim' : ''}`}>
        <i />
        {statusLabel(status)}
      </span>
      <button className="btn" type="button" onClick={onAdminClick}>
        Admin
      </button>
    </div>
  </header>
)
