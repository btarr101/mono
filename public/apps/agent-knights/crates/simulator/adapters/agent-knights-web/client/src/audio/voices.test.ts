import { describe, expect, it } from 'vitest'

import { availableVoices, PITCH_LADDER, voiceProfileForAuthor } from './voices'

const voice = (
  voiceURI: string,
  lang = 'en-US',
  localService = true,
  name = voiceURI,
): SpeechSynthesisVoice => ({ voiceURI, lang, localService, name }) as SpeechSynthesisVoice

describe('voiceProfileForAuthor', () => {
  it('returns null when no voices are available', () => {
    expect(voiceProfileForAuthor({ seat: 0 }, [])).toBeNull()
  })

  it('assigns a distinct stable voice and pitch per seat when voices are plenty', () => {
    const voices = ['v0', 'v1', 'v2', 'v3', 'v4'].map(uri => voice(uri))
    for (let seat = 0; seat < 4; seat += 1) {
      const profile = voiceProfileForAuthor({ seat }, voices)
      expect(profile).toEqual({
        voiceURI: `v${seat}`,
        lang: 'en-US',
        pitch: PITCH_LADDER[seat],
        rate: 1,
      })
    }
  })

  it('keeps seats distinguishable when there are fewer voices than seats', () => {
    const voices = [voice('v0'), voice('v1')]
    const seen = new Set<string>()
    for (let seat = 0; seat < 4; seat += 1) {
      const profile = voiceProfileForAuthor({ seat }, voices)
      expect(profile).not.toBeNull()
      seen.add(`${profile?.voiceURI}:${profile?.pitch}`)
    }
    expect(seen.size).toBe(4)
  })

  it('uses the admin slot for admin posts', () => {
    const voices = ['v0', 'v1', 'v2', 'v3', 'v4'].map(uri => voice(uri))
    expect(voiceProfileForAuthor({ seat: 0, kind: 'admin' }, voices)?.voiceURI).toBe('v4')
  })

  it('clamps negative seats to seat zero', () => {
    const voices = [voice('v0'), voice('v1')]
    expect(voiceProfileForAuthor({ seat: -3 }, voices)?.voiceURI).toBe('v0')
  })
})

describe('availableVoices', () => {
  it('prefers local English voices and sorts deterministically', () => {
    const voices = [
      voice('z', 'en-GB', false, 'Zed'),
      voice('b', 'en-US', true, 'Beta'),
      voice('a', 'en-US', true, 'Alpha'),
      voice('fr', 'fr-FR', true, 'French'),
    ]
    const scope = globalThis as {
      window?: { speechSynthesis: { getVoices: () => SpeechSynthesisVoice[] } }
    }
    const previous = scope.window
    scope.window = { speechSynthesis: { getVoices: () => voices } }
    try {
      expect(availableVoices().map(item => item.voiceURI)).toEqual(['a', 'b', 'z'])
    } finally {
      scope.window = previous
    }
  })

  it('falls back to all voices when none are English', () => {
    const voices = [voice('fr', 'fr-FR'), voice('de', 'de-DE')]
    const scope = globalThis as {
      window?: { speechSynthesis: { getVoices: () => SpeechSynthesisVoice[] } }
    }
    const previous = scope.window
    scope.window = { speechSynthesis: { getVoices: () => voices } }
    try {
      expect(availableVoices().map(item => item.voiceURI)).toEqual(['de', 'fr'])
    } finally {
      scope.window = previous
    }
  })
})
