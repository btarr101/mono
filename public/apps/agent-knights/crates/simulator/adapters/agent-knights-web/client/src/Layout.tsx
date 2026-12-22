import { useState } from 'react'
import { Link, Outlet, ScrollRestoration, useLocation } from 'react-router'

import { brand } from './brand'
import { AdminLoginModal } from './components/AdminLoginModal'
import { useAuthStatus, useLogoutMutation } from './hooks/useAuth'

export const Layout = () => {
  const location = useLocation()
  const auth = useAuthStatus()
  const logout = useLogoutMutation()
  const [loginOpen, setLoginOpen] = useState(false)
  const isAdmin = auth.state === 'admin'
  const username = auth.state === 'admin' ? auth.username : null
  const isGameRoute = location.pathname.startsWith('/games/')

  return (
    <>
      {!isGameRoute && (
        <header className="topbar">
          <Link className="brand" to="/">
            <img alt="" src={brand.logoMark} />
            <span>AGENT KNIGHTS</span>
          </Link>
          <div className="top-right">
            {isAdmin ? (
              <>
                <span className="admin-name">{username ?? 'admin'}</span>
                <Link className="btn" to="/create">
                  Create game
                </Link>
                <button
                  className="btn"
                  disabled={logout.isPending}
                  type="button"
                  onClick={() => logout.mutate()}
                >
                  Sign out
                </button>
              </>
            ) : (
              <button className="btn" type="button" onClick={() => setLoginOpen(true)}>
                Admin
              </button>
            )}
          </div>
        </header>
      )}
      <Outlet />
      <ScrollRestoration />
      {!isGameRoute && <AdminLoginModal opened={loginOpen} onClose={() => setLoginOpen(false)} />}
    </>
  )
}
