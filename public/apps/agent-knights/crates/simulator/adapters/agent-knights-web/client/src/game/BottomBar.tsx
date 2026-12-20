interface BottomBarProps {
  active: 'table' | 'talk' | 'history'
  unreadCount: number
  onSelect: (tab: 'table' | 'talk' | 'history') => void
}

export const BottomBar = ({ active, unreadCount, onSelect }: BottomBarProps) => (
  <nav aria-label="Game sections" className="bottombar narrow-only">
    <button
      aria-current={active === 'table' ? 'page' : undefined}
      className={`tab ${active === 'table' ? 'active' : ''}`}
      type="button"
      onClick={() => onSelect('table')}
    >
      <svg fill="none" stroke="currentColor" strokeWidth="1.8" viewBox="0 0 24 24">
        <rect height="14" rx="3" width="18" x="3" y="5" />
        <path d="M3 11h18M9 11v8" />
      </svg>
      Table
    </button>
    <button
      aria-current={active === 'talk' ? 'page' : undefined}
      className={`tab ${active === 'talk' ? 'active' : ''}`}
      type="button"
      onClick={() => onSelect('talk')}
    >
      <svg fill="none" stroke="currentColor" strokeWidth="1.8" viewBox="0 0 24 24">
        <path d="M4 6.5A2.5 2.5 0 0 1 6.5 4h11A2.5 2.5 0 0 1 20 6.5v7A2.5 2.5 0 0 1 17.5 16H10l-4.5 3.5V16H6.5A2.5 2.5 0 0 1 4 13.5z" />
      </svg>
      Talk
      {unreadCount > 0 && <span className="badge">{unreadCount > 99 ? '99+' : unreadCount}</span>}
    </button>
    <button
      aria-current={active === 'history' ? 'page' : undefined}
      className={`tab ${active === 'history' ? 'active' : ''}`}
      type="button"
      onClick={() => onSelect('history')}
    >
      <svg fill="none" stroke="currentColor" strokeWidth="1.8" viewBox="0 0 24 24">
        <circle cx="12" cy="12" r="8.5" />
        <path d="M12 7.5V12l3 2" />
      </svg>
      History
    </button>
  </nav>
)
