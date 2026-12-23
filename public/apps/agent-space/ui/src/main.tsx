import '@mantine/core/styles.css'

import { MantineProvider } from '@mantine/core'
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'

import { App } from './App'
import { MessageBoardPluginApp, RoostPluginApp } from './PluginApp'

const path = window.location.pathname
const RootApp = path === '/plugin/roost'
  ? RoostPluginApp
  : path === '/plugin/message-board'
    ? MessageBoardPluginApp
    : App

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <MantineProvider defaultColorScheme="dark">
      <RootApp />
    </MantineProvider>
  </StrictMode>,
)
