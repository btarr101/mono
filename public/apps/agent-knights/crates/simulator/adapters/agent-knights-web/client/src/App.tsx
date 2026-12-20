import '@mantine/core/styles.css'
import '@mantine/notifications/styles.css'

import { Center, Loader, MantineProvider } from '@mantine/core'
import { Notifications, notifications } from '@mantine/notifications'
import { MutationCache, QueryCache, QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { HTTPError } from 'ky'
import { createBrowserRouter, type RouteObject, RouterProvider } from 'react-router'

import { Layout } from './Layout'
import { AdminLoginPage } from './pages/AdminLoginPage'
import { CreateGamePage } from './pages/CreateGamePage'
import { ErrorPage } from './pages/ErrorPage'
import { GamePage } from './pages/GamePage'
import { HomePage } from './pages/HomePage'
import { theme } from './theme'

const onError = (error: Error) => {
  if (error instanceof HTTPError && error.response.status === 401) {
    notifications.show({
      message: 'Authentication required',
      autoClose: true,
    })
    return
  }

  notifications.show({
    title: error.name,
    message: error.message,
    color: 'red',
    autoClose: true,
  })
}

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      throwOnError: false,
    },
    mutations: {
      throwOnError: false,
    },
  },
  queryCache: new QueryCache({
    onError,
  }),
  mutationCache: new MutationCache({
    onError,
  }),
})

const router = createBrowserRouter([
  {
    path: '/',
    Component: Layout,
    hydrateFallbackElement: (
      <Center mih="100vh">
        <Loader />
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
