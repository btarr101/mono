import { Box, Flex, Stack, Tabs, Text, Title } from '@mantine/core'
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
    <Flex
      component="main"
      direction="column"
      pos="fixed"
      top={0}
      right={0}
      bottom={0}
      left={0}
      p="md"
      styles={{ root: { overflow: 'hidden' } }}
    >
      <Stack gap="sm" flex={1} mih={0} styles={{ root: { overflow: 'hidden' } }}>
        <Title order={2}>Control Tower</Title>
        {pluginsError && (
          <Text c="red" size="sm" role="alert">
            Could not load runtime plugins: {pluginsError}
          </Text>
        )}

        {plugins.length > 0 ? (
          <Tabs
            value={selectedTab}
            onChange={setActiveTab}
            keepMounted
            styles={{
              root: { flex: 1, minHeight: 0, display: 'flex', flexDirection: 'column' },
              panel: { flex: 1, minHeight: 0, overflow: 'hidden' },
            }}
          >
            <Tabs.List>
              {plugins.map(plugin => (
                <Tabs.Tab key={plugin.id} value={`plugin:${plugin.id}`}>
                  {plugin.title}
                </Tabs.Tab>
              ))}
            </Tabs.List>
            {plugins.map(plugin => (
              <Tabs.Panel
                key={plugin.id}
                value={`plugin:${plugin.id}`}
                pt="sm"
              >
                {plugin.status === 'available' && plugin.ui_url ? (
                  <Box
                    component="iframe"
                    title={plugin.title}
                    src={plugin.ui_url}
                    sandbox="allow-scripts allow-forms allow-same-origin"
                    referrerPolicy="no-referrer"
                    loading="lazy"
                    w="100%"
                    h="100%"
                    display="block"
                    bd={0}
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
    </Flex>
  )
}
