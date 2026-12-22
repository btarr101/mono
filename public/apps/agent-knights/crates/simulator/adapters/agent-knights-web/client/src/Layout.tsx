import { Anchor, Button, Group, Image, Text } from '@mantine/core'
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
        <Group
          className="topbar"
          component="header"
          gap="sm"
          justify="space-between"
          px="md"
          py={12}
          wrap="nowrap"
        >
          <Anchor c="var(--mantine-color-dark-0)" component={Link} to="/" underline="never">
            <Group gap={8} wrap="nowrap">
              <Image alt="" h={30} src={brand.logoMark} w={30} />
              <Text component="span" fw={800} fz={13} lts="1px">
                AGENT KNIGHTS
              </Text>
            </Group>
          </Anchor>
          <Group gap="sm" wrap="nowrap">
            {isAdmin ? (
              <>
                <Text c="dimmed" fz="xs" style={{ whiteSpace: 'nowrap' }}>
                  {username ?? 'admin'}
                </Text>
                <Button component={Link} size="compact-sm" to="/create" variant="default">
                  Create game
                </Button>
                <Button
                  disabled={logout.isPending}
                  size="compact-sm"
                  variant="default"
                  onClick={() => logout.mutate()}
                >
                  Sign out
                </Button>
              </>
            ) : (
              <Button size="compact-sm" variant="default" onClick={() => setLoginOpen(true)}>
                Admin
              </Button>
            )}
          </Group>
        </Group>
      )}
      <Outlet />
      <ScrollRestoration />
      {!isGameRoute && <AdminLoginModal opened={loginOpen} onClose={() => setLoginOpen(false)} />}
    </>
  )
}
