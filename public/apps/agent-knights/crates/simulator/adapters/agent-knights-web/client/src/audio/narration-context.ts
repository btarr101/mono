import { createContext, useContext } from 'react'

export interface NarrationApi {
  supported: boolean
  enabled: boolean
  rate: number
  volume: number
  speakingMessageId: number | null
  setEnabled: (value: boolean) => void
  setRate: (value: number) => void
  setVolume: (value: number) => void
}

const noop = () => {}

/** Safe defaults when no NarrationProvider is mounted (early game-page views). */
export const UNSUPPORTED: NarrationApi = {
  supported: false,
  enabled: false,
  rate: 1,
  volume: 1,
  speakingMessageId: null,
  setEnabled: noop,
  setRate: noop,
  setVolume: noop,
}

export const NarrationContext = createContext<NarrationApi | null>(null)

export const useNarration = (): NarrationApi => useContext(NarrationContext) ?? UNSUPPORTED
