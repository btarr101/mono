import { AppShell, Burger, Group, NavLink, Title } from '@mantine/core'
import { useDisclosure } from '@mantine/hooks'
import { HouseIcon, PlusIcon, SignInIcon } from '@phosphor-icons/react'
import { NuqsAdapter } from 'nuqs/adapters/react-router/v7'
import { useEffect } from 'react'
import { NavLink as RouterNavLink, Outlet, ScrollRestoration, useLocation } from 'react-router'

export const Layout = () => {
  const [opened, { toggle, close }] = useDisclosure()
  const location = useLocation()

  useEffect(() => {
    close()
  }, [location.key, close])

  return (
    <NuqsAdapter>
      <AppShell
        header={{
          collapsed: false,
          height: {
            base: 60,
            xs: 0,
          },
        }}
        navbar={{
          breakpoint: 'xs',
          width: {
            base: 'min(280px, 100vw)',
            xs: 280,
          },
          collapsed: {
            mobile: !opened,
          },
        }}
        padding={0}
      >
        <AppShell.Header hiddenFrom="xs">
          <Group h="100%" px="md">
            <Burger hiddenFrom="sm" opened={opened} size="sm" onClick={toggle} />
            <Title order={1} size="h4">
              Agent Knights
            </Title>
          </Group>
        </AppShell.Header>
        <AppShell.Navbar>
          <Group gap="xs" p="lg">
            <Title order={2} size="h2">
              Agent Knights
            </Title>
          </Group>
          <NavLink
            label="Games"
            leftSection={<HouseIcon />}
            renderRoot={props => <RouterNavLink end to="/" {...props} />}
          />
          <NavLink
            label="Create game"
            leftSection={<PlusIcon />}
            renderRoot={props => <RouterNavLink to="/create" {...props} />}
          />
          <NavLink
            label="Admin"
            leftSection={<SignInIcon />}
            renderRoot={props => <RouterNavLink to="/admin/login" {...props} />}
          />
        </AppShell.Navbar>
        <AppShell.Main>
          <Outlet />
        </AppShell.Main>
        <ScrollRestoration />
      </AppShell>
    </NuqsAdapter>
  )
}
