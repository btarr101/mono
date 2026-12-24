export type PluginFailure =
  | 'invalid_manifest'
  | 'invalid_executable'
  | 'launch_failed'
  | 'startup_timeout'
  | 'invalid_readiness'
  | 'health_check_failed'
  | 'process_exited'

export type RuntimePlugin = {
  id: string
  title: string
  status: 'available' | 'unavailable'
  ui_url: string | null
  failure: PluginFailure | null
}

export async function fetchPlugins(): Promise<RuntimePlugin[]> {
  const response = await fetch('/api/plugins')
  if (!response.ok) {
    throw new Error(await response.text())
  }
  return response.json()
}
