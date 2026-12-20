import { Link, useNavigate } from 'react-router'

import { AdminLoginForm } from '../components/AdminLoginForm'
import { useAuthMe } from '../hooks/useAuth'

export const AdminLoginPage = () => {
  const navigate = useNavigate()
  const authQuery = useAuthMe()

  if (authQuery.data?.admin) {
    return (
      <div className="page-wrap">
        <div className="auth-card">
          <h1>Signed in</h1>
          <p>You are signed in as {authQuery.data.username ?? 'admin'}.</p>
          <div style={{ display: 'flex', gap: 8, marginTop: 14 }}>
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
        <div style={{ marginTop: 14 }}>
          <Link className="btn" to="/">
            ← Live tables
          </Link>
        </div>
      </div>
    </div>
  )
}
