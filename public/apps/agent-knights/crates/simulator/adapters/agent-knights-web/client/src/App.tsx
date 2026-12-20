import '@mantine/core/styles.css'
import '@mantine/notifications/styles.css'
import './styles/app.css'

import { Center, Loader, MantineProvider } from '@mantine/core'
import { Notifications } from '@mantine/notifications'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { createBrowserRouter, type RouteObject, RouterProvider } from 'react-router'

import { Layout } from './Layout'
import { AdminLoginPage } from './pages/AdminLoginPage'
import { CreateGamePage } from './pages/CreateGamePage'
import { ErrorPage } from './pages/ErrorPage'
import { GamePage } from './pages/GamePage'
import { HomePage } from './pages/HomePage'
import { theme } from './theme'

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      throwOnError: false,
    },
    mutations: {
      throwOnError: false,
    },
  },
})

const router = createBrowserRouter([
  {
    path: '/',
    Component: Layout,
    hydrateFallbackElement: (
      <Center mih="100vh">
        <Loader color="accent" />
      </Center>
    ),
    errorElement: <ErrorPage />,
    children: (
      [
        {
          index: true,
          Component: HomePage,
        },
        {
          path: '/games/:gameId',
          Component: GamePage,
        },
        {
          path: '/create',
          Component: CreateGamePage,
        },
        {
          path: '/admin/login',
          Component: AdminLoginPage,
        },
      ] satisfies RouteObject[]
    ).map(route => ({ ...route, errorElement: <ErrorPage /> })),
  },
])

export const App = () => (
  <QueryClientProvider client={queryClient}>
    <MantineProvider defaultColorScheme="dark" theme={theme}>
      <RouterProvider router={router} />
      <Notifications />
    </MantineProvider>
  </QueryClientProvider>
)
