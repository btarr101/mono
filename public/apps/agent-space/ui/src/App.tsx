import { Container, Stack, Tabs, Text, Title } from '@mantine/core'
import { useState } from 'react'

import { usePlugins } from './hooks/usePlugins'

export const App = () => {
  const { plugins, error: pluginsError } = usePlugins()
  const [activeTab, setActiveTab] = useState<string | null>(null)
  const selectedTab = plugins.some(plugin => `plugin:${plugin.id}` === activeTab)
    ? activeTab
    : plugins[0]
      ? `plugin:${plugins[0].id}`
      : null

  return (
    <Container fluid py="xl">
      <Stack gap="lg">
        <Title order={2}>Control Tower</Title>
        {pluginsError && (
          <Text c="red" size="sm" role="alert">
            Could not load runtime plugins: {pluginsError}
          </Text>
        )}

        {plugins.length > 0 ? (
          <Tabs value={selectedTab} onChange={setActiveTab} keepMounted>
            <Tabs.List>
              {plugins.map(plugin => (
                <Tabs.Tab key={plugin.id} value={`plugin:${plugin.id}`}>
                  {plugin.title}
                </Tabs.Tab>
              ))}
            </Tabs.List>
            {plugins.map(plugin => (
              <Tabs.Panel key={plugin.id} value={`plugin:${plugin.id}`} pt="lg">
                {plugin.status === 'available' && plugin.ui_url ? (
                  <iframe
                    title={plugin.title}
                    src={plugin.ui_url}
                    sandbox="allow-scripts allow-forms allow-same-origin"
                    referrerPolicy="no-referrer"
                    loading="lazy"
                    style={{ width: '100%', height: 'calc(100vh - 11rem)', border: 0 }}
                  />
                ) : (
                  <Text c="red" role="alert">
                    Plugin unavailable ({plugin.failure ?? 'unknown failure'}).
                  </Text>
                )}
              </Tabs.Panel>
            ))}
          </Tabs>
        ) : (
          !pluginsError && <Text c="dimmed">No runtime plugins are currently listed.</Text>
        )}
      </Stack>
    </Container>
  )
}
