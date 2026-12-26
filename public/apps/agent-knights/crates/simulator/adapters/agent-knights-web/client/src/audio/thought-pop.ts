let audioContext: AudioContext | null = null
let queued = false
let listenersInstalled = false

const audioContextConstructor = () => {
  if (typeof window === 'undefined') return null
  return (
    window.AudioContext ??
    (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext ??
    null
  )
}

const getAudioContext = () => {
  if (audioContext) return audioContext
  const Constructor = audioContextConstructor()
  if (!Constructor) return null
  try {
    audioContext = new Constructor()
  } catch {
    return null
  }
  return audioContext
}

const unlockAudio = () => {
  const context = getAudioContext()
  if (context?.state === 'suspended') void context.resume()
}

const emitPop = (context: AudioContext) => {
  const now = context.currentTime
  const oscillator = context.createOscillator()
  const gain = context.createGain()
  oscillator.type = 'sine'
  oscillator.frequency.setValueAtTime(520, now)
  oscillator.frequency.exponentialRampToValueAtTime(240, now + 0.12)
  gain.gain.setValueAtTime(0.0001, now)
  gain.gain.exponentialRampToValueAtTime(0.08, now + 0.012)
  gain.gain.exponentialRampToValueAtTime(0.0001, now + 0.16)
  oscillator.connect(gain)
  gain.connect(context.destination)
  oscillator.start(now)
  oscillator.stop(now + 0.18)
  oscillator.onended = () => {
    oscillator.disconnect()
    gain.disconnect()
  }
}

/** Gentle synthesized pop for newly surfaced thought bubbles. */
export const playThoughtPop = () => {
  if (typeof window !== 'undefined' && !listenersInstalled) {
    listenersInstalled = true
    window.addEventListener('pointerdown', unlockAudio, { passive: true })
    window.addEventListener('keydown', unlockAudio)
  }
  const context = getAudioContext()
  if (!context) return
  if (context.state === 'running') {
    emitPop(context)
    return
  }
  if (context.state !== 'suspended' || queued) return
  queued = true
  void context
    .resume()
    .then(() => {
      queued = false
      if (context.state === 'running') emitPop(context)
    })
    .catch(() => {
      queued = false
    })
}
