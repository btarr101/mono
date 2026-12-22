import type { ReactNode } from 'react'
import { Link } from 'react-router'

import { useAuthStatus } from '../hooks/useAuth'

interface AdminGateProps {
  children: ReactNode
  loadingText?: string
}

export const AdminGate = ({
  children,
  loadingText = 'Checking admin session…',
}: AdminGateProps) => {
  const auth = useAuthStatus()

  if (auth.state === 'loading') {
    return (
      <div className="create-wrap">
        <p className="muted-empty">{loadingText}</p>
      </div>
    )
  }

  if (auth.state === 'error') {
    return (
      <div className="create-wrap">
        <div className="auth-card">
          <h1>Could not check admin session</h1>
          <p>{auth.message}</p>
          <div className="auth-actions">
            <button className="btn primary" type="button" onClick={auth.retry}>
              Retry
            </button>
            <Link className="btn" to="/">
              ← Live tables
            </Link>
          </div>
        </div>
      </div>
    )
  }

  if (auth.state === 'anonymous') {
    return (
      <div className="create-wrap">
        <div className="auth-card">
          <h1>Admin sign in required</h1>
          <p>Only the admin can create games. Spectating is open to everyone.</p>
          <div className="auth-actions">
            <Link className="btn primary" to="/admin/login">
              Sign in
            </Link>
            <Link className="btn" to="/">
              ← Live tables
            </Link>
          </div>
        </div>
      </div>
    )
  }

  return <>{children}</>
}
