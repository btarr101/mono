import { Link, useNavigate } from 'react-router'

import { AdminLoginForm } from '../components/AdminLoginForm'
import { useAuthStatus } from '../hooks/useAuth'

export const AdminLoginPage = () => {
  const navigate = useNavigate()
  const auth = useAuthStatus()

  if (auth.state === 'loading') {
    return (
      <div className="page-wrap">
        <p className="muted-empty">Checking admin session…</p>
      </div>
    )
  }

  if (auth.state === 'error') {
    return (
      <div className="page-wrap">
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

  if (auth.state === 'admin') {
    return (
      <div className="page-wrap">
        <div className="auth-card">
          <h1>Signed in</h1>
          <p>You are signed in as {auth.username ?? 'admin'}.</p>
          <div className="auth-actions">
            <Link className="btn primary" to="/">
              Live tables
            </Link>
            <Link className="btn" to="/create">
              Create game
            </Link>
          </div>
        </div>
      </div>
    )
  }

  return (
    <div className="page-wrap">
      <div className="auth-card">
        <h1>Admin sign in</h1>
        <p>Spectating is open to everyone. Sign in to create and administer games.</p>
        <AdminLoginForm onSuccess={() => navigate('/')} />
        <div className="auth-actions">
          <Link className="btn" to="/">
            ← Live tables
          </Link>
        </div>
      </div>
    </div>
  )
}
