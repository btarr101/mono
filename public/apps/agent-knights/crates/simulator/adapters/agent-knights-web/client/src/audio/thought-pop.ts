let audioContext: AudioContext | null = null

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

// Web Audio must be unlocked by a user gesture. Register at module load so the
// first click/keypress anywhere in the app unlocks it before thought pops run.
if (typeof window !== 'undefined') {
  window.addEventListener('pointerdown', unlockAudio, { passive: true })
  window.addEventListener('keydown', unlockAudio)
}

const emitPop = (context: AudioContext) => {
  const now = context.currentTime
  const oscillator = context.createOscillator()
  const gain = context.createGain()
  oscillator.type = 'sine'
  oscillator.frequency.setValueAtTime(600, now)
  oscillator.frequency.exponentialRampToValueAtTime(280, now + 0.12)
  gain.gain.setValueAtTime(0.0001, now)
  gain.gain.exponentialRampToValueAtTime(0.18, now + 0.012)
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
  const context = getAudioContext()
  if (!context) return
  if (context.state !== 'running') {
    if (context.state === 'suspended') void context.resume()
    return
  }
  emitPop(context)
}
